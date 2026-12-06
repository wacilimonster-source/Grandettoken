//! 手机同步 GitHub Device Flow：轮询换证、与发布共用锁、归属校验、清旧错与 401 补发。

use std::future::Future;
use std::sync::Arc;

use tokenscope_core::fetch::now_ts;
use tokenscope_core::secrets;
use tokenscope_core::sync::{
    self,
    device_flow::{self, DeviceSession, GithubUserResponse, OAuthPoll, OAuthStart, TokenDecision},
    gist::GistClient,
    profile, GetOutcome, SyncError,
};

use crate::sync_flow::oauth_client_id;
use crate::{lock_rw, AppRuntime};

async fn verify_owner(gist_id: String, token: String, user_id: i64) -> Result<(), SyncError> {
    let client = GistClient::new(Some(token))?;
    match client.get(&gist_id, None).await? {
        GetOutcome::Loaded(gist) if gist.owner_id == Some(user_id) => Ok(()),
        _ => Err(SyncError::new(
            "SYNC_ACCOUNT_MISMATCH",
            "请使用创建该同步组的 GitHub 账号重新授权",
        )),
    }
}

trait TokenVault {
    fn get_token(&self) -> Result<Option<String>, String>;
    fn set_token(&self, token: &str) -> Result<(), String>;
    fn delete_token(&self) -> Result<(), String>;
}

struct NativeSyncTokenVault;

impl TokenVault for NativeSyncTokenVault {
    fn get_token(&self) -> Result<Option<String>, String> {
        secrets::sync_get(secrets::SYNC_OAUTH_ACCOUNT)
    }

    fn set_token(&self, token: &str) -> Result<(), String> {
        secrets::sync_set(secrets::SYNC_OAUTH_ACCOUNT, token)
    }

    fn delete_token(&self) -> Result<(), String> {
        secrets::sync_delete(secrets::SYNC_OAUTH_ACCOUNT)
    }
}

impl AppRuntime {
    pub async fn sync_oauth_start(&self) -> Result<OAuthStart, String> {
        let cfg = lock_rw(&self.config).clone();
        let (session, started) = device_flow::start(&oauth_client_id(&cfg)).await?;
        *self.sync_flow.oauth.lock().await = Some(session);
        Ok(started)
    }

    pub async fn sync_oauth_cancel(&self) -> Result<(), String> {
        *self.sync_flow.oauth.lock().await = None;
        Ok(())
    }

    pub async fn sync_disconnect_github(&self) -> Result<(), String> {
        let _guard = self.sync_flow.publish.lock().await;
        // 在 publish 锁内清空在途 OAuth 会话，防止并发完成的旧轮询把刚断开的授权重新写回。
        *self.sync_flow.oauth.lock().await = None;
        // 先停同步、清登录态，再删令牌；否则后台发布仍会拿旧令牌继续跑。
        let at = now_ts();
        self.save_sync_fields(move |c| {
            c.sync_enabled = false;
            c.sync_github_login = None;
            c.sync_github_user_id = None;
            c.sync_next_allowed_at = None;
            c.sync_last_error = Some("已断开 GitHub 授权".into());
            c.sync_last_error_at = Some(at);
        })
        .await?;
        secrets::sync_delete(secrets::SYNC_OAUTH_ACCOUNT)
    }

    async fn is_current_oauth(&self, session: &DeviceSession) -> bool {
        self.sync_flow
            .oauth
            .lock()
            .await
            .as_ref()
            .is_some_and(|active| active.same_attempt(session))
    }

    async fn clear_oauth_if_current(&self, session: &DeviceSession) -> bool {
        let mut active = self.sync_flow.oauth.lock().await;
        if active.as_ref().is_some_and(|s| s.same_attempt(session)) {
            *active = None;
            return true;
        }
        false
    }

