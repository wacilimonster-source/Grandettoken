//! 渠道管理动作：显隐/排序、密钥回显与引用、自定义渠道测试后保存。

use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::Task;
use tokenscope_core::custom::CustomChannel;

use crate::{DesktopApp, Msg, APP_VERSION};

impl DesktopApp {
    pub fn restore_all_channels(&mut self) -> Task<Msg> {
        let mut touched = self.cfg.user_touched_channels.clone();
        for c in self.snapshot.channels.iter().filter(|c| c.auto_hidden) {
            if !touched.iter().any(|x| x == &c.id) {
                touched.push(c.id.clone());
            }
        }
        self.save_cfg_and_refresh(move |c| {
            c.hidden_channels.clear();
            c.user_touched_channels = touched;
        })
    }

    pub fn move_channel(&mut self, id: String, delta: i32) -> Task<Msg> {
        let Some(order) = crate::ui::manage::channels_order::move_in_order(
            &self.cfg,
            &self.snapshot.channels,
            &id,
            delta,
        ) else {
            return Task::none();
        };
        self.save_cfg_local(move |c| {
            c.channel_order = order;
            // 手动排序后必须切到自定义顺序，否则刷新会按原排序覆盖回去。
            c.sort = "custom".into();
        })
    }

    pub fn load_key_meta(&self) -> Task<Msg> {
        let ids: Vec<String> = self
            .snapshot
            .channels
            .iter()
            .filter(|c| {
                c.auth_source != "app"
                    && c.auth_source != "web"
                    && c.id != "google-cloud"
                    && !c.id.starts_with("antigravity:")
            })
            .map(|c| c.id.clone())
            .collect();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let hints = rt.key_hints(ids.clone()).await;
                let links = rt.key_links(ids).await;
                (hints, links)
            },
            |(hints, links)| Msg::KeyMetaLoaded(hints, links),
        )
    }

    pub(super) fn conceal_channel_key(&mut self) {
        self.channel_form.revealed = None;
        self.channel_form.reveal_until = None;
        self.channel_form.reveal_gen += 1;
    }

    pub fn reveal_channel_key(&mut self, id: String) -> Task<Msg> {
        self.conceal_channel_key();
        let gen = self.channel_form.reveal_gen;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.reveal_channel_key(id.clone()).await.map(|key| (id, key)) },
            move |res| Msg::ChannelKeyRevealed(gen, res),
        )
    }

    pub fn copy_channel_key(&self, id: String) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let key = rt.reveal_channel_key(id).await?;
                match arboard::Clipboard::new() {
                    Ok(mut cb) => cb
                        .set_text(key)
                        .map(|()| "密钥已复制到剪贴板（其他程序可见）".to_string())
                        .map_err(|e| format!("写剪贴板失败：{e}")),
                    Err(e) => Err(format!("打开剪贴板失败：{e}")),
                }
            },
            |res: Result<String, String>| match res {
                Ok(m) => Msg::ShowToast {
                    message: m,
                    is_error: false,
                },
                Err(e) => Msg::ShowToast {
                    message: e,
                    is_error: true,
                },
            },
        )
    }

    pub fn set_key_ref(&mut self, channel: String, vault: String) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::future(async move {
            rt.set_key_ref(channel.clone(), vault).await?;
            Ok::<_, String>(channel)
        })
        .then(|res| match res {
            Ok(id) => Task::batch([
                Task::done(Msg::ShowToast {
                    message: format!("{id} 已改为引用密钥箱条目"),
                    is_error: false,
                }),
                Self::key_meta_refresh(),
            ]),
            Err(e) => Task::done(Msg::ShowToast {
                message: format!("设置密钥引用失败：{e}"),
                is_error: true,
            }),
        })
    }

    pub fn clear_key_ref(&mut self, channel: String) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::future(async move {
            rt.clear_key_ref(channel.clone()).await?;
            Ok::<_, String>(channel)
        })
        .then(|res| match res {
            Ok(id) => Task::batch([
                Task::done(Msg::ShowToast {
                    message: format!("{id} 已改回直接填写的密钥"),
                    is_error: false,
                }),
                Self::key_meta_refresh(),
            ]),
            Err(e) => Task::done(Msg::ShowToast {
                message: format!("清除密钥引用失败：{e}"),
                is_error: true,
            }),
        })
    }

    /// 保存渠道密钥；按渠道独立读草稿，成功前保留草稿，失败时用户可直接改完重试。
    pub fn save_channel_key(&mut self, id: String) -> Task<Msg> {
        let key = self
            .channel_form
            .key_drafts
            .get(&id)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if key.is_empty() {
            self.toast("密钥不能为空", true);
            return Task::none();
        }
        let rt = Arc::clone(&self.runtime);
        let saved_id = id.clone();
        Task::perform(
            async move { rt.set_key(id, key).await },
            move |res| Msg::ChannelKeySaved(saved_id.clone(), res),
        )
    }

    pub fn channel_key_saved(&mut self, id: String, res: Result<(), String>) -> Task<Msg> {
        match res {
            Ok(()) => {
                self.channel_form.key_drafts.remove(&id);
                if self.channel_form.editing_key_id.as_deref() == Some(id.as_str()) {
                    self.channel_form.editing_key_id = None;
                }
                self.toast("密钥已保存并刷新", false);
                Self::key_meta_refresh()
            }
            Err(e) => {
                self.toast(format!("保存密钥失败：{e}"), true);
                Task::none()
            }
        }
    }

    /// 两次点击确认后清除渠道密钥；成功后同步刷新尾号与引用状态。
    pub fn delete_channel_key(&mut self, id: String) -> Task<Msg> {
        if self.channel_form.delete_confirm.as_deref() != Some(id.as_str()) {
            self.channel_form.delete_confirm = Some(id.clone());
            self.toast("再点一次「确认清除」才会删除这把密钥", true);
            return Task::none();
        }
        let rt = Arc::clone(&self.runtime);
        Task::future(async move { rt.delete_key(id).await }).then(|res| match res {
            Ok(()) => Task::batch([
                Task::done(Msg::CancelDeleteChannelKey),
                Task::done(Msg::EditChannelKey(None)),
                Self::key_meta_refresh(),
                Task::done(Msg::ShowToast {
                    message: "密钥已清除".into(),
                    is_error: false,
                }),
            ]),
            Err(e) => Task::done(Msg::ShowToast {
                message: format!("清除密钥失败：{e}"),
                is_error: true,
            }),
        })
    }

    /// 密钥变更后重新取尾号与密钥箱引用，并补一轮数据刷新。
    fn key_meta_refresh() -> Task<Msg> {
        Task::batch([Task::done(Msg::LoadKeyMeta), Task::done(Msg::RefreshNow)])
    }

    pub fn invalidate_custom_test(&mut self) {
        self.channel_form.custom_rev += 1;
        self.channel_form.custom_testing_rev = None;
        self.channel_form.custom_tested_rev = None;
        self.channel_form.custom_test_report = None;
        self.channel_form.feedback.clear();
    }

    fn custom_from_form(&self) -> Result<CustomChannel, String> {
        let f = &self.channel_form;
        let short = if f.custom_short.trim().is_empty() {
            f.custom_name.trim().chars().take(2).collect::<String>()
        } else {
            f.custom_short.trim().to_string()
        };
        let scale = if f.custom_scale.trim().is_empty() {
            1.0
        } else {
            f.custom_scale
                .trim()
                .parse::<f64>()
                .map_err(|_| "换算倍数必须是数字".to_string())?
        };
        let body = {
            let raw = f.custom_body.trim();
            if raw.is_empty() {
                None
            } else {
                serde_json::from_str::<serde_json::Value>(raw)
                    .map_err(|e| format!("POST 请求体不是合法 JSON：{e}"))?;
                Some(raw.to_string())
            }
        };
        let ch = CustomChannel {
            id: f.custom_editing_id.clone().unwrap_or_default(),
            name: f.custom_name.trim().to_string(),
            short,
            color: if f.custom_color.trim().is_empty() {
                "#5b8def".into()
            } else {
                f.custom_color.trim().to_string()
            },
            url: f.custom_url.trim().to_string(),
            method: f.custom_method.trim().to_uppercase(),
            body,
            path: f.custom_path.trim().to_string(),
            scale,
            unit: f.custom_unit.trim().to_string(),
            probe_only: f.custom_probe_only,
            probe_url: {
                let u = f.custom_probe_url.trim();
                (!u.is_empty()).then(|| u.to_string())
            },
        };
        ch.validate()?;
        Ok(ch)
    }

    pub fn custom_edit(&mut self, id: String) {
        let Some(existing) = self
            .cfg
            .custom_channels
            .iter()
            .find(|c| c.id == id)
            .cloned()
        else {
            self.toast("该自定义渠道不存在，先刷新", true);
            return;
        };
        let f = &mut self.channel_form;
        f.custom_editing_id = Some(existing.id);
        f.custom_box_open = true;
        f.custom_adv_open = existing.method.eq_ignore_ascii_case("POST")
            || existing.probe_only
            || existing.probe_url.is_some()
            || (existing.scale - 1.0).abs() > 1e-6;
        f.custom_name = existing.name;
        f.custom_short = existing.short;
        f.custom_color = existing.color;
        f.custom_url = existing.url;
        f.custom_method = existing.method;
        f.custom_body = existing.body.unwrap_or_default();
        f.custom_path = existing.path;
        f.custom_scale = if (existing.scale - 1.0).abs() < 1e-6 {
            String::new()
        } else {
            format!("{}", existing.scale)
        };
        f.custom_unit = existing.unit;
        f.custom_probe_url = existing.probe_url.unwrap_or_default();
        f.custom_probe_only = existing.probe_only;
        f.custom_key.clear();
        f.custom_rev += 1;
        // 既有渠道直接允许仅改外观字段保存；修改取数参数时再要求重新测试。
        f.custom_tested_rev = Some(f.custom_rev);
        f.custom_testing_rev = None;
        f.custom_test_report = None;
        f.feedback.clear();
    }

    pub fn test_custom_channel(&mut self) -> Task<Msg> {
        let rev = self.channel_form.custom_rev;
        if self.channel_form.custom_saving_rev.is_some()
            || self.channel_form.custom_testing_rev == Some(rev)
        {
            return Task::none();
        }
        let ch = match self.custom_from_form() {
            Ok(ch) => ch,
            Err(e) => {
                self.toast(e, true);
                return Task::none();
            }
        };
        let key = self.channel_form.custom_key.trim().to_string();
        let editing_id = self.channel_form.custom_editing_id.clone();
        if key.is_empty() && editing_id.is_none() {
            self.toast("先填密钥再测试", true);
            return Task::none();
        }
        let form = &mut self.channel_form;
        form.custom_testing_rev = Some(rev);
        form.custom_tested_rev = None;
        form.custom_test_report = None;
        form.feedback = "正在测试连接…".into();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let effective_key = if !key.is_empty() {
                    key
                } else if let Some(eid) = editing_id {
                    rt.reveal_channel_key(eid).await?
                } else {
                    return Err("先填密钥再测试".into());
                };
                rt.custom_test(ch, effective_key).await
            },
            move |res| Msg::CustomTestDone(rev, res),
        )
    }

    pub fn submit_custom_channel(&mut self) -> Task<Msg> {
        if self.channel_form.custom_saving_rev.is_some() {
            return Task::none();
        }
        if self.channel_form.custom_tested_rev != Some(self.channel_form.custom_rev) {
            self.toast("自定义渠道必须先测试通过才能保存", true);
            return Task::none();
        }
        let ch = match self.custom_from_form() {
            Ok(ch) => ch,
            Err(e) => {
                self.toast(e, true);
                return Task::none();
            }
        };
        let key = self.channel_form.custom_key.trim().to_string();
        let editing = self.channel_form.custom_editing_id.is_some();
        if !editing && key.is_empty() {
            self.toast("密钥不能为空", true);
            return Task::none();
        }
        // 回执只清理已提交的草稿；保存期间仍可编辑下一笔。
        self.channel_form.custom_saving_rev = Some(self.channel_form.custom_rev);
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                if editing {
                    let opt_key = (!key.is_empty()).then_some(key);
                    match rt.custom_update(ch, opt_key).await {
                        Ok(id) => {
                            let _ = rt.refresh_now(APP_VERSION).await;
                            Ok(format!("已更新自定义渠道 {id}"))
                        }
                        Err(e) => Err(e),
                    }
                } else {
                    match rt.custom_add(ch, key).await {
                        Ok(id) => {
                            let _ = rt.refresh_now(APP_VERSION).await;
                            Ok(format!("已新增自定义渠道 {id}"))
                        }
                        Err(e) => Err(e),
                    }
                }
            },
            Msg::CustomSubmitDone,
        )
    }

    pub fn delete_custom_channel(&mut self, id: String) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let warning = rt.custom_remove(id.clone()).await?;
                let _ = rt.refresh_now(APP_VERSION).await;
                Ok::<_, String>((id, warning))
            },
            Msg::CustomDeleted,
        )
    }

    pub fn reveal_channel_done(&mut self, gen: u64, res: Result<(String, String), String>) {
        if gen != self.channel_form.reveal_gen {
            return;
        }
        match res {
            Ok(pair) => {
                self.channel_form.revealed = Some(pair);
                self.channel_form.reveal_until = Some(Instant::now() + Duration::from_secs(8));
            }
            Err(e) => self.toast(format!("读取密钥失败：{e}"), true),
        }
    }

    pub fn toggle_channel_card(&mut self, id: String) {
        if self.channel_form.open_cards.remove(&id) {
            self.conceal_channel_key();
            if self.channel_form.editing_key_id.as_deref() == Some(id.as_str()) {
                self.channel_form.editing_key_id = None;
            }
        } else {
            self.channel_form.open_cards.insert(id.clone());
            self.channel_form.editing_key_id = Some(id);
        }
    }

    pub fn probe_channel_inline(&mut self, id: String) -> Task<Msg> {
        if self.channel_form.probing.contains(&id) {
            return Task::none();
        }
        self.channel_form.probing.insert(id.clone());
        let rt = Arc::clone(&self.runtime);
        let target = id.clone();
        let id_done = id.clone();
        Task::perform(
            async move { rt.probe_channel(target).await },
            move |res| Msg::ChannelProbeDone(id_done.clone(), res),
        )
    }

    pub(super) fn reset_custom_form(&mut self) {
        let f = &mut self.channel_form;
        f.custom_editing_id = None;
        f.custom_adv_open = false;
        f.custom_name.clear();
        f.custom_short.clear();
        f.custom_color.clear();
        f.custom_url.clear();
        f.custom_method.clear();
        f.custom_body.clear();
        f.custom_path.clear();
        f.custom_scale.clear();
        f.custom_unit.clear();
        f.custom_probe_url.clear();
        f.custom_key.clear();
        f.custom_probe_only = false;
        self.invalidate_custom_test();
    }
}
