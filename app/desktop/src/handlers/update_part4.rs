//! 更新分派（第 4 段：本地网关与 Gemini 本机代理）。

use std::time::{Duration, Instant};

use std::sync::Arc;

use iced::Task;

use super::gateway_helpers::{apply_field_prefill, form_allowed_models, format_probe_result};
use crate::gateway_state::GatewayField;
use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_part4(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            Msg::GatewayField(field, value) => {
                let to_test = field == GatewayField::TestChannel;
                self.gateway.set_field(field, value);
                apply_field_prefill(&mut self.gateway, field, &self.vault_items);
                if to_test {
                    self.gateway.tab = 2;
                    self.gateway.test_model = self
                        .gateway
                        .channel_models()
                        .first()
                        .cloned()
                        .unwrap_or_default();
                    return Ok(Task::batch([self.load_gateway(), self.load_gateway_diag()]));
                }
                Task::none()
            }
            Msg::GatewayPickModel(cid, model) => {
                self.gateway.test_channel = cid;
                self.gateway.test_model = model;
                if self.gateway.tab == 0 {
                    self.gateway.tab = 2;
                    return Ok(Task::batch([self.load_gateway(), self.load_gateway_diag()]));
                }
                Task::none()
            }
            Msg::GatewayPort(v) => {
                self.gateway.port = v;
                self.gateway.dirty_network = true;
                Task::none()
            }
            Msg::GatewayToggleLan => {
                self.gateway.lan = !self.gateway.lan;
                if self.gateway.lan {
                    self.gateway.auth = true;
                }
                self.gateway.dirty_network = true;
                Task::none()
            }
            Msg::GatewayToggleAuth => {
                if self.gateway.lan {
                    self.toast("局域网模式下必须启用访问鉴权", true);
                    self.gateway.auth = true;
                } else {
                    self.gateway.auth = !self.gateway.auth;
                    self.gateway.dirty_network = true;
                }
                Task::none()
            }
            Msg::GatewaySelectLanIp(ip) => {
                self.gateway.selected_lan_ip = ip;
                Task::none()
            }
            Msg::GatewayToggleStream => {
                self.gateway.stream = !self.gateway.stream;
                Task::none()
            }
            Msg::GatewayToggleReasoning => {
                self.gateway.include_reasoning = !self.gateway.include_reasoning;
                Task::none()
            }
            Msg::GatewayStart => self.gateway_change_network(false, false),
            Msg::GatewayStop => self.gateway_stop(),
            Msg::GatewayRestart => self.gateway_change_network(true, false),
            Msg::GatewayApplyNetwork => {
                let running = self.gateway.status.as_ref().is_some_and(|st| st.running);
                self.gateway_change_network(running, true)
            }
            Msg::GatewayCopySecret => self.gateway_copy_secret(),
            Msg::GatewayCopyEnv(is_claude) => self.gateway_copy_env(is_claude),
            Msg::HideGatewaySecret(gen) => {
                if self.gateway.secret_reveal_gen == gen {
                    self.gateway.conceal_secret();
                }
                Task::none()
            }
            Msg::GatewaySecretDone { rotate, result } => {
                match result {
                    Ok(secret) => {
                        self.gateway.secret = secret.clone();
                        self.gateway.secret_reveal_until =
                            Some(Instant::now() + Duration::from_secs(8));
                        self.gateway.secret_reveal_gen += 1;
                        if rotate {
                            return Ok(Task::perform(
                                async move {
                                    arboard::Clipboard::new()
                                        .and_then(|mut cb| cb.set_text(secret))
                                        .map(|()| "新网关密钥已生成并复制".to_string())
                                        .map_err(|e| format!("新网关密钥已生成，但复制失败：{e}"))
                                },
                                |res| match res {
                                    Ok(m) => Msg::ShowToast { message: m, is_error: false },
                                    Err(e) => Msg::ShowToast { message: e, is_error: true },
                                },
                            ));
                        }
                        self.toast("网关访问密钥已显示（8 秒后自动隐藏）", false);
                    }
                    Err(e) => self.toast(format!("读取网关密钥失败：{e}"), true),
                }
                Task::none()
            }
            Msg::GatewayNetworkDone(saved_draft, res) => {
                // 普通启停不消费草稿；保存期间继续编辑也不能被晚到的回执覆盖。
                if saved_draft && res.as_ref().is_ok_and(|st| {
                    super::gateway_helpers::parse_port(&self.gateway.port).ok() == Some(st.settings.port)
                        && self.gateway.lan == st.settings.lan
                        && (self.gateway.auth || self.gateway.lan) == st.settings.auth
                }) {
                    self.gateway.dirty_network = false;
                }
                let started = res.as_ref().is_ok_and(|st| st.running);
                let op_task = self.update(Msg::GatewayOpDone(res));
                if started {
                    Task::batch([op_task, self.save_cfg(|c| c.gateway_autostart = true)])
                } else {
                    op_task
                }
            }
            Msg::GatewayStopDone(res) => {
                let stopped = res.as_ref().is_ok_and(|st| !st.running);
                let op_task = self.update(Msg::GatewayOpDone(res));
                if stopped {
                    Task::batch([op_task, self.save_cfg(|c| c.gateway_autostart = false)])
                } else {
                    op_task
                }
            }
            Msg::GatewayOpDone(res) => {
                let form_op = self.gateway_form_op();
                self.gateway.busy.clear();
                match res {
                    Ok(st) => {
                        if form_op {
                            self.gateway_cancel_edit();
                        }
                        self.gateway_apply_status(st);
                        self.toast("网关操作完成", false);
                    }
                    Err(e) => {
                        self.gateway.note = e.clone();
                        self.toast(e, true);
                    }
                }
                self.load_gateway()
            }
            Msg::GatewayPublish => self.gateway_publish(),
            Msg::GatewayTogglePublishForm => {
                if self.gateway.editing.is_some() {
                    self.gateway_cancel_edit();
                } else {
                    self.gateway.publish_form_open = !self.gateway.publish_form_open;
                }
                Task::none()
            }
            Msg::GatewayToggleChannelDrawer(id) => {
                if !self.gateway.open_channels.remove(&id) {
                    self.gateway.open_channels.insert(id);
                }
                Task::none()
            }
            Msg::GatewayToggleChannelProxy(id, on) => self.gateway_toggle_channel_proxy(id, on),
            Msg::GatewayToggleWhitelistModel(model) => {
                let Some(eid) = self.gateway.editing.as_deref() else {
                    return Ok(Task::none());
                };
                let mut cur = form_allowed_models(&self.gateway)
                    .unwrap_or_else(|| self.gateway_edit_available_models(eid));
                if cur.iter().any(|m| m == &model) {
                    cur.retain(|m| m != &model);
                } else {
                    cur.push(model);
                }
                self.gateway.model_whitelist = Some(cur.join(", "));
                Task::none()
            }
            Msg::GatewaySetWhitelistLimited(limited) => {
                if limited {
                    self.gateway.model_whitelist.get_or_insert_with(String::new);
                } else {
                    self.gateway.model_whitelist = None;
                }
                Task::none()
            }
            Msg::GatewayWhitelistAll(select_all) => {
                if let Some(eid) = self.gateway.editing.as_deref() {
                    let models = if select_all {
                        self.gateway_edit_available_models(eid).join(", ")
                    } else {
                        String::new()
                    };
                    self.gateway.model_whitelist = Some(models);
                }
                Task::none()
            }
            Msg::GatewayChannelWhitelistToggle(cid, model) => {
                let Some((all, cur_opt)) = self.gateway.status.as_ref().and_then(|s| {
                    s.settings
                        .channels
                        .iter()
                        .find(|c| c.channel_id == cid)
                        .map(|c| {
                            (
                                tokenscope_core::gateway::all_channel_models(c),
                                c.allowed_models.clone(),
                            )
                        })
                }) else {
                    return Ok(Task::none());
                };
                let mut next = cur_opt.unwrap_or_else(|| all.clone());
                if next.iter().any(|m| m == &model) {
                    next.retain(|m| m != &model);
                } else {
                    next.push(model);
                }
                let allowed = if next.len() == all.len() && all.iter().all(|m| next.contains(m)) {
                    None
                } else {
                    Some(next)
                };
                self.gateway_channel_whitelist_save(cid, allowed)
            }
            Msg::GatewayChannelWhitelistAll(cid, select_all) => {
                let allowed = if select_all { None } else { Some(Vec::new()) };
                self.gateway_channel_whitelist_save(cid, allowed)
            }
            Msg::GatewayAskUnpublish(id) => {
                self.gateway.unpublish_confirm = Some(id);
                Task::none()
            }
            Msg::GatewayCancelUnpublish => {
                self.gateway.unpublish_confirm = None;
                Task::none()
            }
            Msg::GatewayUnpublish(id) => self.gateway_unpublish(id),
            Msg::GatewayRefresh(id) => self.gateway_refresh(id),
            Msg::GatewayProbeChannel(id) => self.gateway_probe_channel(id),
            Msg::GatewayModelMenu(menu) => {
                self.gateway.model_menu = menu;
                Task::none()
            }
            Msg::GatewayProbeModel(cid, model) => self.gateway_probe_model(cid, model),
            Msg::GatewayProbeModelDone(cid, model, res) => {
                self.gateway.busy.clear();
                match res {
                    Ok(summary) => {
                        let first = summary.lines().next().unwrap_or(&summary);
                        let ok = first.starts_with('✓');
                        let line = format!("[{model}] {first}");
                        self.toast(line.clone(), !ok);
                        self.gateway.probe_results.insert(cid, (ok, line));
                    }
                    Err(e) => {
                        let line = format!("[{model}] ✗ {e}");
                        self.toast(line.clone(), true);
                        self.gateway.probe_results.insert(cid, (false, line));
                    }
                }
                Task::none()
            }
            Msg::GatewayProbeDone(cid, res) => {
                self.gateway.busy.clear();
                match res {
                    Ok(r) => {
                        let (ok, text) = format_probe_result(&r);
                        self.toast(text.clone(), !ok);
                        self.gateway.probe_results.insert(cid, (ok, text));
                    }
                    Err(e) => {
                        let msg = format!("✗ 连通异常：{e}");
                        self.toast(msg.clone(), true);
                        self.gateway.probe_results.insert(cid, (false, msg));
                    }
                }
                Task::none()
            }
            Msg::GatewayTestChat => self.gateway_test_chat(),
            Msg::GatewayEdit(id) => {
                self.gateway_edit(id);
                Task::none()
            }
            Msg::GatewayCancelEdit => {
                self.gateway_cancel_edit();
                Task::none()
            }
            Msg::GatewayTestChannel(channel, _model) => self.gateway_probe_channel(channel),
            Msg::GatewayCancelTest => {
                if self.gateway_cancel_test() {
                    self.gateway.test_result = "已请求取消本次联调".into();
                }
                self.gateway.busy.clear();
                Task::none()
            }
            Msg::GatewayTestDone(res) => {
                self.gateway.busy.clear();
                match res {
                    Ok((summary, thinking, content)) => {
                        let first = summary.lines().next().unwrap_or(&summary).to_string();
                        let failed = !first.starts_with('✓');
                        self.toast(first, failed);
                        self.gateway.test_result = summary;
                        self.gateway.test_thinking = thinking;
                        self.gateway.test_content = content;
                    }
                    Err(e) => {
                        self.toast(format!("联调失败：{e}"), true);
                        self.gateway.test_result = format!("✗ {e}");
                    }
                }
                Task::batch([self.load_gateway_diag(), self.load_gateway()])
            }
            Msg::GatewayDiag => self.load_gateway_diag(),
            Msg::GatewayDiagLoaded(entries) => {
                self.gateway.diag_entries = entries;
                Task::none()
            }
            Msg::GatewayClearDiag => {
                match self.runtime.gateway_clear_diagnostics() {
                    Ok(()) => {
                        self.gateway.diag_entries.clear();
                        self.toast("诊断记录已清空", false);
                    }
                    Err(e) => self.toast(format!("清空诊断失败：{e}"), true),
                }
                Task::none()
            }
            Msg::GatewayUsage => self.load_gateway_usage(),
            Msg::GatewayUsageDays(days) => {
                self.gateway.usage_days = days;
                self.load_gateway_usage()
            }
            Msg::GatewayUsageFilter(only_errors) => {
                self.gateway.usage_only_errors = only_errors;
                Task::none()
            }
            Msg::GatewayUsageLoaded(res) => {
                match res {
                    Ok(summary) => {
                        self.gateway.usage_summary = Some(summary);
                        self.gateway.usage_error = None;
                    }
                    Err(e) => self.gateway.usage_error = Some(e),
                }
                Task::none()
            }
            Msg::GatewayAskClearUsage => {
                self.gateway.clear_usage_confirm = true;
                Task::none()
            }
            Msg::GatewayCancelClearUsage => {
                self.gateway.clear_usage_confirm = false;
                Task::none()
            }
            Msg::GatewayClearUsage => self.clear_gateway_usage(),
            Msg::GatewayClearUsageDone(res) => {
                match res {
                    Ok(summary) => {
                        self.gateway.usage_summary = Some(summary);
                        self.gateway.usage_error = None;
                        self.toast("网关用量账本已清空", false);
                    }
                    Err(e) => {
                        self.gateway.usage_error = Some(e.clone());
                        self.toast(format!("清空账本失败：{e}"), true);
                    }
                }
                Task::none()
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
                    Ok(()) => {
                        self.toast("代理已启动", false);
                        self.save_cfg(|c| c.commander_autostart = true)
                    }
                    Err(e) => {
                        self.toast(format!("启动代理失败：{e}"), true);
                        Task::none()
                    }
                }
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
                self.save_cfg(|c| c.commander_autostart = false)
            }
            other => return Err(other),
        })
    }

    fn gateway_edit_available_models(&self, channel_id: &str) -> Vec<String> {
        self.gateway
            .status
            .as_ref()
            .and_then(|s| {
                s.settings
                    .channels
                    .iter()
                    .find(|c| c.channel_id == channel_id)
            })
            .map(tokenscope_core::gateway::all_channel_models)
            .unwrap_or_default()
    }
}
