//! 刷新/启动页动作：数值校验落盘、体检、诊断导出与日志目录。

use std::sync::Arc;

use iced::Task;

use crate::{DesktopApp, Msg, APP_VERSION};

impl DesktopApp {
    pub fn load_diag_info(&mut self) -> Task<Msg> {
        // 以日志模块的实际状态为准；异步切换失败回滚后，界面也能立刻恢复。
        self.run.verbose = tokenscope_core::diaglog::is_verbose();
        let rt = Arc::clone(&self.runtime);
        Task::perform(async move { rt.diag_log_info() }, Msg::DiagInfoLoaded)
    }

    pub fn apply_diag_info(&mut self, res: Result<tokenscope_runtime::diag::DiagLogInfo, String>) {
        match res {
            Ok(info) => {
                self.run.log_path = info.path.clone();
                self.run.log_size = info.size;
                self.run.log_session = info.session.clone();
                self.run.log_enabled = info.enabled;
                self.run.info = format!(
                    "日志 {} · {} · 会话 {}",
                    if info.enabled { "开启" } else { "关闭" },
                    info.size,
                    info.session
                );
            }
            Err(e) => {
                self.run.info = format!("读取日志信息失败：{e}");
            }
        }
    }

    pub fn set_run_field(&mut self, index: u8, value: String) {
        match index {
            0 => self.run.active = value,
            1 => self.run.idle = value,
            2 => self.run.backoff = value,
            3 => self.run.warn = value,
            4 => self.run.crit = value,
            5 => self.run.floor = value,
            7 => self.run.dwell = value,
            _ => {}
        }
    }

    pub fn copy_diag_report(&mut self) -> Task<Msg> {
        if self.run.report.is_empty() {
            self.toast("请先运行体检", true);
            return Task::none();
        }
        self.update(Msg::CopyText(self.run.report.clone()))
    }

    pub fn copy_diag_log(&mut self) -> Task<Msg> {
        if self.run.log_copy_busy {
            return Task::none();
        }
        self.run.log_copy_busy = true;
        self.run.log_copy_gen += 1;
        let gen = self.run.log_copy_gen;
        Task::perform(
            async {
                tokio::task::spawn_blocking(|| tokenscope_core::diaglog::tail_lines(600))
                    .await
                    .map_err(|e| e.to_string())
            },
            move |res| Msg::DiagLogCopyLoaded(gen, res),
        )
    }

    pub fn diag_log_copy_loaded(&mut self, gen: u64, res: Result<Vec<String>, String>) -> Task<Msg> {
        if gen != self.run.log_copy_gen || !self.run.log_copy_busy {
            return Task::none();
        }
        self.run.log_copy_busy = false;
        match res {
            Ok(lines) if lines.iter().all(|s| s.trim().is_empty()) => {
                self.log_tail.clear();
                self.toast("当前没有可复制的日志", true);
                Task::none()
            }
            Ok(lines) => {
                // 预览和剪贴板来自同一次读取，避免滚动或清空时拿到两份不同日志。
                self.log_tail = lines[lines.len().saturating_sub(120)..].join("\n");
                self.update(Msg::CopyText(lines.join("\n")))
            }
            Err(e) => {
                self.toast(format!("读取日志失败：{e}"), true);
                Task::none()
            }
        }
    }

    pub fn clear_diag_log_preview(&mut self) {
        self.run.log_copy_gen += 1;
        self.run.log_copy_busy = false;
        self.log_tail.clear();
    }

