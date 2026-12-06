//! 更新分派（本地网关单客户端接入、脱敏与 Gemini 本机代理异步启停）。

use std::sync::Arc;

use iced::Task;

use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_gateway_inject(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            Msg::GatewayInjectPreview => {
                let target = if self.gateway.inject_client.is_empty() {
                    "claude-code".to_string()
                } else {
                    self.gateway.inject_client.clone()
                };
                self.update(Msg::GatewayInjectPreviewClient(target))
            }
            Msg::GatewayInjectPreviewClient(client) => {
                self.gateway.inject_client = client.clone();
                self.gateway.inject_previews.clear();
                self.gateway.inject_confirm = false;
                let model = self.gateway.test_model.clone();
                let fallback = self
                    .gateway
                    .unified_models()
                    .first()
                    .map(|(_, alias, m)| format!("{alias}/{m}"));
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move {
                        rt.gateway_inject_preview_client(&client, &model, fallback.as_deref())
                            .await
                    },
                    Msg::GatewayInjectPreviewed,
                )
            }
            Msg::GatewayInjectClosePreview => {
                self.gateway.inject_previews.clear();
                self.gateway.inject_confirm = false;
                self.gateway.inject_client.clear();
                Task::none()
            }
            Msg::GatewayInjectPreviewed(res) => {
                match res {
                    Ok(previews) => {
                        self.gateway.inject_lines = previews
                            .iter()
                            .map(|p| format!("{} · {}", p.label, p.action))
                            .collect();
                        self.gateway.inject_previews = previews;
                    }
                    Err(e) => self.toast(format!("预览接入失败：{e}"), true),
                }
                Task::none()
            }
            Msg::GatewayInjectApply => {
                let has_running = self
                    .gateway
                    .inject_previews
                    .iter()
                    .any(|p| p.running_warning.is_some());
                if has_running && !self.gateway.inject_confirm {
                    self.gateway.inject_confirm = true;
                    return Ok(Task::none());
                }
                self.update(Msg::GatewayInjectConfirm)
            }
            Msg::GatewayInjectCancelConfirm => {
                self.gateway.inject_confirm = false;
                Task::none()
            }
            Msg::GatewayInjectConfirm => {
                self.gateway.inject_confirm = false;
                let client = self.gateway.inject_client.clone();
                if client.is_empty() {
                    self.toast("请先点击对应客户端的「预览接入」", true);
                    return Ok(Task::none());
                }
                let model = self.gateway.test_model.clone();
                let fallback = self
                    .gateway
                    .unified_models()
                    .first()
                    .map(|(_, alias, m)| format!("{alias}/{m}"));
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move {
                        rt.gateway_inject_apply_client(&client, &model, fallback.as_deref())
                            .await
                    },
                    Msg::GatewayInjectDone,
                )
            }
            Msg::GatewayInjectDone(res) => {
                match res {
                    Ok(reports) => {
                        self.gateway.inject_lines = reports
                            .iter()
                            .map(crate::handlers::models_admin::report_line)
                            .collect();
                        self.gateway.inject_previews.clear();
                        self.toast("客户端网关接入已写入；若 Agent 正在运行，请重启后生效", false);
                        self.load_inject_context()
                    }
                    Err(e) => {
                        self.toast(format!("网关接入失败：{e}"), true);
                        Task::none()
                    }
                }
            }
            Msg::GatewayInjectRemove => {
                let client = self.gateway.inject_client.clone();
                if client.is_empty() {
                    self.toast("请先点击对应客户端的「预览接入」", true);
                    return Ok(Task::none());
                }
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.gateway_inject_remove_client(&client).await },
                    Msg::GatewayInjectRemoved,
                )
            }
            Msg::GatewayInjectRemoved(res) => {
                match res {
                    Ok(reports) => {
                        self.gateway.inject_lines = reports
                            .iter()
                            .map(crate::handlers::models_admin::report_line)
                            .collect();
                        self.gateway.inject_previews.clear();
                        self.toast("已从客户端移除网关接入配置", false);
                        self.load_inject_context()
                    }
                    Err(e) => {
                        self.toast(format!("移除网关接入失败：{e}"), true);
                        Task::none()
                    }
                }
            }
            Msg::GatewayToggleMasking(bit) => {
                let Some(mut mask) = self
                    .gateway
                    .status
                    .as_ref()
                    .map(|s| s.settings.masking.clone())
                else {
                    return Ok(Task::none());
                };
                match bit {
                    0 => mask.enabled = !mask.enabled,
                    1 => mask.sticky = !mask.sticky,
                    2 => mask.mask_api_keys = !mask.mask_api_keys,
                    3 => mask.mask_emails = !mask.mask_emails,
                    4 => mask.mask_private_keys = !mask.mask_private_keys,
                    5 => mask.mask_passwords = !mask.mask_passwords,
                    _ => {}
                }
                match self.runtime.gateway_save_masking(mask) {
                    Ok(()) => self.load_gateway(),
                    Err(e) => {
                        self.toast(format!("保存脱敏设置失败：{e}"), true);
                        Task::none()
                    }
                }
            }
            Msg::GatewaySaveCustomPatterns => self.gateway_save_custom_patterns(),
            Msg::GatewayInjectStates => self.load_inject_context(),
            Msg::InjectContextLoaded(gen, result) => {
                self.inject_context_loaded(gen, result);
                Task::none()
            }
            Msg::CommanderRefresh => {
                self.commander_snap = self.commander.status();
                Task::none()
            }
            Msg::CommanderStart => {
                if self.run.commander_busy.is_some() {
                    return Ok(Task::none());
                }
                self.run.commander_busy = Some("启动中…");
                let cmd = Arc::clone(&self.commander);
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || cmd.start())
                            .await
                            .map_err(|e| format!("启动代理任务异常：{e}"))?
                    },
                    Msg::CommanderStartDone,
                )
            }
            Msg::CommanderStartDone(res) => {
                self.run.commander_busy = None;
                self.commander_snap = self.commander.status();
                match res {
                    Ok(()) => self.toast("代理已启动", false),
                    Err(e) => self.toast(format!("启动代理失败：{e}"), true),
                }
                Task::none()
            }
            Msg::CommanderStop => {
                if self.run.commander_busy.is_some() {
                    return Ok(Task::none());
                }
                self.run.commander_busy = Some("停止中…");
                let cmd = Arc::clone(&self.commander);
                Task::perform(
                    async move {
                        let _ = tokio::task::spawn_blocking(move || cmd.stop()).await;
                    },
                    |()| Msg::CommanderStopDone,
                )
            }
            Msg::CommanderStopDone => {
                self.run.commander_busy = None;
                self.commander_snap = self.commander.status();
                self.toast("代理已停止", false);
                Task::none()
            }
            other => return Err(other),
        })
    }
}
