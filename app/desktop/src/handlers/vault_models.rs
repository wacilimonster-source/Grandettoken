//! 密钥箱内嵌模型目录动作：缓存加载、实时刷新、三件套/端点/模型名复制与渠道详情直达定位。

use std::collections::HashMap;
use std::sync::Arc;

use iced::Task;
use tokenscope_core::models::ApiProtocol;
use tokenscope_core::vault_models::VaultModelCatalog;

use crate::ui::manage::ManageTab;
use crate::{DesktopApp, Msg};

impl DesktopApp {
    /// 进入密钥箱时一次性加载 SQLite 中已缓存的模型目录（零网络请求）。
    pub fn load_cached_vault_models(&self) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.load_cached_vault_models().await },
            Msg::VaultModelsCacheLoaded,
        )
    }

    pub fn vault_models_cache_loaded(&mut self, map: HashMap<String, VaultModelCatalog>) {
        for (id, cat) in map {
            self.vault_models.catalogs.entry(id).or_insert(cat);
        }
    }

    /// 拉取单把密钥的可用模型目录（`force = false` 优先读 24h 缓存）。
    pub fn load_vault_models(&mut self, vault_id: String, force: bool) -> Task<Msg> {
        if self.vault_models.loading.contains(&vault_id) {
            return Task::none();
        }
        self.vault_models.loading.insert(vault_id.clone());
        self.vault_models.errors.remove(&vault_id);
        let rt = Arc::clone(&self.runtime);
        let id = vault_id.clone();
        Task::perform(
            async move { rt.vault_models(id, force).await },
            move |res| Msg::VaultModelsLoaded(vault_id.clone(), res),
        )
    }

    pub fn vault_models_loaded(
        &mut self,
        vault_id: String,
        res: Result<VaultModelCatalog, String>,
    ) {
        self.vault_models.loading.remove(&vault_id);
        match res {
            Ok(cat) => {
                self.vault_models.errors.remove(&vault_id);
                self.vault_models.catalogs.insert(vault_id, cat);
            }
            Err(e) => {
                self.vault_models.errors.insert(vault_id, e.clone());
                self.toast(e, true);
            }
        }
    }

    /// 点击卡片上的「模型」按钮：未展开时展开并加载模型；已展开时收起并清理明文与内联详情。
    pub fn open_vault_card_models(&mut self, vault_id: String) -> Task<Msg> {
        let already_open = self.vault_form.open_ids.contains(&vault_id);
        self.conceal_vault_secret();
        if self
            .vault_models
            .detail
            .as_ref()
            .is_some_and(|(vid, _)| vid == &vault_id)
        {
            self.vault_models.detail = None;
        }
        if already_open {
            self.vault_form.open_ids.remove(&vault_id);
            return Task::none();
        }
        self.vault_form.open_ids.clear();
        self.vault_form.open_ids.insert(vault_id.clone());
        if self.vault_models.catalog(&vault_id).is_some() {
            Task::none()
        } else {
            self.load_vault_models(vault_id, false)
        }
    }

    /// 展开卡片时若该密钥有可用端点/手动模型且尚未缓存模型，自动拉取一次。
    pub fn auto_load_vault_models_if_ready(&mut self, vault_id: &str) -> Task<Msg> {
        if self.vault_models.catalog(vault_id).is_some()
            || self.vault_form.unavailable_defaults.contains(vault_id)
        {
            return Task::none();
        }
        let ready = self.vault_items.iter().find(|i| i.id == vault_id).is_some_and(|i| {
            tokenscope_core::vault_models::effective_base_url(i).is_some()
                || !i.manual_models.trim().is_empty()
        });
        if ready {
            self.load_vault_models(vault_id.to_string(), false)
        } else {
            Task::none()
        }
    }

    /// 首页渠道详情点击「模型与端点」：切到密钥箱，等快照就绪后自动展开该渠道对应的密钥卡。
    pub fn open_vault_for_channel(&mut self, channel_id: String) -> Task<Msg> {
        let prev_detail = self.detail_id.clone();
        let task = self.update(Msg::OpenManageTab(ManageTab::Vault));
        // OpenManageTab 内部会清理离开旧页签时的 pending_channel，因此先切换页签再写入本次深链意图。
        self.vault_models.pending_channel = Some(channel_id);
        if let Some(did) = prev_detail {
            self.manage_return = crate::handlers::ManageReturn::Detail(did);
        }
        task
    }

    /// 在 `VaultLoaded` 后尝试消费 `pending_channel`，定位渠道引用条目或默认只读条目并展开模型。
    pub fn resolve_pending_vault_channel(&mut self) -> Task<Msg> {
        let Some(channel_id) = self.vault_models.pending_channel.take() else {
            return Task::none();
        };
        if !(self.win.manage_open && self.manage_tab == ManageTab::Vault) {
            return Task::none();
        }
        // 优先找渠道反向引用的自建密钥条目，其次找该渠道的默认只读投影条目。
        let linked = self
            .vault_form
            .referrers
            .iter()
            .find(|(_, chs)| chs.iter().any(|c| c == &channel_id))
            .map(|(vid, _)| vid.clone());
        let default_id = self
            .vault_form
            .default_channels
            .iter()
            .find(|(_, ch)| *ch == &channel_id)
            .map(|(vid, _)| vid.clone());
        let Some(target) = linked.or(default_id) else {
            self.toast("该渠道尚未在密钥箱中关联密钥，可在此新增或前往渠道管理配置", false);
            return Task::none();
        };
        self.vault_query.clear();
        self.conceal_vault_secret();
        self.vault_form.open_ids.clear();
        self.vault_form.open_ids.insert(target.clone());
        let load = self.load_vault_models(target.clone(), false);
        if let Some(pos) = self.vault_items.iter().position(|i| i.id == target) {
            if pos > 0 && self.vault_items.len() > 1 {
                let y = (pos as f32 / (self.vault_items.len() - 1) as f32).clamp(0.0, 1.0);
                let scroll = iced::widget::scrollable::snap_to(
                    crate::ui::manage::manage_scroll_id(),
                    iced::widget::scrollable::RelativeOffset { x: 0.0, y },
                );
                return Task::batch([load, scroll]);
            }
        }
        load
    }

    /// 后端现读密文并复制「接入三件套」（协议 / 接入地址 / 完整端点 / 模型名 / API Key）。
    pub fn copy_vault_model_triple(
        &self,
        vault_id: String,
        model: String,
        proto: Option<ApiProtocol>,
        base_url: String,
        endpoint: String,
    ) -> Task<Msg> {
        let Some(proto) = proto else {
            return Task::done(Msg::ShowToast {
                message: "该模型协议待确认，暂不支持复制接入三件套".into(),
                is_error: true,
            });
        };
        if base_url.trim().is_empty() {
            return Task::done(Msg::ShowToast {
                message: "缺少接入地址，请先在密钥详情填写 API 端点".into(),
                is_error: true,
            });
        }
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let text = rt
                    .vault_copy_triple(vault_id, model, proto, base_url, endpoint)
                    .await?;
                let mut cb = arboard::Clipboard::new()
                    .map_err(|e| format!("打开剪贴板失败：{e}"))?;
                cb.set_text(text)
                    .map_err(|e| format!("写剪贴板失败：{e}"))?;
                Ok::<_, String>("已复制三件套（接口地址 / 模型名 / 密钥）".to_string())
            },
            |res: Result<String, String>| match res {
                Ok(m) => Msg::ShowToast { message: m, is_error: false },
                Err(e) => Msg::ShowToast { message: e, is_error: true },
            },
        )
    }
}