    /// 轮询 GitHub Device Flow：与发布共用互斥锁，防迟到 401 覆写新授权，并校验 Gist 归属。
    pub async fn sync_oauth_poll(self: &Arc<Self>) -> Result<OAuthPoll, String> {
        let cfg = lock_rw(&self.config).clone();
        let session = self.sync_flow.oauth.lock().await.clone();
        let Some(session) = session else {
            return Ok(OAuthPoll::NoSession);
        };
        if session.expired(now_ts()) {
            self.clear_oauth_if_current(&session).await;
            return Ok(OAuthPoll::Error {
                code: "SYNC_OAUTH_EXPIRED".into(),
                message: "授权码已过期，请重新开始授权".into(),
            });
        }
        let decision = device_flow::poll(&session, &oauth_client_id(&cfg)).await?;
        if !self.is_current_oauth(&session).await {
            return Ok(OAuthPoll::NoSession);
        }
        let token = match decision {
            TokenDecision::Pending {
                interval,
                slow_down,
            } => {
                if slow_down {
                    if let Some(active) = self
                        .sync_flow
                        .oauth
                        .lock()
                        .await
                        .as_mut()
                        .filter(|s| s.same_attempt(&session))
                    {
                        active.set_interval(interval);
                    }
                }
                return Ok(OAuthPoll::Pending { interval });
            }
            TokenDecision::Error {
                code,
                message,
                clear,
            } => {
                if clear {
                    self.clear_oauth_if_current(&session).await;
                }
                return Ok(OAuthPoll::Error { code, message });
            }
            TokenDecision::Ready(token) => token,
        };
        let user = match device_flow::github_user(&token).await {
            Ok(user) => user,
            Err(message) => {
                self.clear_oauth_if_current(&session).await;
                return Ok(OAuthPoll::Error {
                    code: "SYNC_AUTH".into(),
                    message,
                });
            }
        };
        let (poll, should_republish) = self
            .finalize_oauth_ready(
                Some(&session),
                &token,
                user,
                &NativeSyncTokenVault,
                |gist, tok, uid| verify_owner(gist, tok, uid),
            )
            .await;
        if should_republish {
            let rt = Arc::clone(self);
            tokio::spawn(async move {
                rt.trigger_reauth_republish().await;
            });
        }
        Ok(poll)
    }

    async fn trigger_reauth_republish(&self) {
        let cfg = lock_rw(&self.config).clone();
        if !cfg.sync_enabled || cfg.sync_relay_id.is_none() || cfg.sync_source.is_none() {
            return;
        }
        let has_pending = cfg.sync_source.as_deref().is_some_and(|src| {
            let s = lock_rw(&self.read_store);
            sync::publish::load_state(&s, src)
                .ok()
                .and_then(|st| st.pending)
                .is_some()
        });
        if has_pending || profile::automatic_publish_due(&cfg, now_ts()) {
            let _ = self.sync_publish_now().await;
        }
    }