    pub fn copy_share_link(&mut self, platform: String) -> Task<Msg> {
        if self.run.share_busy.is_some() {
            return Task::none();
        }
        self.run.share_busy = Some(platform.clone());
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let link = rt.download_link(&platform).await?;
                let mut cb = arboard::Clipboard::new()
                    .map_err(|e| format!("打开剪贴板失败：{e}"))?;
                cb.set_text(link)
                    .map_err(|e| format!("写剪贴板失败：{e}"))?;
                Ok::<_, String>(if platform == "android" {
                    "安卓 APK 下载直链已复制".to_string()
                } else {
                    "Windows 安装包下载直链已复制".to_string()
                })
            },
            Msg::ShareLinkDone,
        )
    }

    pub fn share_link_done(&mut self, res: Result<String, String>) {
        self.run.share_busy = None;
        match res {
            Ok(m) => self.toast(m, false),
            Err(e) => self.toast(format!("复制下载直链失败：{e}"), true),
        }
    }

    pub fn save_run_field(&mut self, index: u8) -> Task<Msg> {
        match index {
            0 => match self.run.active.trim().parse::<u64>() {
                Ok(v) if (10..=3600).contains(&v) => {
                    self.run.active = v.to_string();
                    self.save_cfg_and_refresh(move |c| c.active_interval_sec = v)
                }
                _ => {
                    self.toast("活动间隔须在 10–3600 秒", true);
                    Task::none()
                }
            },
            1 => match self.run.idle.trim().parse::<u64>() {
                Ok(v) if (30..=7200).contains(&v) => {
                    self.run.idle = v.to_string();
                    self.save_cfg(move |c| c.idle_interval_sec = v)
                }
                _ => {
                    self.toast("空闲间隔须在 30–7200 秒", true);
                    Task::none()
                }
            },
            2 => match self.run.backoff.trim().parse::<u64>() {
                Ok(v) if (30..=7200).contains(&v) => {
                    self.run.backoff = v.to_string();
                    self.save_cfg(move |c| c.backoff_interval_sec = v)
                }
                _ => {
                    self.toast("退避间隔须在 30–7200 秒", true);
                    Task::none()
                }
            },
            3 => match self.run.warn.trim().parse::<f64>() {
                Ok(v) if (1.0..=99.0).contains(&v) => {
                    self.run.warn = format!("{v:.0}");
                    self.save_cfg_and_refresh(move |c| c.warn_percent = v)
                }
                _ => {
                    self.toast("预警阈值须在 1–99", true);
                    Task::none()
                }
            },
            4 => match self.run.crit.trim().parse::<f64>() {
                Ok(v) if (0.0..=98.0).contains(&v) => {
                    self.run.crit = format!("{v:.0}");
                    self.save_cfg_and_refresh(move |c| c.crit_percent = v)
                }
                _ => {
                    self.toast("红线阈值须在 0–98", true);
                    Task::none()
                }
            },
            5 => match self.run.floor.trim().parse::<f64>() {
                Ok(v) if v.is_finite() && (1.0..=1_000_000.0).contains(&v) => {
                    let rounded = v.round();
                    self.run.floor = format!("{rounded:.0}");
                    self.save_cfg_and_refresh(move |c| c.money_floor = rounded)
                }
                _ => {
                    self.toast("余额底线须为不小于 1 的数字", true);
                    Task::none()
                }
            },
            7 => match self.run.dwell.trim().parse::<u64>() {
                Ok(v) if (4..=86_400).contains(&v) => {
                    self.run.dwell = v.to_string();
                    self.save_cfg(move |c| c.pill_dwell_sec = v)
                }
                _ => {
                    self.toast("胶囊停留须在 4–86400 秒", true);
                    Task::none()
                }
            },
            _ => Task::none(),
        }
    }

    pub fn toggle_diag_verbose(&mut self) -> Task<Msg> {
        let on = !self.run.verbose;
        let prev = self.run.verbose;
        self.run.verbose = on;
        let rt = Arc::clone(&self.runtime);
        Task::future(async move {
            rt.diag_log_verbose(on).await?;
            // 运行时目前会吞掉落盘错误；用内存配置做后置校验，失败时仍能回滚。
            if rt.get_config().diag_verbose != on {
                return Err("详细日志设置未写入配置".to_string());
            }
            Ok(on)
        })
        .then(move |res| match res {
            Ok(on) => Task::batch([
                Task::done(Msg::ShowToast {
                    message: format!("详细日志已{}", if on { "打开" } else { "关闭" }),
                    is_error: false,
                }),
                Task::done(Msg::LoadDiagInfo),
            ]),
            Err(e) => {
                // 运行时可能已经改了全局开关，失败时必须连同 UI 状态一起回滚。
                tokenscope_core::diaglog::set_verbose(prev);
                Task::batch([
                    Task::done(Msg::ShowToast {
                        message: format!("切换详细日志失败：{e}"),
                        is_error: true,
                    }),
                    Task::done(Msg::LoadDiagInfo),
                ])
            }
        })
    }

    pub fn run_diagnostic(&mut self) -> Task<Msg> {
        self.run.diag_busy = true;
        self.run.note = "体检中（逐渠道真打请求，最多十几秒）…".into();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.run_diagnostic(APP_VERSION).await },
            Msg::DiagnosticDone,
        )
    }

    pub fn diag_export(&mut self) -> Task<Msg> {
        self.run.export_busy = true;
        self.run.note = "正在导出…".into();
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let report = rt.diag_export(APP_VERSION).await;
                let mut cb = arboard::Clipboard::new()
                    .map_err(|e| format!("打开剪贴板失败：{e}"))?;
                cb.set_text(report)
                    .map_err(|e| format!("写剪贴板失败：{e}"))?;
                Ok("诊断包已复制 · 可直接粘贴给 AI 排查".to_string())
            },
            Msg::DiagExportDone,
        )
    }
}
