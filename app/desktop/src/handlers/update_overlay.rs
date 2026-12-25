//! 更新浮层与 AI 优惠浮层消息分派（从 `update_part1`/`update_part4` 拆出，保持单文件 ≤480 行）。

use std::sync::Arc;

use iced::Task;

use crate::overlay_state::{
    serialize_promo_cache, UpdatePhase, PROMO_PAGE_SIZE, PROMO_REFRESH_SEC, PROMO_STORAGE_KEY,
};
use crate::{DesktopApp, Msg, APP_VERSION};

impl DesktopApp {
    pub(crate) fn save_promo_cache(&self) -> Task<Msg> {
        let Some(raw) =
            serialize_promo_cache(&self.promo.items, &self.promo.read, self.promo.updated_at)
        else {
            return Task::none();
        };
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.set_ui_setting(PROMO_STORAGE_KEY.into(), raw).await },
            |res| match res {
                Ok(()) => Msg::Noop,
                Err(e) => Msg::ShowToast {
                    message: format!("保存优惠缓存失败：{e}"),
                    is_error: true,
                },
            },
        )
    }

    pub(crate) fn mark_promo_read(&mut self) -> Task<Msg> {
        let mut changed = false;
        for item in &self.promo.items {
            if self.promo.read.insert(item.url.clone()) {
                changed = true;
            }
        }
        if !changed {
            return Task::none();
        }
        self.save_promo_cache()
    }

    pub(super) fn update_overlay(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            // ── 更新检查 / 下载安装 / 跳过版本 ──
            Msg::ToggleUpdateCard => {
                // 主动点「新版本」时切到更新卡；未点它则从优惠/远程返回被覆盖的页面。
                self.show_update_card = self.show_promo || self.show_remote || !self.show_update_card;
                self.show_promo = false;
                self.show_remote = false;
                Task::none()
            }
            Msg::CheckUpdate => {
                if self.update_phase.is_busy() {
                    return Ok(Task::none());
                }
                self.update_progress = None;
                self.update_msg = "正在检查更新…".into();
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.check_update(APP_VERSION, true).await },
                    Msg::UpdateChecked,
                )
            }
            Msg::AutoCheckUpdate => {
                if !self.cfg.auto_check_update || self.update_phase.is_busy() {
                    return Ok(Task::none());
                }
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.check_update(APP_VERSION, false).await },
                    Msg::UpdateChecked,
                )
            }
            Msg::UpdateChecked(st) => {
                if st.checked_now || st.available {
                    self.run.about_update_dismissed = false;
                }
                if st.checked_now && st.error.is_none() {
                    self.cfg.last_check_at = Some(tokenscope_core::fetch::now_ts());
                }
                if st.available {
                    self.update_msg = format!("发现新版本 v{}", st.version);
                    self.update = Some(st);
                    if !self.update_phase.is_busy() {
                        self.update_phase = UpdatePhase::Ready;
                        self.update_progress = None;
                    }
                } else if st.checked_now && st.error.is_none() {
                    self.update_msg = format!("当前已是最新版本 v{}", st.current);
                    self.update = Some(st);
                    if !self.update_phase.is_busy() {
                        self.update_phase = UpdatePhase::Idle;
                        self.update_progress = None;
                    }
                } else if let Some(err) = &st.error {
                    // 网络/解析失败绝不抹掉已经发现的新版本，仅提示本次检查错误。
                    self.update_msg = err.clone();
                    if !self.update_phase.is_busy() {
                        self.update_progress = None;
                    }
                }
                Task::none()
            }
            Msg::UpdateInstall => {
                if self.update_phase.is_busy() {
                    return Ok(Task::none());
                }
                let Some(st) = self.update.clone().filter(|s| s.available) else {
                    self.toast("先检查更新", true);
                    return Ok(Task::none());
                };
                let (Some(url), Some(sig)) = (st.download_url.clone(), st.signature.clone()) else {
                    self.toast("更新清单缺少安装包或签名", true);
                    return Ok(Task::none());
                };
                let version = st.version.clone();
                let rt = Arc::clone(&self.runtime);
                let commander = Arc::clone(&self.commander);
                let was_commander_active = self.commander.status().active;
                self.update_phase = UpdatePhase::Downloading;
                self.update_progress = Some((0, None));
                self.update_msg = "正在下载并验签安装包…".into();
                Task::perform(
                    async move {
                        // 下载与验签阶段不占用 Maintenance 独占闸门（R1-P2-06），验签通过后再进入停服与安装。
                        let path = rt.download_verified_update(&version, &url, &sig).await?;
                        let maintenance = rt.begin_maintenance()?;
                        let prepared = maintenance.prepare_downloaded_update(path).await?;
                        let res = prepared.launch_with(|path| {
                            #[cfg(windows)]
                            {
                                use std::os::windows::process::CommandExt;
                                // 分离进程组并尝试脱离父 Job，避免安装器被父进程退出或自身清理流程牵连。
                                const DETACHED_PROCESS: u32 = 0x0000_0008;
                                const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
                                const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
                                let mut cmd = std::process::Command::new(path);
                                cmd.arg("/S").creation_flags(
                                    DETACHED_PROCESS
                                        | CREATE_NEW_PROCESS_GROUP
                                        | CREATE_BREAKAWAY_FROM_JOB,
                                );
                                match cmd.spawn() {
                                    Ok(_) => return Ok(()),
                                    Err(_) => {
                                        let mut fallback = std::process::Command::new(path);
                                        fallback.arg("/S").creation_flags(
                                            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
                                        );
                                        return fallback
                                            .spawn()
                                            .map(|_| ())
                                            .map_err(|e| format!("启动安装包失败：{e}"));
                                    }
                                }
                            }
                            #[cfg(not(windows))]
                            {
                                std::process::Command::new(path)
                                    .arg("/S")
                                    .spawn()
                                    .map(|_| ())
                                    .map_err(|e| format!("启动安装包失败：{e}"))
                            }
                        });
                        if res.is_err() && was_commander_active {
                            let _ = tokio::task::spawn_blocking(move || commander.start()).await;
                        }
                        res
                    },
                    Msg::UpdateInstalled,
                )
            }
            Msg::UpdateInstalled(res) => match res {
                Ok(()) => {
                    self.update_phase = UpdatePhase::Installing;
                    self.update_msg = "正在安装，完成后会自动重启".into();
                    iced::exit()
                }
                Err(e) => {
                    self.update_phase = UpdatePhase::Failed;
                    self.update_progress = None;
                    self.update_msg = e.clone();
                    self.toast(e, true);
                    self.commander_snap = self.commander.status();
                    Task::none()
                }
            },
            Msg::SkipUpdateVersion => {
                if self.update_phase.is_busy() {
                    return Ok(Task::none());
                }
                let Some(st) = self.update.clone().filter(|s| s.available) else {
                    return Ok(Task::none());
                };
                let version = st.version.clone();
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.skip_update_version(version.clone()).await.map(|()| version) },
                    Msg::SkipUpdateVersionDone,
                )
            }
            Msg::SkipUpdateVersionDone(res) => match res {
                Ok(v) => {
                    self.update = None;
                    self.show_update_card = false;
                    self.run.about_update_dismissed = false;
                    self.update_phase = UpdatePhase::Idle;
                    self.update_progress = None;
                    self.update_msg = format!("已跳过 {v}，下次发布新版本再提醒");
                    self.toast("已跳过这个版本", false);
                    Task::none()
                }
                Err(e) => {
                    self.toast(format!("跳过该版本失败：{e}"), true);
                    Task::none()
                }
            },
            Msg::DismissAboutUpdate => {
                self.run.about_update_dismissed = true;
                Task::none()
            }

            // ── 底栏导航与页面切换 ──
            Msg::PickHomeLayout(layout) => {
                self.show_promo = false;
                self.show_remote = false;
                self.detail_id = None;
                self.show_update_card = false;
                if self.win.manage_open {
                    self.conceal_manage_secrets_and_drafts();
                    self.win.manage_open = false;
                }
                self.update(Msg::SetLayout(layout))
            }
            Msg::ToggleManage => {
                self.show_update_card = false;
                if self.show_promo || self.show_remote {
                    self.show_promo = false;
                    self.show_remote = false;
                    self.detail_id = None;
                    if self.win.manage_open {
                        Task::none()
                    } else {
                        self.update(Msg::OpenManage)
                    }
                } else if self.win.manage_open {
                    self.update(Msg::CloseManage)
                } else {
                    self.update(Msg::OpenManage)
                }
            }
            Msg::ToggleManageTab(tab) => {
                self.show_update_card = false;
                if !self.show_promo && !self.show_remote && self.win.manage_open && self.manage_tab == tab {
                    self.update(Msg::CloseManage)
                } else {
                    self.update(Msg::OpenManageTab(tab))
                }
            }

            // ── AI 优惠浮层 ──
            Msg::TogglePromoOverlay => {
                self.show_remote = false;
                self.show_promo = !self.show_promo;
                if self.show_promo {
                    self.run.hotkey_recording = false;
                    self.promo.shown = PROMO_PAGE_SIZE;
                    let read_task = self.mark_promo_read();
                    let now = tokenscope_core::fetch::now_ts();
                    let stale = self.promo.items.is_empty()
                        || now - self.promo.updated_at > PROMO_REFRESH_SEC;
                    if stale {
                        Task::batch([read_task, self.update(Msg::FetchPromo)])
                    } else {
                        read_task
                    }
                } else {
                    Task::none()
                }
            }
            Msg::ClosePromoOverlay => {
                self.show_promo = false;
                Task::none()
            }
            Msg::FetchPromo => {
                if self.promo.refreshing {
                    return Ok(Task::none());
                }
                self.promo.refreshing = true;
                self.promo.failed = false;
                if self.promo.items.is_empty() {
                    self.promo.text = "正在拉取 AI 优惠…".into();
                }
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.fetch_promo_items().await },
                    Msg::PromoItemsLoaded,
                )
            }
            Msg::PromoItemsLoaded(res) => {
                self.promo.refreshing = false;
                match res {
                    Ok(items) => {
                        self.promo.failed = false;
                        self.promo.items = items;
                        self.promo.updated_at = tokenscope_core::fetch::now_ts();
                        self.promo.text = format!("{} 条优惠", self.promo.items.len());
                        if self.show_promo {
                            return Ok(self.mark_promo_read());
                        }
                        return Ok(self.save_promo_cache());
                    }
                    Err(e) => {
                        self.promo.failed = true;
                        self.promo.text = e.clone();
                        if self.show_promo {
                            self.toast(e, true);
                        }
                    }
                }
                Task::none()
            }
            Msg::PromoQuery(q) => {
                self.promo.query = q;
                self.promo.shown = PROMO_PAGE_SIZE;
                Task::none()
            }
            Msg::PromoLoadMore => {
                self.promo.shown = self.promo.shown.saturating_add(PROMO_PAGE_SIZE);
                Task::none()
            }
            Msg::PromoToggleExpand(url) => {
                if !self.promo.expanded.remove(&url) {
                    self.promo.expanded.insert(url);
                }
                Task::none()
            }
            Msg::MarkPromoRead => self.mark_promo_read(),
            Msg::PromoLoaded(txt) => {
                self.promo.text = txt;
                Task::none()
            }
            Msg::OpenUrl(url) => {
                if let Err(e) = open::that(&url) {
                    self.toast(format!("无法打开详情：{e}"), true);
                }
                Task::none()
            }
            other => return Err(other),
        })
    }
}
