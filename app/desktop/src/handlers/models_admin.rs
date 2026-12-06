//! 模型目录动作：拉价目表（含来源缓存）、动态协议端点、密钥回显/复制与单客户端注入预览/写入/移除。

use std::sync::Arc;

use iced::Task;
use tokenscope_core::models::ApiProtocol;

use crate::{DesktopApp, Msg};

/// 按来源与模型动态计算协议、Base URL 与完整端点（OpenCode Go 必须走协议映射）。
pub fn resolve_model_endpoint(
    source: &str,
    model: &str,
    catalog_base_url: Option<&str>,
) -> (Option<ApiProtocol>, String, String) {
    let proto = tokenscope_core::models::api_protocol(source, model);
    if source == "opencode-go" {
        return match proto {
            Some(p) => {
                let base = p.base_url().to_string();
                let ep = p.endpoint(&base, model);
                (Some(p), base, ep)
            }
            None => (None, String::new(), String::new()),
        };
    }
    let base = catalog_base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| tokenscope_core::models::find_source(source).map(|d| d.base_url.to_string()))
        .unwrap_or_default();
    let ep = proto
        .filter(|_| !base.is_empty())
        .map(|p| p.endpoint(&base, model))
        .unwrap_or_default();
    (proto, base, ep)
}

impl DesktopApp {
    pub fn load_models(&mut self, force: bool) -> Task<Msg> {
        self.models.loading = true;
        self.models.error = None;
        let source = self.models.source.clone();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.model_catalog(source, force).await },
            Msg::ModelsLoaded,
        )
    }

    pub fn models_switch_source(&mut self, source: String) -> Task<Msg> {
        self.models.source = source.clone();
        self.models.selected.clear();
        self.models.detail_id = None;
        self.models.target_client = None;
        self.models.conceal_source_key();
        self.models.clear_preview();
        self.models.reports.clear();
        self.models.error = None;
        if let Some(cached) = self.models.catalogs.get(&source).cloned() {
            let count = crate::models_state::count_usable_rows(&cached);
            self.models.note = match count {
                Some(n) => format!("已加载 {n} 个可用模型"),
                None => "可用集合未取到".into(),
            };
            self.models.catalog = Some(cached);
            self.models.loading = false;
            return Task::none();
        }
        self.models.catalog = None;
        self.load_models(false)
    }

    pub fn models_loaded(&mut self, res: Result<serde_json::Value, String>) {
        self.models.loading = false;
        match res {
            Ok(v) => {
                let src = v
                    .get("source")
                    .and_then(|s| s.as_str())
                    .unwrap_or(&self.models.source)
                    .to_string();
                let usable_count = crate::models_state::count_usable_rows(&v);
                if let Some(n) = usable_count {
                    self.models.source_counts.insert(src.clone(), n);
                } else {
                    self.models.source_counts.remove(&src);
                }
                self.models.catalogs.insert(src.clone(), v.clone());
                if src == self.models.source {
                    self.models.note = match usable_count {
                        Some(n) => format!("已加载 {n} 个可用模型"),
                        None => "可用集合未取到".into(),
                    };
                    self.models.error = None;
                    let previous_base = self.models.base_url().map(str::to_string);
                    self.models.catalog = Some(v);
                    if previous_base.as_deref() != self.models.base_url() {
                        self.models.clear_preview();
                    }
                }
            }
            Err(e) => {
                self.models.error = Some(e.clone());
                self.models.note.clear();
                self.toast(e, true);
            }
        }
    }

    pub(crate) fn model_spec(&self) -> Result<tokenscope_core::inject::ModelSpec, String> {
        if self.models.selected.trim().is_empty() {
            return Err("先选一个模型".into());
        }
        let (proto, base_url, _) = resolve_model_endpoint(
            &self.models.source,
            &self.models.selected,
            self.models.base_url(),
        );
        if self.models.source == "opencode-go" && proto.is_none() {
            return Err("该模型协议待确认，暂不支持自动写入".into());
        }
        self.runtime.model_spec(
            self.models.source.clone(),
            self.models.selected.clone(),
            base_url,
            self.models.vault_id.clone(),
        )
    }

    pub fn models_preview(&mut self) -> Task<Msg> {
        self.models.clear_preview();
        if !self.models.busy.is_empty() {
            return Task::none();
        }
        let spec = match self.model_spec() {
            Ok(s) => s,
            Err(e) => {
                self.toast(e, true);
                return Task::none();
            }
        };
        let target = self.models.target_client.clone();
        let gen = self.models.preview_gen;
        self.models.preview_loading = true;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.inject_preview_for(spec, target.as_deref()) },
            move |previews| Msg::ModelsPreviews(gen, previews),
        )
    }

    pub fn models_apply(&mut self) -> Task<Msg> {
        if !self.models.can_confirm_preview(false) {
            self.toast("请先生成并核对当前配置的写入预览", true);
            return Task::none();
        }
        let spec = match self.model_spec() {
            Ok(s) => s,
            Err(e) => {
                self.toast(e, true);
                return Task::none();
            }
        };
        let target = self.models.target_client.clone();
        self.models.clear_preview();
        self.models.busy = "正在写入客户端（会先保存 DPAPI 加密备份）…".into();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.inject_apply_for(spec, target.as_deref()) },
            Msg::ModelsApplied,
        )
    }

    pub fn models_remove(&mut self) -> Task<Msg> {
        if !self.models.can_confirm_preview(true) {
            self.toast("请先生成并核对当前配置的移除预览", true);
            return Task::none();
        }
        let spec = match self.model_spec() {
            Ok(s) => s,
            Err(e) => {
                self.toast(e, true);
                return Task::none();
            }
        };
        let target = self.models.target_client.clone();
        self.models.clear_preview();
        self.models.busy = "正在移除写入…".into();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.inject_remove_for(spec, target.as_deref()) },
            Msg::ModelsRemoved,
        )
    }

    pub fn models_load_source_key_hint(&self, source: String) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let res = rt.key_hints(vec![source.clone()]).await;
                let hint = res
                    .into_iter()
                    .next()
                    .and_then(|(_, r)| r.ok())
                    .flatten();
                (source, hint)
            },
            |(src, hint)| Msg::ModelsSourceKeyHint(src, hint),
        )
    }

    pub fn models_reveal_source_key(&mut self) -> Task<Msg> {
        let was_visible = self.models.source_key_revealed.is_some();
        self.models.conceal_source_key();
        if was_visible || self.models.detail_id.is_none() {
            return Task::none();
        }
        let gen = self.models.source_key_reveal_gen;
        let source = self.models.source.clone();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.reveal_source_key(source).await },
            move |res| Msg::ModelsSourceKeyRevealed(gen, res),
        )
    }

    pub fn models_copy_source_key(&self) -> Task<Msg> {
        let source = self.models.source.clone();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let key = rt.reveal_source_key(source).await?;
                let mut cb = arboard::Clipboard::new()
                    .map_err(|e| format!("打开剪贴板失败：{e}"))?;
                cb.set_text(key)
                    .map_err(|e| format!("写剪贴板失败：{e}"))?;
                Ok::<_, String>("来源密钥已复制（剪贴板对其他程序可见）".to_string())
            },
            |res: Result<String, String>| match res {
                Ok(m) => Msg::ShowToast { message: m, is_error: false },
                Err(e) => Msg::ShowToast { message: e, is_error: true },
            },
        )
    }

    pub fn models_copy_triple(&self, model: String) -> Task<Msg> {
        let source = self.models.source.clone();
        let (proto, base_url, endpoint) =
            resolve_model_endpoint(&source, &model, self.models.base_url());
        let Some(proto) = proto else {
            return Task::done(Msg::ShowToast {
                message: "该模型协议待确认，暂不支持复制接入三件套".into(),
                is_error: true,
            });
        };
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let key = rt.reveal_source_key(source).await?;
                let triple = format!(
                    "接口协议:{}\n接入地址:{base_url}\n完整端点:{endpoint}\n模型名称:{model}\nAPI Key:{key}",
                    proto.label()
                );
                let mut cb = arboard::Clipboard::new()
                    .map_err(|e| format!("打开剪贴板失败：{e}"))?;
                cb.set_text(triple)
                    .map_err(|e| format!("写剪贴板失败：{e}"))?;
                Ok::<_, String>("已复制三件套（接口地址 / 模型名 / 密钥）".to_string())
            },
            |res: Result<String, String>| match res {
                Ok(m) => Msg::ShowToast { message: m, is_error: false },
                Err(e) => Msg::ShowToast { message: e, is_error: true },
            },
        )
    }

    pub fn copy_model(&self, text: String) -> Task<Msg> {
        Task::perform(
            async move {
                match arboard::Clipboard::new() {
                    Ok(mut cb) => cb
                        .set_text(text)
                        .map(|()| "模型 ID 已复制".to_string())
                        .map_err(|e| format!("写剪贴板失败：{e}")),
                    Err(e) => Err(format!("打开剪贴板失败：{e}")),
                }
            },
            |res: Result<String, String>| match res {
                Ok(m) => Msg::ShowToast { message: m, is_error: false },
                Err(e) => Msg::ShowToast { message: e, is_error: true },
            },
        )
    }
}

pub fn report_line(r: &tokenscope_core::inject::Report) -> String {
    if let Some(e) = &r.error {
        format!("{} · 失败：{e}", r.label)
    } else {
        format!(
            "{} · 新增 {} / 更新 {} / 移除 {}{}{}",
            r.label,
            r.added,
            r.updated,
            r.removed,
            if r.selected { " · 已选中" } else { "" },
            if r.backup.is_empty() {
                String::new()
            } else {
                format!(" · 备份 {}", r.backup)
            }
        )
    }
}
