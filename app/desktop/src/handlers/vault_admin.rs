//! 密钥箱动作：加载快照、表单回填、折叠行、保存与带引用拦截的删除。

use std::sync::Arc;

use iced::Task;
use tokenscope_core::store::VaultItem;
use tokenscope_runtime::AppRuntime;

use crate::{DesktopApp, Msg};

pub(crate) const VAULT_SORT_KEY: &str = "vault-sort-v1";

pub(crate) fn load_vault_sort(runtime: &AppRuntime) -> u8 {
    match runtime.ui_setting(VAULT_SORT_KEY).as_deref() {
        Some("created" | "1") => 1,
        Some("platform" | "2") => 2,
        Some("group" | "3") => 3,
        _ => 0,
    }
}

fn sort_key(idx: u8) -> &'static str {
    match idx {
        1 => "created",
        2 => "platform",
        3 => "group",
        _ => "updated",
    }
}

impl DesktopApp {
    pub fn set_vault_sort(&mut self, idx: u8) -> Task<Msg> {
        let clamped = idx.min(3);
        self.vault_sort = clamped;
        let val = sort_key(clamped).to_string();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.set_ui_setting(VAULT_SORT_KEY.into(), val).await },
            |res| match res {
                Ok(()) => Msg::Noop,
                Err(e) => Msg::ShowToast {
                    message: format!("保存排序偏好失败：{e}"),
                    is_error: true,
                },
            },
        )
    }

    pub fn load_vault(&self) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(async move { rt.vault_snapshot().await }, Msg::VaultLoaded)
    }

    pub fn vault_loaded(&mut self, res: Result<tokenscope_runtime::vault::VaultSnapshot, String>) -> Task<Msg> {
        match res {
            Ok(snap) => {
                self.vault_items = snap.items;
                self.vault_form.default_channels = snap.default_channels;
                self.vault_form.unavailable_defaults =
                    snap.unavailable_defaults.into_iter().collect();
                self.vault_form.referrers = snap.referrers;
                self.vault_form.gateway_refs = snap.gateway_refs;
                self.vault_form.load_error = None;
                self.refresh_channel_model_counts();
                return self.resolve_pending_vault_channel();
            }
            Err(e) => {
                self.vault_form.load_error = Some(e);
            }
        }
        Task::none()
    }

    pub fn refresh_channel_model_counts(&mut self) {
        let mut counts = std::collections::HashMap::new();
        for (vid, ch) in &self.vault_form.default_channels {
            if let Some(n) = self.vault_models.model_count(vid) {
                counts.insert(ch.clone(), n);
            }
        }
        for (vid, chs) in &self.vault_form.referrers {
            if let Some(n) = self.vault_models.model_count(vid) {
                for ch in chs {
                    counts.insert(ch.clone(), n);
                }
            }
        }
        self.channel_model_counts = counts;
    }

    pub fn vault_pick_preset(&mut self, name: String) {
        let prev_default_ep = crate::ui::manage::vault_form::find_platform_preset(&self.vault_form.platform)
            .map(|p| p.api_endpoint);
        let prev_default_web = crate::ui::manage::vault_form::find_platform_preset(&self.vault_form.platform)
            .map(|p| p.website);
        self.vault_form.platform = name.clone();
        if let Some(p) = crate::ui::manage::vault_form::find_platform_preset(&name) {
            if self.vault_form.api_endpoint.trim().is_empty()
                || prev_default_ep.is_some_and(|e| self.vault_form.api_endpoint.trim() == e)
            {
                self.vault_form.api_endpoint = p.api_endpoint.into();
            }
            if self.vault_form.website.trim().is_empty()
                || prev_default_web.is_some_and(|w| self.vault_form.website.trim() == w)
            {
                self.vault_form.website = p.website.into();
            }
            self.vault_form.api_kind = p.api_kind.into();
        }
        self.vault_form.editor_rev += 1;
    }

    pub fn vault_toggle_form(&mut self) {
        if self.vault_form.editing.is_some() {
            self.vault_clear_editor();
            self.vault_form.form_open = true;
        } else if self.vault_form.form_open {
            self.vault_clear_editor();
        } else {
            self.vault_form.editor_rev += 1;
            self.vault_form.form_open = true;
        }
    }

    pub fn vault_clear_editor(&mut self) {
        self.vault_form.editor_rev += 1;
        self.vault_form.form_open = false;
        self.vault_form.more_presets_open = false;
        self.vault_form.probe_open = false;
        self.vault_form.editing = None;
        self.vault_form.platform.clear();
        self.vault_form.label.clear();
        self.vault_form.note.clear();
        self.vault_form.api_endpoint.clear();
        self.vault_form.website.clear();
        self.vault_form.api_kind.clear();
        self.vault_form.manual_models.clear();
        self.vault_form.key.clear();
    }

    pub fn vault_edit(&mut self, id: Option<String>) {
        let Some(id) = id else {
            self.vault_clear_editor();
            return;
        };
        let Some(item) = self.vault_items.iter().find(|i| i.id == id) else {
            self.toast("这条已经不在列表里了，先刷新", true);
            return;
        };
        self.vault_form.editor_rev += 1;
        self.vault_form.form_open = true;
        self.vault_form.editing = Some(item.id.clone());
        self.vault_form.platform = item.platform.clone();
        self.vault_form.label = item.label.clone();
        self.vault_form.note = item.note.clone();
        self.vault_form.api_endpoint = item.api_endpoint.clone();
        self.vault_form.website = item.website.clone();
        self.vault_form.api_kind = item.api_kind.clone();
        self.vault_form.manual_models = item.manual_models.clone();
        self.vault_form.probe_open = !item.api_kind.is_empty() || !item.manual_models.is_empty();
        self.vault_form.key.clear();
    }

    pub fn vault_save(&mut self) -> Task<Msg> {
        if self.vault_form.saving_rev.is_some() {
            return Task::none();
        }
        self.vault_form.saving_rev = Some(self.vault_form.editor_rev);
        let input = tokenscope_runtime::vault::VaultInput {
            id: self.vault_form.editing.clone(),
            platform: self.vault_form.platform.clone(),
            label: self.vault_form.label.clone(),
            note: self.vault_form.note.clone(),
            api_endpoint: self.vault_form.api_endpoint.clone(),
            website: self.vault_form.website.clone(),
            api_kind: self.vault_form.api_kind.clone(),
            manual_models: self.vault_form.manual_models.clone(),
            key: self.vault_form.key.clone(),
        };
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.vault_save(input).await },
            Msg::VaultSaved,
        )
    }

    pub fn vault_saved(&mut self, res: Result<VaultItem, String>) -> Task<Msg> {
        let Some(rev) = self.vault_form.saving_rev.take() else {
            return Task::none();
        };
        match res {
            Ok(item) => {
                // 回执可以刷新列表，但不能清除提交以后改过或另开的草稿。
                if rev == self.vault_form.editor_rev {
                    let q = self.vault_query.trim().to_lowercase();
                    if !q.is_empty() && !crate::ui::manage::vault_form::item_matches(&item, &q) {
                        self.vault_query.clear();
                    }
                    self.vault_clear_editor();
                }
                self.vault_models.clear_for(&item.id);
                self.toast(format!("已保存密钥 {}", item.label), false);
            }
            Err(e) => self.toast(format!("保存密钥失败：{e}"), true),
        }
        Task::batch([self.update(Msg::LoadVault), self.update(Msg::LoadKeyMeta)])
    }

    pub fn copy_vault_secret(&self, id: String) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let secret = rt.vault_reveal(id).await?;
                let mut cb = arboard::Clipboard::new()
                    .map_err(|e| format!("打开剪贴板失败：{e}"))?;
                cb.set_text(secret)
                    .map_err(|e| format!("写剪贴板失败：{e}"))?;
                Ok::<_, String>("密钥已复制到剪贴板（其他程序可见）".to_string())
            },
            |res: Result<String, String>| match res {
                Ok(m) => Msg::ShowToast { message: m, is_error: false },
                Err(e) => Msg::ShowToast { message: e, is_error: true },
            },
        )
    }

    pub fn copy_plain_text(&self, text: String) -> Task<Msg> {
        Task::perform(
            async move {
                let mut cb = arboard::Clipboard::new()
                    .map_err(|e| format!("打开剪贴板失败：{e}"))?;
                cb.set_text(text)
                    .map_err(|e| format!("写剪贴板失败：{e}"))?;
                Ok::<_, String>("已复制到剪贴板".to_string())
            },
            |res: Result<String, String>| match res {
                Ok(m) => Msg::ShowToast { message: m, is_error: false },
                Err(e) => Msg::ShowToast { message: e, is_error: true },
            },
        )
    }

    pub fn vault_delete(&mut self, id: String, force: bool) -> Task<Msg> {
        let ids: Vec<String> = self.snapshot.channels.iter().map(|c| c.id.clone()).collect();
        self.vault_delete_pending = None;
        let rt = Arc::clone(&self.runtime);
        let target = id.clone();
        Task::perform(
            async move { rt.vault_delete(id, ids, force).await },
            move |res| Msg::VaultDeleted(target.clone(), res),
        )
    }
}