    async fn finalize_oauth_ready<V, F, Fut>(
        &self,
        session: Option<&DeviceSession>,
        token: &str,
        user: GithubUserResponse,
        vault: &V,
        check_owner: F,
    ) -> (OAuthPoll, bool)
    where
        V: TokenVault,
        F: FnOnce(String, String, i64) -> Fut,
        Fut: Future<Output = Result<(), SyncError>>,
    {
        // 旧凭据的在途发布可能返回 401，必须先让它写完状态再替换凭据。
        let publish_guard = self.sync_flow.publish.lock().await;
        if let Some(s) = session {
            if !self.is_current_oauth(s).await {
                return (OAuthPoll::NoSession, false);
            }
        }
        let config = lock_rw(&self.config).clone();
        if let Some(gist_id) = config.sync_relay_id.as_deref() {
            if let Err(e) = check_owner(gist_id.to_owned(), token.to_owned(), user.id).await {
                if let Some(s) = session {
                    if !self.clear_oauth_if_current(s).await {
                        return (OAuthPoll::NoSession, false);
                    }
                }
                return (
                    OAuthPoll::Error {
                        code: e.code.into(),
                        message: e.message,
                    },
                    false,
                );
            }
        }
        if let Some(s) = session {
            if !self.clear_oauth_if_current(s).await {
                return (OAuthPoll::NoSession, false);
            }
        }
        let previous_token = match vault.get_token().and_then(|prev| {
            vault.set_token(token)?;
            Ok(prev)
        }) {
            Ok(prev) => prev,
            Err(message) => {
                return (
                    OAuthPoll::Error {
                        code: "SYNC_STORE".into(),
                        message,
                    },
                    false,
                );
            }
        };
        let login = user.login.clone();
        let user_id = user.id;
        if let Err(e) = self
            .save_sync_fields(move |c| {
                c.sync_github_login = Some(login);
                c.sync_github_user_id = Some(user_id);
                c.sync_last_error = None;
                c.sync_last_error_at = None;
                c.sync_next_allowed_at = None;
            })
            .await
        {
            let rollback = match previous_token.as_deref() {
                Some(old) => vault.set_token(old),
                None => vault.delete_token(),
            };
            let mut message = format!("保存 GitHub 登录状态失败: {e}");
            if let Err(rb) = rollback {
                message.push_str(&format!("，恢复原授权失败: {rb}"));
            }
            return (
                OAuthPoll::Error {
                    code: "SYNC_STORE".into(),
                    message,
                },
                false,
            );
        }
        drop(publish_guard);
        let needs_republish = profile::github_needs_reauth(&config);
        (
            OAuthPoll::Authorized {
                login: user.login,
                user_id,
            },
            needs_republish,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    struct MemVault {
        token: Mutex<Option<String>>,
    }

    impl MemVault {
        fn new(init: Option<&str>) -> Self {
            Self {
                token: Mutex::new(init.map(str::to_string)),
            }
        }
        fn current(&self) -> Option<String> {
            lock_rw(&self.token).clone()
        }
    }

    impl TokenVault for MemVault {
        fn get_token(&self) -> Result<Option<String>, String> {
            Ok(self.current())
        }
        fn set_token(&self, token: &str) -> Result<(), String> {
            *lock_rw(&self.token) = Some(token.to_string());
            Ok(())
        }
        fn delete_token(&self) -> Result<(), String> {
            *lock_rw(&self.token) = None;
            Ok(())
        }
    }

    fn open_rt(name: &str) -> (Arc<AppRuntime>, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "gt-rt-sync-oauth-{name}-{}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        (AppRuntime::open(&path).expect("open runtime"), path)
    }

    #[tokio::test]
    async fn late_background_failure_cannot_reblock_reauthorized_sync() {
        const NOW: i64 = 1_000;
        let (rt, path) = open_rt("reauth");
        let gist = "00112233445566778899aabbccddeeff";
        let source = "s_00112233445566778899aabbccddeeff";
        rt.save_sync_fields(move |c| {
            c.sync_enabled = true;
            c.sync_relay_id = Some(gist.into());
            c.sync_source = Some(source.into());
            c.sync_github_user_id = Some(42);
            c.sync_publish_interval_sec = 60;
            c.sync_next_allowed_at = Some(NOW - 1);
        })
        .await
        .expect("seed due group");
        let vault = MemVault::new(Some("old-tok"));
        let prepared = {
            let cfg = rt.get_config();
            let store = lock_rw(&rt.store);
            let snapshot = crate::sync_flow::build_for(&cfg, &[], &store, source).unwrap();
            sync::prepare_publish(
                &[7; sync::crypto::KEY_LEN],
                &sync::code::parse_gist_id_hex(gist).unwrap(),
                cfg.sync_key_epoch,
                &store,
                snapshot,
                NOW,
            )
            .unwrap()
        };
        let (finish_upload, reply) = tokio::sync::oneshot::channel();
        let mut upload = Box::pin(rt.auto_publish_tick(NOW, async {
            reply.await.expect("fixture replies after authorization queues");
            Err(format!("{}: fixture 401", sync::error::AUTH))
        }));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(upload.as_mut().poll(&mut cx).is_pending());

        let user = GithubUserResponse { id: 42, login: "fixture-user".into() };
        let mut authorization = Box::pin(rt.finalize_oauth_ready(
            None, "new-tok", user, &vault, |g, t, uid| async move {
                assert_eq!(g, gist);
                assert_eq!(t, "new-tok");
                assert_eq!(uid, 42);
                Ok(())
            },
        ));
        assert!(authorization.as_mut().poll(&mut cx).is_pending(), "换证先等在途发布收尾");
        finish_upload.send(()).unwrap();
        upload.await;
        let paused = rt.get_config();
        assert!(profile::github_needs_reauth(&paused));
        assert!(!profile::automatic_publish_due(&paused, NOW));
        assert_eq!(paused.sync_relay_id.as_deref(), Some(gist));
        assert_eq!(paused.sync_next_allowed_at, Some(NOW - 1));

        let (poll, republish) = authorization.await;
        assert!(matches!(poll, OAuthPoll::Authorized { user_id: 42, .. }));
        assert!(republish);

        assert_eq!(vault.current().as_deref(), Some("new-tok"));
        let cfg = rt.get_config();
        assert_eq!(cfg.sync_github_login.as_deref(), Some("fixture-user"));
        assert_eq!(cfg.sync_github_user_id, Some(42));
        assert_eq!(cfg.sync_relay_id.as_deref(), Some(gist));
        assert!(cfg.sync_last_error.is_none(), "迟到的发布结果不能重新暂停自动同步");
        assert!(cfg.sync_last_error_at.is_none());
        assert!(cfg.sync_next_allowed_at.is_none());
        assert!(profile::automatic_publish_due(&cfg, NOW));
        {
            let store = lock_rw(&rt.store);
            assert_eq!(profile::load(&store).unwrap(), profile::SyncProfile::from_config(&cfg));
            let pending = sync::publish::load_state(&store, source)
                .unwrap()
                .pending
                .expect("keep encrypted payload until upload succeeds");
            assert_eq!(pending.seq, prepared.pending.seq);
            assert!(pending.envelope == prepared.pending.envelope);
        }
        drop(rt);
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn ready_rejects_mismatched_gist_owner_and_rolls_back_on_broken_config() {
        let (rt, path) = open_rt("mismatch");
        rt.save_sync_fields(|c| {
            c.sync_relay_id = Some("00112233445566778899aabbccddeeff".into());
            c.sync_last_error = Some("SYNC_AUTH: expired".into());
        })
        .await
        .expect("seed");

        let vault = MemVault::new(Some("old-tok"));
        let user = GithubUserResponse {
            id: 99,
            login: "bob".into(),
        };
        let (poll, republish) = rt
            .finalize_oauth_ready(None, "wrong-tok", user, &vault, |_, _, _| async {
                Err(SyncError::new("SYNC_ACCOUNT_MISMATCH", "wrong owner"))
            })
            .await;
        assert!(matches!(
            poll,
            OAuthPoll::Error { ref code, .. } if code == "SYNC_ACCOUNT_MISMATCH"
        ));
        assert!(!republish);
        assert_eq!(vault.current().as_deref(), Some("old-tok"));

        // 配置损坏时写盘失败应回滚令牌
        rt.config_broken
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let user_ok = GithubUserResponse {
            id: 42,
            login: "alice".into(),
        };
        let (poll2, _) = rt
            .finalize_oauth_ready(None, "new-tok", user_ok, &vault, |_, _, _| async { Ok(()) })
            .await;
        assert!(matches!(poll2, OAuthPoll::Error { ref code, .. } if code == "SYNC_STORE"));
        assert_eq!(vault.current().as_deref(), Some("old-tok"));
        let _ = std::fs::remove_file(&path);
    }
}
