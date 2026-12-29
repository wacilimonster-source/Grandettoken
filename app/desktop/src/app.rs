//! 应用状态与启动：窗口几何、形态切换、空闲节拍。

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::Task;
use tokenscope_core::codex_reset::Advice;
use tokenscope_core::config::Config;
use tokenscope_core::store::VaultItem;
use crate::ui::detail::quota_plan_data::PlanSettings;
use crate::ui::home::quota_banner::PlanEvent;
use tokenscope_runtime::commander::CommanderService;
use tokenscope_runtime::sync_svc::SyncBrief;
use tokenscope_runtime::updater::UpdateState;
use tokenscope_runtime::{AppRuntime, UiSnapshot};

use crate::detail_state::DetailState;
use crate::msg::Msg;
use crate::overlay_state::PromoUiState;
use crate::remote_state::RemoteUiState;
use crate::toast::ToastQueue;
use crate::tray::DesktopTray;
use crate::ui::manage::channels::ChannelFormState;
use crate::ui::manage::ManageTab;
use crate::window_form::{PanelLayout, WindowForm, WindowMachine};
use crate::APP_VERSION;

/// `quota_plan_events()` 帧内缓存：按单调快照代际、分钟槽与计划/订阅版本精准失效，无指针复用风险。
#[derive(Debug, Default)]
pub(crate) struct PlanEventsCache {
    key: Option<(u64, i64, u64, u64, i64)>,
    events: Vec<PlanEvent>,
    #[cfg(test)]
    pub(crate) computes: usize,
}

/// 先按工作区夹住逻辑尺寸，再统一走 iced resize；外部 SetWindowPos 会留下未重绘表面。
pub fn fit_task(size: iced::Size, min_height: f32) -> Task<Msg> {
    iced::window::get_latest().and_then(move |id| {
        iced::window::run_with_handle(id, move |handle| {
            if let raw_window_handle::RawWindowHandle::Win32(w) = handle.as_raw() {
                crate::win32::clamp_logical_size(w.hwnd.get(), size.width, size.height, min_height)
            } else {
                (size.width, size.height)
            }
        })
        .map(move |(w, h)| Msg::ResizeTo(w, h))
    })
}

