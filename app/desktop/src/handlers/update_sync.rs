//! 手机同步消息分派（401 重授权立刻刷新配置、OAuth 失败5s重试且不自动开浏览器、不泄明文码到 note、统一错误 Toast）。

use std::sync::Arc;
use std::time::Duration;

use iced::Task;

use super::sync_admin::sync_error_text;
use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_sync(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            Msg::SyncLoad => self.load_sync(),
            Msg::SyncLoaded(res) => {
                self.sync.busy = false;
                match res {
                    Ok(p) => {
                        self.cfg = self.runtime.get_config();
                        self.sync.load_error = None;
                        self.sync.interval = p.interval_sec.to_string();
                        self.sync.qr_image = if p.code.is_empty() {
                            None
                        } else {
                            tokenscope_core::sync::qr::pixels(&p.code, 4)
                                .ok()
                                .map(|(w, h, rgba)| {
                                    iced::widget::image::Handle::from_rgba(w, h, rgba)
                                })
                        };
                        self.sync.preview = Some(p);
                        self.sync.note.clear();
                    }
                    Err(e) => {
                        self.cfg = self.runtime.get_config();
                        let clean = sync_error_text(&e).to_string();
                        self.sync.load_error = Some(clean.clone());
                        self.sync.note = clean.clone();
                        self.toast(clean, true);
                    }
                }
                self.load_sync_brief()
            }
            Msg::SyncToggleCodeHidden => {
                self.sync.code_hidden = !self.sync.code_hidden;
                Task::none()
            }
            Msg::SyncToggleMore => {
                self.sync.more_open = !self.sync.more_open;
                Task::none()
            }
            Msg::SyncToggleClientId => {
                self.sync.client_id_open = !self.sync.client_id_open;
                Task::none()
            }
            Msg::SyncCompareDraft(v) => {
                self.sync.compare_code = v;
                Task::none()
            }
            Msg::SyncCompareRun => {
                self.sync_compare_run();
                Task::none()
            }
            Msg::SyncPreviewPayload => self.sync_preview_payload(),
            Msg::SyncPayloadLoaded(res) => {
                match res {
                    Ok(txt) => {
                        self.sync.diag_output = txt;
                        self.toast("这是本机将上传的明文快照", false);
                    }
                    Err(e) => self.toast(format!("预览上传内容失败：{}", sync_error_text(&e)), true),
                }
                Task::none()
            }
            Msg::SyncCopyOauthAndOpen => self.sync_copy_oauth_and_open(),
            Msg::SyncOauthStart => self.sync_oauth_start(),
            Msg::SyncOauthStarted(res) => {
                self.sync.oauth_busy = false;
                match res {
                    Ok(start) => {
                        let wait = start.interval.clamp(5, 30);
                        self.sync.note = format!(
                            "请在 GitHub 验证页输入授权码 {}（{} 秒内有效，后台自动检测完成）",
                            start.user_code, start.expires_in
                        );
                        self.sync.oauth = Some(start);
                        return Ok(Task::perform(
                            async move { tokio::time::sleep(Duration::from_secs(wait)).await },
                            |_| Msg::SyncOauthPoll,
                        ));
                    }
                    Err(e) => {
                        let clean = format!("连接 GitHub 失败：{}", sync_error_text(&e));
                        self.sync.note = clean.clone();
                        self.toast(clean, true);
                    }
                }
                Task::none()
            }
            Msg::SyncOauthPoll => {
                if self.sync.oauth.is_none() {
                    return Ok(Task::none());
                }
                self.sync_oauth_poll()
            }
            Msg::SyncOauthCancel => {
                self.sync.oauth = None;
                self.sync.oauth_busy = false;
                self.sync.note = "已取消本次授权".into();
                let rt = Arc::clone(&self.runtime);
                Task::perform(async move { rt.sync_oauth_cancel().await }, |_| Msg::Noop)
            }
            Msg::SyncDisconnectGithub => {
                if !self.sync.disconnect_confirm {
                    self.sync.disconnect_confirm = true;
                    return Ok(Task::none());
                }
                self.sync.disconnect_confirm = false;
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.sync_disconnect_github().await },
                    Msg::SyncDisconnected,
                )
            }
            Msg::SyncCancelDisconnect => {
                self.sync.disconnect_confirm = false;
                Task::none()
            }
            Msg::SyncDisconnected(res) => {
                match res {
                    Ok(()) => {
                        self.cfg = self.runtime.get_config();
                        self.sync.note.clear();
                        self.toast("已断开 GitHub 授权", false);
                        return Ok(self.load_sync());
                    }
                    Err(e) => {
                        let clean = format!("断开失败：{}", sync_error_text(&e));
                        self.sync.note = clean.clone();
                        self.toast(clean, true);
                    }
                }
                Task::none()
            }
            Msg::SyncClientId(v) => {
                self.sync.client_id = v;
                Task::none()
            }
            Msg::SyncLabelDraft(id, value) => {
                self.sync.labels.insert(id, value);
                Task::none()
            }
            Msg::SyncSaveLabel(id) => {
                let label = self.sync.labels.get(&id).cloned().unwrap_or_default();
                let key = id.clone();
                self.save_cfg(move |c| {
                    if label.trim().is_empty() {
                        c.sync_platform_labels.remove(&key);
                    } else {
                        c.sync_platform_labels
                            .insert(key.clone(), label.trim().to_string());
                    }
                })
            }
            Msg::SyncSaveClientId => {
                let raw = self.sync.client_id.trim().to_string();
                let val = if raw.is_empty() { None } else { Some(raw) };
                self.toast(
                    if val.is_some() {
                        "已保存自定义 OAuth Client ID"
                    } else {
                        "已恢复内置 OAuth Client ID"
                    },
                    false,
                );
                self.save_cfg(move |c| c.sync_oauth_client_id = val)
            }
            Msg::SyncOauthPolled(res) => {
                self.sync.oauth_busy = false;
                match res {
                    Ok(tokenscope_core::sync::device_flow::OAuthPoll::Pending { interval }) => {
                        if self.sync.oauth.is_some() {
                            let wait = interval.clamp(5, 30);
                            return Ok(Task::perform(
                                async move { tokio::time::sleep(Duration::from_secs(wait)).await },
                                |_| Msg::SyncOauthPoll,
                            ));
                        }
                    }
                    Ok(tokenscope_core::sync::device_flow::OAuthPoll::Authorized {
                        login, ..
                    }) => {
                        // 先同步配置清掉失效状态，预览与概要随后由后台回填。
                        self.sync.oauth = None;
                        self.sync.load_error = None;
                        self.cfg = self.runtime.get_config();
                        self.sync.note.clear();
                        self.toast(format!("已连接 @{login}"), false);
                        return Ok(self.load_sync());
                    }
                    Ok(tokenscope_core::sync::device_flow::OAuthPoll::Error {
                        message, ..
                    }) => {
                        self.sync.oauth = None;
                        let clean = format!("GitHub 授权失败：{}", sync_error_text(&message));
                        self.sync.note = clean.clone();
                        self.toast(clean, true);
                    }
                    Ok(tokenscope_core::sync::device_flow::OAuthPoll::NoSession) => {
                        self.sync.oauth = None;
                    }
                    Err(_) => {
                        if self.sync.oauth.is_some() {
                            self.sync.note = "轮询失败，稍后重试".into();
                            return Ok(Task::perform(
                                async move { tokio::time::sleep(Duration::from_secs(5)).await },
                                |_| Msg::SyncOauthPoll,
                            ));
                        }
                    }
                }
                Task::none()
            }
            Msg::SyncCreateGroup => self.sync_create(),
            Msg::SyncCreated(res) => {
                self.sync.busy = false;
                match res {
                    Ok(_) => {
                        self.sync.code_hidden = false;
                        self.sync.note.clear();
                        self.toast("同步组已创建 · 同步码已就绪", false);
                        return Ok(self.load_sync());
                    }
                    Err(e) => {
                        if e.contains("SYNC_OLD_GROUP_FOUND") {
                            self.sync.create_confirm = true;
                            self.sync.note =
                                "本机保留着旧同步组：建议先找回旧组，或再点一次「仍要新建」".into();
                        } else {
                            let clean = format!("创建同步组失败：{}", sync_error_text(&e));
                            self.sync.note = clean.clone();
                            self.toast(clean, true);
                        }
                    }
                }
                Task::none()
            }
            Msg::SyncJoinCode(v) => {
                self.sync.join_code = v;
                Task::none()
            }
            Msg::SyncJoin => self.sync_join(),
            Msg::SyncJoined(res) => {
                self.sync.busy = false;
                match res {
                    Ok(_) => {
                        self.sync.join_code.clear();
                        self.sync.code_hidden = false;
                        self.sync.note.clear();
                        self.toast("已加入同步组", false);
                        return Ok(self.load_sync());
                    }
                    Err(e) => {
                        let clean = format!("加入失败：{}", sync_error_text(&e));
                        self.sync.note = clean.clone();
                        self.toast(clean, true);
                    }
                }
                Task::none()
            }
            Msg::SyncPublish => self.sync_publish(),
            Msg::SyncPublished(res) => {
                self.sync.busy = false;
                match res {
                    Ok(out) => {
                        self.sync.note.clear();
                        self.toast(format!("已发布第 {} 次快照 · {} 字节", out.seq, out.bytes), false);
                        return Ok(self.load_sync());
                    }
                    Err(e) => {
                        let clean = format!("发布失败：{}", sync_error_text(&e));
                        self.sync.note = clean.clone();
                        self.toast(clean, true);
                    }
                }
                Task::none()
            }
            Msg::SyncForget => {
                if let Some(expected) = self.sync.forget_confirm.take() {
                    self.sync_forget(expected)
                } else {
                    self.sync.forget_confirm = self
                        .sync_brief
                        .relay_id
                        .clone()
                        .or_else(|| self.cfg.sync_relay_id.clone());
                    Task::none()
                }
            }
            Msg::SyncCancelForget => {
                self.sync.forget_confirm = None;
                Task::none()
            }
            Msg::SyncToggleEnabled(on) => {
                let rt = Arc::clone(&self.runtime);
                Task::perform(async move { rt.sync_set_enabled(on).await }, |res| match res {
                    Ok(()) => Msg::SyncLoad,
                    Err(e) => Msg::ShowToast {
                        message: sync_error_text(&e).to_string(),
                        is_error: true,
                    },
                })
            }
            Msg::SyncToggleRemoteLinks(on) => {
                let rt = Arc::clone(&self.runtime);
                Task::perform(async move { rt.sync_set_remote_links(on).await }, |res| res).then(
                    |res| match res {
                        Ok(()) => Task::done(Msg::SyncLoad),
                        Err(e) => Task::batch([
                            Task::done(Msg::ShowToast {
                                message: sync_error_text(&e).to_string(),
                                is_error: true,
                            }),
                            Task::done(Msg::SyncLoad),
                        ]),
                    },
                )
            }
            Msg::SyncSetIntervalPreset(secs) => {
                self.sync.interval = secs.to_string();
                let rt = Arc::clone(&self.runtime);
                Task::perform(async move { rt.sync_set_interval(secs).await }, |res| match res {
                    Ok(()) => Msg::SyncLoad,
                    Err(e) => Msg::ShowToast {
                        message: sync_error_text(&e).to_string(),
                        is_error: true,
                    },
                })
            }
            Msg::SyncInterval(v) => {
                self.sync.interval = v;
                Task::none()
            }
            Msg::SyncSetInterval => {
                let Ok(secs) = self.sync.interval.trim().parse::<u64>() else {
                    self.toast("间隔必须是 30–3600 秒", true);
                    return Ok(Task::none());
                };
                let rt = Arc::clone(&self.runtime);
                Task::perform(async move { rt.sync_set_interval(secs).await }, |res| match res {
                    Ok(()) => Msg::SyncLoad,
                    Err(e) => Msg::ShowToast {
                        message: sync_error_text(&e).to_string(),
                        is_error: true,
                    },
                })
            }
            Msg::SyncOpenRecovery => {
                self.sync.recovery_open = !self.sync.recovery_open;
                if self.sync.recovery_open {
                    return Ok(self.sync_recovery());
                }
                Task::none()
            }
            Msg::SyncRecovery => self.sync_recovery(),
            Msg::SyncRecoveryLoaded(ids) => {
                self.sync.recovery_scanned = true;
                self.sync.recovery = ids;
                Task::none()
            }
            Msg::SyncRestoreCodeDraft(v) => {
                self.sync.restore_code = v;
                Task::none()
            }
            Msg::SyncAskRestore { gist_id, code } => {
                if gist_id.is_none()
                    && code.as_deref().map(str::trim).unwrap_or("").is_empty()
                {
                    self.toast("请先粘贴旧同步码（GT1.…）", true);
                    return Ok(Task::none());
                }
                self.sync.restore_confirm = Some((gist_id, code));
                Task::none()
            }
            Msg::SyncCancelRestore => {
                self.sync.restore_confirm = None;
                Task::none()
            }
            Msg::SyncConfirmRestore => {
                let Some((gist_id, code)) = self.sync.restore_confirm.take() else {
                    return Ok(Task::none());
                };
                if let Some(id) = gist_id {
                    self.sync_restore_id(id)
                } else if let Some(c) = code {
                    self.sync_restore_code(c)
                } else {
                    Task::none()
                }
            }
            Msg::SyncReadGroup(id) => {
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move {
                        rt.sync_read_group(id).await.map(|p| {
                            let gid: String = p.gist_id.chars().take(8).collect();
                            format!(
                                "组 {gid}：{} 个来源 · {} 个渠道 · {} 个文件 · 生成于 {}",
                                p.sources,
                                p.channels,
                                p.files,
                                crate::ui::manage::helpers::fmt_datetime(p.generated_at)
                            )
                        })
                    },
                    Msg::SyncGroupRead,
                )
            }
            Msg::SyncGroupRead(res) => {
                match res {
                    Ok(text) => self.sync.diag_output = text,
                    Err(e) => {
                        let clean = format!("读取同步组失败：{}", sync_error_text(&e));
                        self.sync.note = clean.clone();
                        self.toast(clean, true);
                    }
                }
                Task::none()
            }
            Msg::SyncRotate => self.sync_rotate(),
            Msg::SyncCancelRotate => {
                self.sync.rotate_confirm = false;
                Task::none()
            }
            Msg::SyncRotated(res) => {
                self.sync.busy = false;
                match res {
                    Ok(_) => {
                        self.sync.code_hidden = false;
                        self.sync.compare_code.clear();
                        self.sync.compare_result.clear();
                        self.sync.note.clear();
                        self.toast("已生成新同步码；旧中继未删除", false);
                        return Ok(self.load_sync());
                    }
                    Err(e) => {
                        let clean = format!("重新生成失败：{}", sync_error_text(&e));
                        self.sync.note = clean.clone();
                        self.toast(clean, true);
                    }
                }
                Task::none()
            }
            Msg::SyncRestore(id) => {
                self.sync.restore_confirm = Some((Some(id), None));
                Task::none()
            }
            Msg::SyncRestored(res) => {
                self.sync.busy = false;
                match res {
                    Ok(r) => {
                        self.sync.restore_code.clear();
                        self.sync.recovery_open = false;
                        self.sync.code_hidden = false;
                        self.sync.note.clear();
                        self.toast(
                            if r.has_local_source {
                                "已找回旧同步组 · 自动发布已暂停"
                            } else {
                                "旧同步码已找回，但本机发布来源未确认，请先恢复原发布状态"
                            },
                            !r.has_local_source,
                        );
                        return Ok(self.load_sync());
                    }
                    Err(e) => {
                        let clean = format!("找回失败：{}", sync_error_text(&e));
                        self.sync.note = clean.clone();
                        self.toast(clean, true);
                    }
                }
                Task::none()
            }
            Msg::SyncToggleChannel(id) => self.sync_toggle_channel(id),
            Msg::SyncRefresh => self.load_sync_brief(),
            Msg::SyncRefreshed(gen, result) => {
                if gen == self.sync.brief_gen {
                    match result {
                        Ok(brief) => self.sync_brief = brief,
                        Err(error) => self.sync_brief.load_error = Some(error),
                    }
                }
                Task::none()
            }
            other => return Err(other),
        })
    }
}
