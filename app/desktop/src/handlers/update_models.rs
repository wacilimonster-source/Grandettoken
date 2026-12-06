//! 模型目录与桌面客户端注入消息分派（从 `update_part3.rs` 拆出以严控单文件行数）。

use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::Task;

use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_models(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            Msg::ModelsLoad => self.load_models(false),
            Msg::ModelsForceReload => self.load_models(true),
            Msg::ModelsLoaded(res) => {
                self.models_loaded(res);
                Task::none()
            }
            Msg::ModelsSource(source) => self.models_switch_source(source),
            Msg::ModelsSearch(q) => {
                self.models.search = q;
                Task::none()
            }
            Msg::ModelsSelect(id) => {
                self.models.selected = id;
                self.models.target_client = None;
                self.models.reports.clear();
                self.models_preview()
            }
            Msg::ModelsOpenDetail(id) => {
                self.models.detail_id = id.clone();
                self.models.conceal_source_key();
                if id.is_some() {
                    return Ok(self.models_load_source_key_hint(self.models.source.clone()));
                }
                Task::none()
            }
            Msg::ModelsOpenClient(id) => {
                self.models.client_detail = id;
                Task::none()
            }
            Msg::ModelsTargetClient { model, client } => {
                self.models.selected = model;
                self.models.target_client = Some(client);
                self.models.reports.clear();
                self.models_preview()
            }
            Msg::ModelsTargetClientSource {
                source,
                model,
                client,
            } => {
                if !source.is_empty() && source != self.models.source {
                    self.models.conceal_source_key();
                    self.models.source = source.clone();
                    self.models.catalog = self.models.catalogs.get(&source).cloned();
                }
                self.models.selected = model;
                self.models.target_client = Some(client);
                self.models.reports.clear();
                self.models_preview()
            }
            Msg::ModelsCloseInject => {
                self.models.target_client = None;
                self.models.clear_preview();
                self.models.reports.clear();
                Task::none()
            }
            Msg::ModelsRevealSourceKey => self.models_reveal_source_key(),
            Msg::ModelsCopySourceKey => self.models_copy_source_key(),
            Msg::ModelsSourceKeyRevealed(gen, res) => {
                if self.models.source_key_reveal_gen != gen || self.models.detail_id.is_none() {
                    return Ok(Task::none());
                }
                match res {
                    Ok(k) => {
                        self.models.source_key_revealed = Some(k);
                        self.models.source_key_reveal_until =
                            Some(Instant::now() + Duration::from_secs(8));
                    }
                    Err(e) => self.toast(e, true),
                }
                Task::none()
            }
            Msg::ModelsSourceKeyHint(src, hint) => {
                if let Some(h) = hint {
                    self.models.source_key_hint.insert(src, h);
                } else {
                    self.models.source_key_hint.remove(&src);
                }
                Task::none()
            }
            Msg::HideModelsSourceKey(gen) => {
                if self.models.source_key_reveal_gen == gen {
                    self.models.conceal_source_key();
                }
                Task::none()
            }
            Msg::ModelsCopyTriple(model) => self.models_copy_triple(model),
            Msg::ModelsOpenDir(dir) => {
                if let Err(e) = open::that(&dir) {
                    self.toast(format!("打开目录失败：{e}"), true);
                }
                Task::none()
            }
            Msg::ModelsVault(id) => {
                self.models.vault_id = id;
                self.models.clear_preview();
                Task::none()
            }
            Msg::ModelsCopy(text) => self.copy_model(text),
            Msg::ModelsPreview => self.models_preview(),
            Msg::ModelsPreviews(gen, previews) => {
                if self.models.preview_loading && gen == self.models.preview_gen {
                    self.models.preview_loading = false;
                    self.models.previews = previews;
                }
                Task::none()
            }
            Msg::ModelsApply => self.models_apply(),
            Msg::ModelsApplied(reports) => {
                self.models.busy.clear();
                self.models.reports = reports
                    .iter()
                    .map(crate::handlers::models_admin::report_line)
                    .collect();
                let ok = reports.iter().any(|r| r.error.is_none());
                self.toast(
                    if ok {
                        "已写入客户端（已备份）"
                    } else {
                        "写入失败，详见报告"
                    },
                    !ok,
                );
                self.load_inject_context()
            }
            Msg::ModelsRemove => self.models_remove(),
            Msg::InjectRollback(path) => {
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.inject_rollback(path).await },
                    Msg::InjectRolledBack,
                )
            }
            Msg::InjectRolledBack(res) => {
                match res {
                    Ok(msg) => {
                        self.toast(format!("已回滚注入：{msg}"), false);
                        self.load_inject_context()
                    }
                    Err(e) => {
                        self.toast(format!("回滚失败：{e}"), true);
                        Task::none()
                    }
                }
            }
            Msg::ModelsRemoved(reports) => {
                self.models.busy.clear();
                self.models.reports = reports
                    .iter()
                    .map(crate::handlers::models_admin::report_line)
                    .collect();
                let errs = reports.iter().filter(|r| r.error.is_some()).count();
                let removed: usize = reports
                    .iter()
                    .filter(|r| r.error.is_none())
                    .map(|r| r.removed)
                    .sum();
                if errs > 0 && errs == reports.len() {
                    self.toast("移除失败，详见报告", true);
                } else if errs > 0 {
                    self.toast(format!("部分客户端移除失败（成功移除 {removed} 条）"), true);
                } else if removed > 0 {
                    self.toast(format!("已移除 {removed} 条配置（已备份）"), false);
                } else {
                    self.toast("本来就没有这条配置", false);
                }
                self.load_inject_context()
            }
            other => return Err(other),
        })
    }
}