pub struct DesktopApp {
    pub runtime: Arc<AppRuntime>,
    pub snapshot: Arc<UiSnapshot>,
    pub snapshot_rev: u64,
    pub cfg: Config,
    pub cfg_gen: u64,
    pub win: WindowMachine,
    pub detail_id: Option<String>,
    pub expiry_only: bool,
    pub codex_advice: Option<Advice>,
    pub codex_status: String,
    pub codex_profile: tokenscope_core::codex_reset::Profile,
    /// Codex 账号订阅截止日缓存；由 Snapshot 刷新，避免每帧 view 读 SQLite。
    pub codex_subs: std::collections::HashMap<String, i64>,
    pub codex_subs_rev: u64,
    pub ledger_cache: std::collections::HashMap<String, Vec<tokenscope_core::store::ChangeEntry>>,
    pub detail: DetailState,
    pub manage_tab: ManageTab,
    pub manage_return: crate::handlers::ManageReturn,
    pub channel_form: ChannelFormState,
    pub refreshing: bool,
    pub update_msg: String,
    pub log_tail: String,
    pub vault_query: String,
    pub vault_form: crate::ui::manage::vault::VaultFormState,
    pub vault_sort: u8,
    pub vault_delete_pending: Option<(String, Vec<String>, Vec<String>)>,
    pub vault_items: Vec<VaultItem>,
    pub vault_models: crate::vault_models_state::VaultModelsState,
    pub channel_model_counts: std::collections::HashMap<String, usize>,
    pub vault_revealed: Option<(String, String)>,
    pub vault_reveal_until: Option<Instant>,
    pub vault_reveal_gen: u64,
    pub commander: Arc<CommanderService>,
    pub commander_snap: tokenscope_runtime::commander::CommanderSnapshot,
    pub sync_brief: SyncBrief,
    pub promo: PromoUiState,
    pub plan_settings: PlanSettings,
    pub plan_settings_rev: u64,
    pub(crate) plan_events_cache: RefCell<PlanEventsCache>,
    pub checkin_days: Vec<(String, Vec<tokenscope_core::store::CheckinDayAgg>)>,
    pub checkin_history: Vec<(String, tokenscope_core::store::CheckinRow)>,
    pub checkin_first_ts: std::collections::HashMap<String, i64>,
    pub checkin_month_credits: f64,
    pub checkin_error: Option<String>,
    pub checkin_filter: String,
    pub checkin_busy: Option<String>,
    pub checkin_note: String,
    pub gateway: crate::gateway_state::GatewayState,
    pub sync: crate::sync_state::SyncUiState,
    pub run: crate::run_state::RunState,
    pub visible_flag: Arc<AtomicBool>,
    pub tray: Option<DesktopTray>,
    pub tray_tx: tokio::sync::broadcast::Sender<crate::tray::TrayAction>,
    pub toast: ToastQueue,
    pub startup_note: Option<String>,
    pub banner_dismissed: bool,
    pub win_move_pending: bool,
    pub win_move_gen: u64,
    pub focus_index: Option<usize>,
    pub manage_focus: Option<usize>,
    pub show_promo: bool,
    pub show_remote: bool,
    pub remote: RemoteUiState,
    pub show_update_card: bool,
    pub folded: Vec<String>,
    pub fold_open: bool,
    pub refresh_flash: bool,
    pub refresh_gen: u64,
    pub quitting: bool,
    pub update: Option<UpdateState>,
    pub update_phase: crate::overlay_state::UpdatePhase,
    /// 更新下载进度：(已收字节, 总字节)。不持久化，下载结束即清空。
    pub update_progress: Option<(u64, Option<u64>)>,
    pub ag_names: std::collections::HashMap<String, String>,
    pub ag_path: String,
    pub pill_index: usize,
    pub pill_next: Instant,
    pub pill_peek_gen: u64,
    pub dock_hover_gen: u64,
    pub dock_preview: Option<crate::window_form::DockSide>,
    pub dock_hover_pending: bool,
    pub dock_collapse_pending: bool,
    pub dock_collapse_gen: u64,
    pub dock_ignore_exit_until: Instant,
    pub self_move_until: Instant,
    pub _instance_guard: Option<crate::win32::InstanceGuard>,
}

fn default_db_path() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join("com.wacil.tokenscope"))
        .unwrap_or_else(std::env::temp_dir)
        .join("tokenscope.db")
}

impl DesktopApp {
    /// 兼容测试与无参启动；正式入口按 `--hidden` 走 [`Self::new_with_hidden`]。
    #[allow(dead_code)]
    pub(crate) fn new() -> (Self, Task<Msg>) {
        Self::new_with_hidden(false)
    }

    pub(crate) fn new_with_hidden(hidden: bool) -> (Self, Task<Msg>) {
        let db_path = default_db_path();
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
            tokenscope_core::diaglog::set_dir(parent.to_path_buf());
        }
        let runtime = match AppRuntime::open(&db_path) {
            Ok(rt) => rt,
            Err(e) => {
                let msg = format!(
                    "无法打开本地数据库 {}\n\n原因：{e}\n\n请检查磁盘空间、文件权限或是否被其他进程占用。",
                    db_path.display()
                );
                tokenscope_core::diaglog::write_keyed("boot", "db-open-failed", &msg);
                crate::notify::fatal_error_dialog("Grandettoken 启动失败", &msg);
                std::process::exit(1);
            }
        };
        let cfg = runtime.get_config();
        tokenscope_core::diaglog::set_verbose(cfg.diag_verbose);
        let cfg_for_run = cfg.clone();
        let mut win = WindowMachine::default();
        win.visible = !hidden;
        win.layout = PanelLayout::parse(&cfg.panel_layout);
        win.form = WindowForm::resolve(&cfg.form, cfg.compact_enabled);

