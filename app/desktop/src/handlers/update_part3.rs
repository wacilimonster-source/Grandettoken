//! 更新分派（自动按主题拆分的第 3 段；每段只接自己认识的 Msg，其余原样退回）。

use super::*;
use iced::Task;
use std::sync::Arc;
use std::time::Instant;

use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_part3(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            Msg::CustomKey(v) => {
                self.channel_form.custom_key = v;
                self.invalidate_custom_test();
                Task::none()
            }
            Msg::ToggleCustomProbeOnly => {
                self.channel_form.custom_probe_only = !self.channel_form.custom_probe_only;
                self.invalidate_custom_test();
                Task::none()
            }
            Msg::TestCustomChannel => self.test_custom_channel(),
            Msg::CustomTestDone(rev, res) => {
                let form = &mut self.channel_form;
                if form.custom_rev != rev || form.custom_testing_rev != Some(rev) {
                    return Ok(Task::none());
                }
                form.custom_testing_rev = None;
                match res {
                    Ok(report) => {
                        form.custom_tested_rev = report.ok.then_some(rev);
                        form.feedback.clear();
                        form.custom_test_report = Some(report);
                    }
                    Err(e) => {
                        form.custom_tested_rev = None;
                        form.feedback = format!("测试失败：{e}");
                        form.custom_test_report = None;
                    }
                }
                Task::none()
            }
            Msg::SubmitCustomChannel => self.submit_custom_channel(),
            Msg::CustomSubmitDone(res) => {
                let Some(saved_rev) = self.channel_form.custom_saving_rev.take() else {
                    return Ok(Task::none());
                };
                match res {
                    Ok(m) => {
                        self.cfg.custom_channels = self.runtime.get_config().custom_channels;
                        if self.channel_form.custom_rev == saved_rev {
                            self.reset_custom_form();
                        }
                        self.toast(m, false);
                    }
                    // 保存失败保留表单与测试签名，用户可直接重试。
                    Err(e) => self.toast(e, true),
                }
                Task::none()
            }
            Msg::DeleteCustomChannel(id) => {
                if self.channel_form.custom_delete_confirm.as_deref() != Some(id.as_str()) {
                    self.channel_form.custom_delete_confirm = Some(id.clone());
                    self.toast("再点一次「确认删除」才会删除这个自定义渠道", true);
                    return Ok(Task::none());
                }
                self.channel_form.custom_delete_confirm = None;
                self.delete_custom_channel(id)
            }
            Msg::DeleteCustomConfirm(id) => {
                self.channel_form.custom_delete_confirm = None;
                self.delete_custom_channel(id)
            }
            Msg::CustomDeleted(res) => {
                match res {
                    Ok((id, warning)) => {
                        self.cfg.custom_channels = self.runtime.get_config().custom_channels;
                        let message = format!("已删除自定义渠道 {id}，历史快照已保留");
                        match warning {
                            Some(e) => self.toast(format!("{message}；清理未完成：{e}"), true),
                            None => self.toast(message, false),
                        }
                    }
                    Err(e) => self.toast(format!("删除失败：{e}"), true),
                }
                Task::none()
            }
            Msg::CancelDeleteCustom => {
                self.channel_form.custom_delete_confirm = None;
                Task::none()
            }
            Msg::ChannelFeedback(msg) => {
                self.channel_form.feedback = msg;
                Task::none()
            }
            // ── Codex 重置顾问 ──
            Msg::LoadCodexAdvice => self.load_codex_advice(),
            Msg::CodexAdviceLoaded(res) => {
                match res {
                    Ok(adv) => {
                        self.codex_advice = Some(*adv);
                        self.codex_status.clear();
                    }
                    Err(e) => {
                        self.codex_advice = None;
                        self.codex_status = e;
                    }
                }
                Task::none()
            }
            // ── 密钥箱 ──
            Msg::VaultQuery(q) => {
                self.vault_query = q;
                self.conceal_vault_secret();
                Task::none()
            }
            Msg::VaultSort(idx) => self.set_vault_sort(idx),
            Msg::VaultToggleForm => {
                self.vault_toggle_form();
                Task::none()
            }
            Msg::VaultToggleHelp => {
                self.vault_form.help_open = !self.vault_form.help_open;
                Task::none()
            }
            Msg::VaultToggleRow(id) => {
                self.conceal_vault_secret();
                if self.vault_form.open_ids.remove(&id) {
                    Task::none()
                } else {
                    self.vault_form.open_ids.insert(id.clone());
                    self.auto_load_vault_models_if_ready(&id)
                }
            }
            Msg::VaultOpenUrl(url) => {
                let _ = open::that(url);
                Task::none()
            }
            Msg::VaultEdit(id) => {
                self.vault_edit(id);
                Task::none()
            }
            Msg::VaultPickPreset(name) => {
                self.vault_pick_preset(name);
                Task::none()
            }
            Msg::VaultToggleProbeSettings => {
                self.vault_form.probe_open = !self.vault_form.probe_open;
                Task::none()
            }
            Msg::VaultPlatform(v) => {
                self.vault_form.platform = v;
                self.vault_form.editor_rev += 1;
                Task::none()
            }
            Msg::VaultLabel(v) => {
                self.vault_form.label = v;
                self.vault_form.editor_rev += 1;
                Task::none()
            }
            Msg::VaultNote(v) => {
                self.vault_form.note = v;
                self.vault_form.editor_rev += 1;
                Task::none()
            }
            Msg::VaultApi(v) => {
                self.vault_form.api_endpoint = v;
                self.vault_form.editor_rev += 1;
                Task::none()
            }
            Msg::VaultWebsite(v) => {
                self.vault_form.website = v;
                self.vault_form.editor_rev += 1;
                Task::none()
            }
            Msg::VaultApiKind(v) => {
                self.vault_form.api_kind = v;
                self.vault_form.editor_rev += 1;
                Task::none()
            }
            Msg::VaultManualModels(v) => {
                self.vault_form.manual_models = v;
                self.vault_form.editor_rev += 1;
                Task::none()
            }
            Msg::VaultKey(v) => {
                self.vault_form.key = v;
                self.vault_form.editor_rev += 1;
                Task::none()
            }
            Msg::VaultSave => self.vault_save(),
            Msg::VaultSaved(res) => self.vault_saved(res),
            Msg::VaultAskDelete(id) => {
                self.vault_delete_pending = Some((id, Vec::new(), Vec::new()));
                Task::none()
            }
            Msg::VaultDelete(id) => self.vault_delete(id, false),
            Msg::VaultDeleteForce => {
                let Some((id, _, _)) = self.vault_delete_pending.clone() else {
                    return Ok(Task::none());
                };
                self.vault_delete(id, true)
            }
            Msg::VaultCancelDelete => {
                self.vault_delete_pending = None;
                Task::none()
            }
            Msg::VaultDeleted(id, res) => {
                match res {
                    Ok(r) if !r.deleted => {
                        let mut parts = Vec::new();
                        if !r.referrers.is_empty() {
                            parts.push(format!("{} 个渠道", r.referrers.len()));
                        }
                        if !r.gateway_referrers.is_empty() {
                            parts.push(format!("{} 个网关渠道", r.gateway_referrers.len()));
                        }
                        self.toast(
                            format!("该条目仍被 {} 引用，确认后才能强删", parts.join("与")),
                            true,
                        );
                        self.vault_delete_pending = Some((id, r.referrers, r.gateway_referrers));
                    }
                    Ok(_) => {
                        self.vault_delete_pending = None;
                        self.vault_models.clear_for(&id);
                        self.toast("密钥条目已删除", false);
                    }
                    Err(e) => self.toast(format!("删除密钥失败：{e}"), true),
                }
                Task::batch([self.update(Msg::LoadVault), self.update(Msg::LoadKeyMeta)])
            }
            Msg::LoadVault => self.load_vault(),
            Msg::VaultLoaded(res) => self.vault_loaded(res),
            Msg::VaultOpenModels(id) => self.open_vault_card_models(id),
            Msg::VaultModelsLoad { vault_id, force } => self.load_vault_models(vault_id, force),
            Msg::VaultModelsLoaded(vid, res) => {
                self.vault_models_loaded(vid, res);
                self.refresh_channel_model_counts();
                Task::none()
            }
            Msg::VaultModelsCacheLoaded(map) => {
                self.vault_models_cache_loaded(map);
                self.refresh_channel_model_counts();
                Task::none()
            }
            Msg::VaultModelsSearch(vid, q) => {
                self.vault_models.searches.insert(vid, q);
                Task::none()
            }
            Msg::VaultModelsExpandAll(vid) => {
                if !self.vault_models.expanded_all.remove(&vid) {
                    self.vault_models.expanded_all.insert(vid);
                }
                Task::none()
            }
            Msg::VaultModelToggleDetail(vid, mid) => {
                let same = self
                    .vault_models
                    .detail
                    .as_ref()
                    .is_some_and(|(v, m)| v == &vid && m == &mid);
                self.vault_models.detail = if same { None } else { Some((vid, mid)) };
                Task::none()
            }
            Msg::VaultModelCopyTriple {
                vault_id,
                model,
                protocol,
                base_url,
                endpoint,
            } => self.copy_vault_model_triple(vault_id, model, protocol, base_url, endpoint),
            Msg::RevealVaultSecret(id) => {
                self.conceal_vault_secret();
                let gen = self.vault_reveal_gen;
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.vault_reveal(id.clone()).await.map(|v| (id, v)) },
                    move |res| Msg::VaultRevealed(gen, res),
                )
            }
            Msg::VaultRevealed(gen, res) => {
                if gen == self.vault_reveal_gen {
                    match res {
                        Ok(pair) => {
                            self.vault_revealed = Some(pair);
                            self.vault_reveal_until = Some(Instant::now() + Duration::from_secs(8));
                        }
                        Err(e) => self.toast(format!("读取明文失败：{e}"), true),
                    }
                }
                Task::none()
            }
            Msg::HideVaultSecret => {
                self.conceal_vault_secret();
                Task::none()
            }
            Msg::VaultRevealExpired(gen) => {
                if gen == self.vault_reveal_gen {
                    self.conceal_vault_secret();
                }
                Task::none()
            }
            Msg::CopyVaultSecret(id) => self.copy_vault_secret(id),
            // ── 诊断、日志与关于页 ──
            Msg::DiagLogCopyLoaded(gen, res) => self.diag_log_copy_loaded(gen, res),
            Msg::LoadDiagInfo => self.load_diag_info(),
            Msg::DiagInfoLoaded(res) => {
                self.apply_diag_info(res);
                Task::none()
            }
            Msg::RunField(index, value) => {
                self.set_run_field(index, value);
                Task::none()
            }
            Msg::SaveRunField(index) => self.save_run_field(index),
            Msg::ToggleDiagVerbose => self.toggle_diag_verbose(),
            Msg::RunDiagnostic => self.run_diagnostic(),
            Msg::DiagnosticDone(report) => {
                self.run.diag_busy = false;
                self.run.report = report;
                self.run.note = "体检完成".into();
                self.load_diag_info()
            }
            Msg::CopyDiagReport => self.copy_diag_report(),
            Msg::CopyDiagLog => self.copy_diag_log(),
            Msg::CopyShareLink(platform) => self.copy_share_link(platform),
            Msg::ShareLinkDone(res) => {
                self.share_link_done(res);
                Task::none()
            }
            Msg::DiagExport => self.diag_export(),
            Msg::DiagExportDone(res) => {
                self.run.export_busy = false;
                match res {
                    Ok(msg) => {
                        self.run.note = msg.clone();
                        self.toast(msg, false);
                        return Ok(self.load_diag_info());
                    }
                    Err(e) => {
                        self.run.note = e.clone();
                        self.toast(e, true);
                    }
                }
                Task::none()
            }
            Msg::OpenLogDir => {
                if let Ok(info) = self.runtime.diag_log_info() {
                    let _ = open::that(info.dir);
                }
                Task::none()
            }
            Msg::ClearDiagLog => {
                if !self.run.clear_confirm {
                    self.run.clear_confirm = true;
                    self.toast("再点一次「确认清空」才会清空诊断日志", true);
                    return Ok(Task::none());
                }
                self.run.clear_confirm = false;
                match self.runtime.diag_log_clear() {
                    Ok(m) => {
                        self.clear_diag_log_preview();
                        self.toast(m, false);
                        return Ok(self.load_diag_info());
                    }
                    Err(e) => self.toast(format!("清空失败：{e}"), true),
                }
                Task::none()
            }

            // ── 本机代理 / 同步 / 优惠 / 更新 ──
            Msg::CopyText(text) => self.copy_plain_text(text),
            Msg::GoogleCloudRefresh => {
                self.detail.gc_busy = true;
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.google_cloud_refresh().await },
                    Msg::GoogleCloudRefreshDone,
                )
            }
            Msg::GoogleCloudRefreshDone(res) => {
                self.detail.gc_busy = false;
                match res {
                    Ok(()) => self.toast("Google Cloud 赠金已刷新", false),
                    Err(e) => self.toast(format!("Google Cloud 刷新失败：{e}"), true),
                }
                return Ok(self.update(Msg::RefreshNow));
            }
            Msg::GatewayAskRotate => {
                self.gateway.rotate_confirm = true;
                Task::none()
            }
            Msg::GatewayCancelRotate => {
                self.gateway.rotate_confirm = false;
                Task::none()
            }
            // 确认轮换沿用既有 GatewaySecret(true)，先收起确认条再执行。
            Msg::GatewaySecret(rotate) => {
                if rotate {
                    self.gateway.rotate_confirm = false;
                }
                self.gateway_secret(rotate)
            }
            Msg::GatewayLoad => self.load_gateway(),
            Msg::GatewayLoaded(res) => {
                match res {
                    Ok(st) => self.gateway_apply_status(st),
                    Err(e) => self.gateway.note = format!("网关状态读取失败：{e}"),
                }
                if self.gateway.tab == 2 {
                    return Ok(Task::batch([
                        self.load_gateway_usage(),
                        self.load_gateway_diag(),
                    ]));
                }
                Task::none()
            }
            Msg::GatewayTab(tab) => {
                self.gateway.tab = tab.min(2);
                match self.gateway.tab {
                    0 => self.load_gateway(),
                    2 => Task::batch([self.load_gateway_usage(), self.load_gateway_diag()]),
                    _ => Task::none(),
                }
            }
            other => return Err(other),
        })
    }
}
