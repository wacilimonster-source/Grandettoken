//! 设置与管理页交互增强分派（自定义渠道编辑、密钥箱预设、网关防抖白名单/账本诊断/网络撤销、
//! 签到分页、外观清空、快捷键录制提示、代理一键配对与关于页收起）。

use std::sync::Arc;

use iced::Task;
use tokenscope_runtime::gateway_svc::UpdateInput;

use crate::ui::manage::ManageUiMsg;
use crate::{DesktopApp, Msg};

impl DesktopApp {
    /// 将单渠道白名单变更放入 350ms 防抖队列，界面即时响应、零刷新闪烁、零 Toast 刷屏。
    pub(super) fn gateway_queue_whitelist(&mut self, cid: String, allowed: Option<Vec<String>>) {
        self.gateway.pending_whitelists.insert(cid, allowed);
        self.gateway.whitelist_debounce_gen = self.gateway.whitelist_debounce_gen.wrapping_add(1);
        self.gateway.whitelist_debounce_pending = true;
    }

    pub(super) fn handle_manage_ui(&mut self, msg: ManageUiMsg) -> Task<Msg> {
        match msg {
            ManageUiMsg::CustomEdit(id) => {
                self.custom_edit(id);
                Task::none()
            }
            ManageUiMsg::CustomCancelEdit => {
                self.reset_custom_form();
                self.channel_form.custom_box_open = false;
                Task::none()
            }
            ManageUiMsg::ToggleCustomAdv => {
                self.channel_form.custom_adv_open = !self.channel_form.custom_adv_open;
                Task::none()
            }
            ManageUiMsg::VaultToggleMorePresets => {
                self.vault_form.more_presets_open = !self.vault_form.more_presets_open;
                Task::none()
            }
            ManageUiMsg::GatewayTogglePublishAdv => {
                self.gateway.publish_adv_open = !self.gateway.publish_adv_open;
                Task::none()
            }
            ManageUiMsg::GatewayDiscardNetwork => {
                self.gateway.dirty_network = false;
                if let Some(st) = &self.gateway.status {
                    self.gateway.port = st.settings.port.to_string();
                    self.gateway.lan = st.settings.lan;
                    self.gateway.auth = st.settings.auth || st.settings.lan;
                }
                Task::none()
            }
            ManageUiMsg::GatewayDrawerSearch(cid, q) => {
                if q.is_empty() {
                    self.gateway.drawer_searches.remove(&cid);
                } else {
                    self.gateway.drawer_searches.insert(cid, q);
                }
                Task::none()
            }
            ManageUiMsg::GatewayWhitelistFlush(gen) => {
                if !self.gateway.whitelist_debounce_pending
                    || self.gateway.whitelist_debounce_gen != gen
                    || self.gateway.whitelist_in_flight
                {
                    return Task::none();
                }
                self.gateway.whitelist_debounce_pending = false;
                let batch: Vec<(String, Option<Vec<String>>)> = self
                    .gateway
                    .pending_whitelists
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                if batch.is_empty() {
                    return Task::none();
                }
                self.gateway.whitelist_in_flight = true;
                self.gateway.whitelist_flush_gen =
                    self.gateway.whitelist_flush_gen.wrapping_add(1);
                let flush_gen = self.gateway.whitelist_flush_gen;
                let flushed_ids: Vec<String> = batch.iter().map(|(cid, _)| cid.clone()).collect();
                let rt = Arc::clone(&self.runtime);
                // 同一防抖窗口内的多渠道更新严格串行提交，避免并发竞争 config_revision。
                Task::perform(
                    async move {
                        for (cid, allowed) in batch {
                            let update = UpdateInput {
                                channel_id: cid,
                                wire: None,
                                vault_id: None,
                                no_upstream_key: None,
                                template: None,
                                base_url: None,
                                alias: None,
                                system_proxy: None,
                                manual_models: None,
                                allowed_models: Some(allowed),
                                custom_headers: None,
                                thinking_mode: None,
                                thought_policy: None,
                                safety_policy: None,
                                vertex_location: None,
                            };
                            rt.gateway_update_channel(update).await?;
                        }
                        rt.gateway_status()
                    },
                    move |res| {
                        Msg::Manage(ManageUiMsg::GatewayWhitelistFlushed(
                            flush_gen,
                            flushed_ids.clone(),
                            res,
                        ))
                    },
                )
            }
            ManageUiMsg::GatewayWhitelistFlushed(flush_gen, flushed_ids, res) => {
                // 丢弃过期代际的迟到回执，避免旧状态覆盖较新勾选或已完成落盘。
                if flush_gen != self.gateway.whitelist_flush_gen {
                    return Task::none();
                }
                self.gateway.whitelist_in_flight = false;
                match res {
                    Ok(st) => {
                        for cid in &flushed_ids {
                            match st.settings.channels.iter().find(|c| &c.channel_id == cid) {
                                // 渠道若在落盘途中被下架，顺手清理残留待写项。
                                None => {
                                    self.gateway.pending_whitelists.remove(cid);
                                }
                                Some(c) => {
                                    if self
                                        .gateway
                                        .pending_whitelists
                                        .get(cid)
                                        .is_some_and(|pending| pending == &c.allowed_models)
                                    {
                                        self.gateway.pending_whitelists.remove(cid);
                                    }
                                }
                            }
                        }
                        self.gateway_apply_status(st);
                        // 若落盘飞行期间用户又产生了新勾选，重新武装防抖以落盘剩余差异。
                        if !self.gateway.pending_whitelists.is_empty() {
                            self.gateway.whitelist_debounce_gen =
                                self.gateway.whitelist_debounce_gen.wrapping_add(1);
                            self.gateway.whitelist_debounce_pending = true;
                        }
                        Task::none()
                    }
                    Err(e) => {
                        for cid in &flushed_ids {
                            self.gateway.pending_whitelists.remove(cid);
                        }
                        self.toast(format!("保存可见模型白名单失败：{e}"), true);
                        self.load_gateway()
                    }
                }
            }
            ManageUiMsg::GatewayUsageToggleRow(row_id) => {
                self.gateway.usage_expanded_row = if self.gateway.usage_expanded_row == Some(row_id)
                {
                    None
                } else {
                    Some(row_id)
                };
                Task::none()
            }
            ManageUiMsg::GatewayHideSecret => {
                self.gateway.conceal_secret();
                Task::none()
            }
            ManageUiMsg::CheckinLoadMoreHistory => {
                let cur = self.run.ck_hist_limit.max(20);
                self.run.ck_hist_limit = (cur + 20).min(120);
                Task::none()
            }
            ManageUiMsg::SyncClearDiagOutput => {
                self.sync.diag_output.clear();
                Task::none()
            }
            ManageUiMsg::DisplayClearFolded => {
                let prev = self.folded.clone();
                if prev.is_empty() {
                    return Task::none();
                }
                self.folded.clear();
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move {
                        rt.set_ui_setting("panel-folded-channels".into(), "[]".into())
                            .await
                    },
                    move |result| Msg::FoldedSaved {
                        result,
                        prev: prev.clone(),
                    },
                )
            }
            ManageUiMsg::DisplayClearPill => {
                if self.cfg.pill_channels.is_empty() {
                    return Task::none();
                }
                self.pill_index = 0;
                self.save_cfg(|c| c.pill_channels.clear())
            }
            ManageUiMsg::HotkeyRecordRejected(hint) => {
                if self.run.hotkey_recording {
                    self.run.hotkey_reject_hint = hint;
                }
                Task::none()
            }
            ManageUiMsg::CommanderCopyAndOpen(code, url) => Task::perform(
                async move {
                    let copy_err = arboard::Clipboard::new()
                        .map_err(|e| format!("打开剪贴板失败：{e}"))
                        .and_then(|mut cb| {
                            cb.set_text(code)
                                .map_err(|e| format!("写剪贴板失败：{e}"))
                        })
                        .err();
                    let open_err = open::that(&url)
                        .err()
                        .map(|e| format!("打开验证页失败：{e}"));
                    match (copy_err, open_err) {
                        (None, None) => ("配对码已复制，已打开验证页".to_string(), false),
                        (None, Some(oe)) => (format!("配对码已复制，但{oe}"), true),
                        (Some(ce), None) => (format!("已打开验证页，但{ce}"), true),
                        (Some(ce), Some(oe)) => (format!("{ce}；{oe}"), true),
                    }
                },
                |(message, is_error)| Msg::ShowToast { message, is_error },
            ),
            ManageUiMsg::AboutCancelClearLog => {
                self.run.clear_confirm = false;
                Task::none()
            }
            ManageUiMsg::AboutCloseReport => {
                self.run.report.clear();
                Task::none()
            }
            ManageUiMsg::AboutCloseLogTail => {
                self.log_tail.clear();
                Task::none()
            }
        }
    }
}