        let visible_flag = Arc::new(AtomicBool::new(!hidden));
        let vis_clone = Arc::clone(&visible_flag);
        runtime.attach_progress_sink(APP_VERSION.to_string());
        runtime.spawn_poll_loop(APP_VERSION.to_string(), move || {
            vis_clone.load(Ordering::Relaxed)
        });
        runtime.spawn_google_cloud_loop(APP_VERSION.to_string());
        runtime.spawn_gateway_autostart();
        runtime.spawn_checkin_scheduler(APP_VERSION.to_string());
        runtime.spawn_vault_ref_rebuild();
        runtime.spawn_sync_loop();

        let commander = Arc::new(CommanderService::default());
        let commander_note = if cfg.commander_autostart {
            if runtime.config_broken.load(Ordering::Relaxed) {
                Some("配置损坏，已跳过 Gemini 本机代理自启".to_string())
            } else {
                commander.start().err().map(|e| format!("Gemini 本机代理启动失败：{e}"))
            }
        } else {
            None
        };
        let commander_snap = commander.status();
        let sync_brief = SyncBrief::default();
        let snapshot = runtime.subscribe_snapshot().borrow().clone();
        let startup_note = match (runtime.take_startup_error(), commander_note) {
            (Some(a), Some(b)) => Some(format!("{a}；{b}")),
            (a, b) => a.or(b),
        };

        let folded = load_folded(&runtime);
        let (tray_tx, _) = tokio::sync::broadcast::channel(16);
        let tray = DesktopTray::build(tray_tx.clone()).ok();
        crate::hotkey::init(tray_tx.clone());
        crate::win32_wake::spawn_wake_listener(tray_tx.clone());
        let size = win.logical_size(&cfg.font_scale, 380.0, 200.0, 0.0);
        let min_height = win.min_logical_height();
        let pin_init = cfg.always_on_top;
        let win_x = cfg.win_x;
        let win_y = cfg.win_y;
        let restore_w = size.width;
        let restore_h = size.height;
        let init_rt = Arc::clone(&runtime);
        let hotkey_init = cfg.hotkey.clone();
        let autostart_init = cfg.autostart;
        let mut init_tasks = vec![
            Task::done(Msg::SyncRefresh),
            fit_task(size, min_height),
            // 位图图标按窗口的物理像素重采样；拿到缩放比之前先按 100% 出图。
            Task::done(Msg::RefreshScaleFactor),
            iced::window::get_latest().and_then(move |id| {
                iced::window::run_with_handle(id, move |handle| {
                    if let raw_window_handle::RawWindowHandle::Win32(w) = handle.as_raw() {
                        crate::win32::apply_native_chrome(w.hwnd.get(), pin_init);
                        if let (Some(x), Some(y)) = (win_x, win_y) {
                            crate::win32::place_initial(
                                w.hwnd.get(),
                                x,
                                y,
                                restore_w,
                                restore_h,
                                min_height,
                            );
                        }
                    }
                })
                .map(|_| Msg::Tick)
            }),
            Task::perform(
                async move { let _ = init_rt.refresh_now(APP_VERSION).await; },
                |_| Msg::RefreshDone,
            ),
        ];
        if !hotkey_init.is_empty() {
            init_tasks.push(Task::perform(
                crate::hotkey::set(hotkey_init),
                Msg::StartupHotkeyResult,
            ));
        }
        let apply = async move { let _ = crate::autostart::apply(autostart_init).await; };
        init_tasks.push(Task::perform(apply, |_| Msg::Tick));
        if cfg.auto_check_update {
            let rt = Arc::clone(&runtime);
            init_tasks.push(Task::perform(
                async move { rt.check_update(APP_VERSION, false).await },
                Msg::UpdateChecked,
            ));
        }
        // 启动 3 秒后（避开首轮多渠道并发取数峰值）后台静默拉取一次 AI 优惠。
        init_tasks.push(Task::perform(
            async move { tokio::time::sleep(Duration::from_secs(3)).await },
            |_| Msg::FetchPromo,
        ));
        // 启动稳定后回收一次工作集：托盘常驻时物理内存占用更低。
        init_tasks.push(Task::perform(
            async move { tokio::time::sleep(Duration::from_secs(4)).await },
            |_| Msg::TrimWorkingSet,
        ));
        let task = Task::batch(init_tasks);
        let plan_settings = runtime
            .ui_setting("quota_usage_plan_v1")
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        let promo = PromoUiState::load(&runtime);
        let sync_client_id = cfg.sync_oauth_client_id.clone().unwrap_or_default();
        let ag_names = cfg.antigravity_account_names.clone();
        let ag_path = cfg.antigravity_cli_path.clone().unwrap_or_default();
        let sync_labels = cfg.sync_platform_labels.clone();
        let vault_sort = crate::handlers::vault_admin::load_vault_sort(&runtime);
        let remote = RemoteUiState::load(&runtime);

