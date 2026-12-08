//! Google Cloud 赠金抓取落库、失败记录与后台补齐。

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use tokenscope_webcapture::{spawn_capture, CaptureMode, CaptureResult};

use super::WebLoginGuard;
use crate::{lock_rw, AppRuntime};

impl AppRuntime {
    /// 断开赠金账号：只清选择项，历史批次保留可查。
    pub async fn google_cloud_disconnect(&self) -> Result<(), String> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || {
            let store = lock_rw(&store);
            tokenscope_core::google_cloud::disconnect(&store)
        })
        .await
        .map_err(|e| format!("断开任务失败: {e}"))??;
        self.fetcher.invalidate();
        Ok(())
    }

    pub(super) fn google_cloud_account(&self) -> Result<Option<String>, String> {
        let store = lock_rw(&self.read_store);
        Ok(tokenscope_core::google_cloud::load(&store)?.selected)
    }

    pub(super) fn ensure_google_cloud_visible(&self, action: &str) -> Result<(), String> {
        if lock_rw(&self.config)
            .hidden_channels
            .iter()
            .any(|id| id == tokenscope_core::google_cloud::ID)
        {
            return Err(format!("渠道已隐藏，请恢复显示后{action}"));
        }
        Ok(())
    }

    pub(super) async fn apply_google_cloud(
        &self,
        result: CaptureResult,
        selected_at_start: Option<String>,
        mode: CaptureMode,
    ) -> Result<(), String> {
        self.ensure_google_cloud_visible("读取赠金")?;
        let payload = result
            .payload
            .ok_or_else(|| "赠金页面没有返回抓取结果".to_string())?;
        let url = payload
            .get("resultUrl")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "赠金抓取结果缺少地址".to_string())?;
        let raw = url
            .split_once('#')
            .map(|(_, frag)| frag)
            .ok_or_else(|| "赠金抓取结果缺少数据段".to_string())?;
        if raw.len() > 150_000 {
            return Err("赠金抓取结果超长，已拒绝".into());
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(raw)
            .map_err(|_| "赠金抓取结果解码失败".to_string())?;
        let data = serde_json::from_slice::<tokenscope_core::google_cloud::Capture>(&decoded)
            .map_err(|_| "赠金抓取结果结构无效".to_string())?;
        let store = self.store.clone();
        let now = tokenscope_core::fetch::now_ts();
        tokio::task::spawn_blocking(move || {
            let store = lock_rw(&store);
            persist_google_capture(&store, data, selected_at_start.as_deref(), mode, now)
        })
        .await
        .map_err(|e| format!("保存赠金失败: {e}"))??;
        self.fetcher.invalidate();
        Ok(())
    }

    pub(super) async fn finish_google_cloud_refresh(
        &self,
        account: String,
        captured: Result<CaptureResult, String>,
    ) -> Result<(), String> {
        let mode = CaptureMode::GoogleCloudRefresh;
        let mut record_err = false;
        let outcome = match captured {
            Err(e) => {
                record_err = true;
                Err(e)
            }
            Ok(result) if result.cancelled => Err("已取消赠金刷新".to_string()),
            Ok(result) if !result.ok => {
                record_err = true;
                Err(result.error.unwrap_or_else(|| "赠金刷新没有返回结果".into()))
            }
            Ok(result) => match self.ensure_google_cloud_visible("刷新") {
                Err(e) => Err(e),
                Ok(()) => {
                    let res = self.apply_google_cloud(result, Some(account.clone()), mode).await;
                    record_err = res.is_err();
                    res
                }
            },
        };
        match &outcome {
            Ok(()) => tokenscope_core::diaglog::write_keyed("google-cloud", "refresh", "刷新成功"),
            Err(e) => {
                tokenscope_core::diaglog::write_keyed("google-cloud", "refresh", e);
                if record_err {
                    let (store, acc, msg) = (self.store.clone(), account, e.clone());
                    let _ = tokio::task::spawn_blocking(move || {
                        persist_google_error(&lock_rw(&store), &acc, &msg)
                    })
                    .await;
                    self.fetcher.invalidate();
                }
            }
        }
        self.emit(crate::RuntimeEvent::GoogleCloudResult {
            ok: outcome.is_ok(),
            interactive: false,
            error: outcome.as_ref().err().cloned(),
        });
        outcome
    }

    /// 详情页「刷新赠金」：跑一次隐藏抓取并落快照；隐藏渠道直接拒绝。
    pub async fn google_cloud_refresh(&self) -> Result<(), String> {
        self.ensure_google_cloud_visible("刷新")?;
        let mode = CaptureMode::GoogleCloudRefresh;
        let _gate = WebLoginGuard::acquire(mode)?;
        let account = self
            .google_cloud_account()?
            .ok_or_else(|| "请先连接 Google Cloud 结算账号".to_string())?;
        let request = self.capture_request(mode, Some(account.as_str()));
        let exe = std::env::current_exe().map_err(|e| format!("找不到自身可执行文件: {e}"))?;
        std::fs::create_dir_all(&request.profile_dir)
            .map_err(|e| format!("创建登录配置目录失败: {e}"))?;
        let captured = tokio::task::spawn_blocking(move || spawn_capture(&exe, mode, &request))
            .await
            .map_err(|e| format!("赠金刷新任务失败: {e}"))
            .and_then(|r| r);
        self.finish_google_cloud_refresh(account, captured).await
    }

    /// 后台补齐赠金：启动 5 秒后先检查一次，之后每 30 分钟检查；
    /// 已连接、未隐藏且快照超过 6 小时或上次抓取失败时，拉起一次隐藏窗口（用完即退）。
    pub fn spawn_google_cloud_loop(self: &Arc<Self>, app_version: String) {
        let rt = Arc::clone(self);
        tokio::spawn(async move {
            let mut delay = Duration::from_secs(5);
            loop {
                tokio::time::sleep(delay).await;
                delay = Duration::from_secs(1800);
                if rt.ensure_google_cloud_visible("刷新").is_err() {
                    continue;
                }
                let account = {
                    let store = lock_rw(&rt.read_store);
                    tokenscope_core::google_cloud::load(&store).ok().and_then(|l| l.selected)
                };
                let Some(account) = account else { continue };
                let need_refresh = {
                    let store = lock_rw(&rt.read_store);
                    let now = tokenscope_core::fetch::now_ts();
                    tokenscope_core::google_cloud::load(&store)
                        .ok()
                        .and_then(|l| l.accounts.get(&account).cloned())
                        .map(|a| needs_google_cloud_refresh(a.updated_at, a.error.is_some(), now))
                        .unwrap_or(true)
                };
                if !need_refresh {
                    continue;
                }
                let _ = rt.google_cloud_refresh().await;
                let _ = rt.refresh_now(&app_version).await;
            }
        });
    }
}

pub(crate) fn needs_google_cloud_refresh(updated_at: i64, has_error: bool, now: i64) -> bool {
    has_error || now - updated_at > tokenscope_core::google_cloud::REFRESH_INTERVAL_SEC
}

pub(super) fn persist_google_capture(
    store: &tokenscope_core::store::Store,
    data: tokenscope_core::google_cloud::Capture,
    selected_at_start: Option<&str>,
    mode: CaptureMode,
    now: i64,
) -> Result<(), String> {
    use tokenscope_core::google_cloud as gc;

    // 与断开操作共用 Store 锁，迟到结果不能重新选中旧账号。
    if gc::load(store)?.selected.as_deref() != selected_at_start {
        return Err("结算账号已变化，已忽略旧赠金结果".into());
    }
    let expected = match mode {
        // 交互登录允许连接或切换任意结算账号，不锁定旧账号（R2-P2-02）。
        CaptureMode::GoogleCloudLogin => None,
        CaptureMode::GoogleCloudRefresh => Some(selected_at_start.ok_or("未连接结算账号")?),
        _ => return Err("无效的 Google Cloud 抓取模式".into()),
    };
    gc::capture(store, data, expected, now)
}

pub(super) fn persist_google_error(
    store: &tokenscope_core::store::Store,
    account: &str,
    message: &str,
) -> Result<(), String> {
    use tokenscope_core::google_cloud as gc;
    if gc::load(store)?.selected.as_deref() != Some(account) {
        return Ok(());
    }
    gc::set_error_message(store, account, message)
}