        (
            Self {
                runtime, snapshot, snapshot_rev: 0, cfg, cfg_gen: 0, win, detail_id: None, expiry_only: false,
                codex_advice: None, codex_status: String::new(),
                codex_profile: tokenscope_core::codex_reset::Profile::default(),
                codex_subs: std::collections::HashMap::new(), codex_subs_rev: 0,
                ledger_cache: std::collections::HashMap::new(), detail: DetailState::default(),
                manage_tab: ManageTab::Index, manage_return: crate::handlers::ManageReturn::Index, channel_form: ChannelFormState::default(),
                refreshing: true, update_msg: String::new(), log_tail: String::new(), vault_query: String::new(),
                vault_form: crate::ui::manage::vault::VaultFormState::default(), vault_sort,
                vault_delete_pending: None, vault_items: Vec::new(),
                vault_models: crate::vault_models_state::VaultModelsState::default(),
                channel_model_counts: std::collections::HashMap::new(),
                vault_revealed: None,
                vault_reveal_until: None, vault_reveal_gen: 0, commander, commander_snap, sync_brief,
                promo, plan_settings, plan_settings_rev: 0,
                plan_events_cache: RefCell::new(PlanEventsCache::default()),
                checkin_days: Vec::new(), checkin_history: Vec::new(),
                checkin_first_ts: std::collections::HashMap::new(), checkin_month_credits: 0.0,
                checkin_error: None, checkin_filter: String::new(),
                checkin_busy: None, checkin_note: String::new(),
                gateway: crate::gateway_state::GatewayState::default(),
                sync: crate::sync_state::SyncUiState { client_id: sync_client_id, labels: sync_labels, ..Default::default() },
                run: crate::run_state::RunState::from_cfg(&cfg_for_run),
                visible_flag, tray, tray_tx, toast: ToastQueue::default(), startup_note,
                banner_dismissed: false, win_move_pending: false, win_move_gen: 0, folded,
                focus_index: None, manage_focus: None, show_promo: false,
                show_remote: false, remote,
                show_update_card: false, fold_open: false,
                refresh_flash: false, refresh_gen: 0, quitting: false, update: None,
                update_phase: crate::overlay_state::UpdatePhase::Idle, update_progress: None,
                ag_names, ag_path, pill_index: 0, pill_next: Instant::now(), pill_peek_gen: 0,
                dock_hover_gen: 0, dock_preview: None, dock_hover_pending: false,
                dock_collapse_pending: false, dock_collapse_gen: 0,
                dock_ignore_exit_until: Instant::now(), self_move_until: Instant::now(), _instance_guard: None,
            },
            task,
        )
    }

    pub fn title(&self) -> String {
        "Grandettoken".into()
    }

    /// 从 runtime 设置里一次性读出 Codex 各账号的订阅截止日。
    pub fn refresh_codex_subs(&mut self) {
        let mut subs = std::collections::HashMap::new();
        for c in self.snapshot.channels.iter().filter(|c| c.id == "codex") {
            let Some(scope) = c.quota_plan_scope.as_deref() else {
                continue;
            };
            let key = format!("codex_reset_profile_v1:{scope}");
            if let Some(raw) = self.runtime.ui_setting(&key) {
                if let Ok(p) =
                    serde_json::from_str::<tokenscope_core::codex_reset::Profile>(&raw)
                {
                    if let Some(at) = p.sub_end_at.filter(|at| *at > 0) {
                        subs.insert(scope.to_string(), at);
                    }
                }
            }
        }
        if self.codex_subs != subs {
            self.codex_subs = subs;
            self.codex_subs_rev = self.codex_subs_rev.wrapping_add(1);
        }
    }

    pub fn set_plan_settings(&mut self, next: PlanSettings) {
        self.plan_settings = next;
        self.plan_settings_rev = self.plan_settings_rev.wrapping_add(1);
    }

    pub fn quota_plan_events(&self) -> Vec<PlanEvent> {
        self.quota_plan_events_at(tokenscope_core::fetch::now_ts())
    }

    pub fn quota_plan_events_at(&self, now: i64) -> Vec<PlanEvent> {
        let stale = self.cfg.stale_after_sec.max(60);
        let key = (
            self.snapshot_rev,
            now / 60,
            self.plan_settings_rev,
            self.codex_subs_rev,
            stale,
        );
        let mut cache = self.plan_events_cache.borrow_mut();
        if cache.key == Some(key) {
            return cache.events.clone();
        }
        let events = crate::ui::home::quota_banner::events(
            &self.snapshot.channels,
            &self.plan_settings,
            &self.codex_subs,
            now,
            stale,
        );
        cache.key = Some(key);
        cache.events = events.clone();
        #[cfg(test)]
        {
            cache.computes += 1;
        }
        events
    }

    /// 底栏「优惠 · N 条新」：按 URL 去重，打开优惠层后清零。
    pub fn promo_new(&self) -> usize {
        self.promo.unread_count()
    }

    /// 吸附时强制置顶，解除时按用户配置恢复。
    pub(crate) fn set_topmost(on: bool) -> Task<Msg> {
        let level = if on {
            iced::window::Level::AlwaysOnTop
        } else {
            iced::window::Level::Normal
        };
        iced::window::get_latest().and_then(move |id| iced::window::change_level(id, level))
    }

    /// 按当前文本重算窗口尺寸（不标记 self-move，拖动中也可安全调用）。
    pub fn fit_current_size(&self) -> Task<Msg> {
        // 吸附收起条由 dock_layout 固定为 8×64；Snapshot 的 fit 不能把它撑回形态尺寸。
        if self.win.docked.is_some() && !self.win.dock_open {
            return Task::none();
        }
        fit_task(self.form_logical_size(), self.win.min_logical_height())
    }

    pub fn sync_window_size(&mut self) -> Task<Msg> {
        // 程序化改尺寸/位置会被 Windows 当作“用户移动”，贴边开启时误触发吸附。
        self.self_move_until = Instant::now() + Duration::from_millis(1500);
        let size = self.form_logical_size();
        let min_height = self.win.min_logical_height();
        if let Some(side) = self.win.docked {
            let open = self.win.dock_open;
            return iced::window::get_latest().and_then(move |id| {
                iced::window::run_with_handle(id, move |handle| {
                    if let raw_window_handle::RawWindowHandle::Win32(w) = handle.as_raw() {
                        crate::win32::dock_layout(
                            w.hwnd.get(),
                            side,
                            open,
                            size.width,
                            size.height,
                            min_height,
                        );
                    }
                })
                .map(|_| Msg::Tick)
            });
        }
        crate::win32::reset_dock_anchor();
        fit_task(size, min_height)
    }

    /// 空闲 30 秒；速览 1 秒、详情/同步倒计时 5 秒、胶囊与托盘数字按 pill_dwell。
    pub fn tick_ms(&self) -> u64 {
        if !self.win.peek_open
            && self.win.manage_open
            && self.manage_tab == ManageTab::Commander
            && self.commander_snap.active
        {
            return 2_000;
        }
        let sync_cooldown = self.win.manage_open
            && self.manage_tab == ManageTab::Sync
            && self
                .sync
                .preview
                .as_ref()
                .and_then(|p| p.next_allowed_at)
                .is_some_and(|at| at > tokenscope_core::fetch::now_ts());
        crate::app_sizes::tick_interval_ms(
            self.win.form,
            self.win.docked.is_some() && !self.win.dock_open,
            self.win.peek_open,
            self.detail_id.is_some(),
            sync_cooldown,
            self.tray.is_some(),
            self.cfg.pill_dwell_sec,
        )
    }
}

fn load_folded(runtime: &AppRuntime) -> Vec<String> {
    runtime
        .ui_setting("panel-folded-channels")
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}
