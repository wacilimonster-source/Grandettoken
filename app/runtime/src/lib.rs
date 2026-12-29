//! Grandettoken 无 UI 依赖的运行时服务层。
//!
//! 严格遵守全局锁序：**先 `store` 后 `config`**，禁止生产代码 `.lock().unwrap()`。

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use serde::Serialize;
use tokio::sync::{broadcast, watch, Mutex as AsyncMutex};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::{ChannelView, Fetcher};
use tokenscope_core::store::Store;
use tokenscope_core::view::HomeView;

pub mod checkin;
pub mod checkin_activity;
pub mod checkin_run;
pub mod codex_reset;
pub mod commander;
mod commander_policy;
pub mod config;
mod custom_update;
pub mod detail;
pub mod gateway_publish;
pub mod gateway_svc;
pub mod gateway_test;
pub mod diag;
mod maintenance;
pub mod models_svc;
pub mod notify;
pub mod poll;
pub mod promo;
mod promo_parse;
pub mod sync_flow;
pub mod sync_group;
pub mod sync_oauth;
pub mod sync_svc;
pub mod updater;
pub mod vault;
mod vault_sync;
pub mod web;

/// 锁中毒恢复：一次 panic 不得导致后续命令永久卡死。
pub fn lock_rw<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// 往启动期非致命错误串追加一条提示。
pub fn append_note(prev: Option<String>, msg: String) -> Option<String> {
    Some(match prev {
        Some(p) => format!("{p};另外 {msg}"),
        None => msg,
    })
}

/// 底栏与代理页共用的最小服务状态快照。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceRuntimeStatus {
    pub commander_phase: String,
    pub gateway_running: bool,
    pub gateway_port: u16,
    pub gateway_startup_error: Option<String>,
}

/// 推送给 UI 的只读聚合快照（经 `watch` 通道分发，天然合批防背压）。
#[derive(Debug, Clone, Default)]
pub struct UiSnapshot {
    pub channels: Arc<[ChannelView]>,
    pub home: Option<Arc<HomeView>>,
    pub services: ServiceRuntimeStatus,
}

/// 离散运行时事件（经 `broadcast` 通道推送给 UI / 托盘 / 通知层）。
#[derive(Debug, Clone)]
pub enum RuntimeEvent {
    SnapshotUpdated,
    ServiceStatusChanged,
    RemoteLinksUpdated,
    CheckinUpdated,
    CheckinClaimed {
        id: String,
        name: String,
        credits: Option<f64>,
    },
    CheckinAlert {
        id: String,
        name: String,
        message: String,
    },
    CheckinActivity {
        id: String,
        name: String,
        can_claim: bool,
        status: String,
    },
    CritAlert {
        id: String,
        name: String,
        body: String,
    },
    WebLoginFinished {
        provider: String,
        ok: bool,
        cancelled: bool,
        detail: Option<String>,
        reason: Option<String>,
    },
    GoogleCloudResult {
        ok: bool,
        interactive: bool,
        error: Option<String>,
    },
    UpdateProgress {
        received: u64,
        total: Option<u64>,
    },
    Toast {
        message: String,
        is_error: bool,
    },
}

/// 渠道签到在途互斥令牌，防止节拍器与手动点击并发重入。
pub struct CheckinBusy {
    id: String,
    pool: Arc<Mutex<Vec<String>>>,
}

impl CheckinBusy {
    pub fn acquire(pool: &Arc<Mutex<Vec<String>>>, id: &str) -> Result<Self, String> {
        let mut g = lock_rw(pool);
        if g.iter().any(|x| x == id) {
            return Err(id.to_string());
        }
        g.push(id.to_string());
        Ok(Self {
            id: id.to_string(),
            pool: pool.clone(),
        })
    }
}

impl Drop for CheckinBusy {
    fn drop(&mut self) {
        let mut g = lock_rw(&self.pool);
        g.retain(|x| x != &self.id);
    }
}

/// Grandettoken 无 UI 依赖的核心运行时容器。
pub struct AppRuntime {
    pub store: Arc<Mutex<Store>>,
    pub read_store: Arc<Mutex<Store>>,
    pub config: Mutex<Config>,
    pub fetcher: Arc<Fetcher>,
    pub startup_error: Mutex<Option<String>>,
    pub config_broken: AtomicBool,
    pub(crate) maintenance: Arc<maintenance::Gate>,
    pub last_refresh: AtomicI64,
    pub gateway_slot: OnceLock<Result<Arc<tokenscope_core::gateway::Gateway>, String>>,
    pub gateway_running: AtomicBool,
    pub sync_flow: sync_flow::SyncFlow,
    checkin_running: Arc<Mutex<Vec<String>>>,
    cfg_write: AsyncMutex<()>,
    snapshot_tx: watch::Sender<Arc<UiSnapshot>>,
    events_tx: broadcast::Sender<RuntimeEvent>,
}

impl AppRuntime {
    /// 从给定 SQLite 路径初始化运行时（与既有 `tokenscope.db` 100% 兼容）。
    pub fn open(db_path: &Path) -> Result<Arc<Self>, String> {
        #[cfg(test)]
        {
            static KEYRING: std::sync::Once = std::sync::Once::new();
            KEYRING.call_once(|| {
                keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
            });
        }
        let store = Store::open(db_path).map_err(|e| format!("打开数据文件失败: {e}"))?;
        let mut config_broken = false;
        let (mut config, mut startup_error) = match Config::try_load(&store) {
            Ok(c) => (c, None),
            Err(e) => {
                config_broken = true;
                let msg = format!(
                    "{e} —— 现已按默认设置运行:你之前隐藏的渠道恢复了取数。设置保存已暂停,以免覆盖还能修复的原始配置"
                );
                (Config::default(), Some(msg))
            }
        };

        // 同步组独立成条，避免普通设置的旧快照覆盖它；配置损坏时不迁移，保留原数据。
        if !config_broken {
            match tokenscope_core::sync::profile::migrate(&store, &config)
                .and_then(|()| tokenscope_core::sync::profile::load(&store))
            {
                Ok(profile) => profile.apply_to(&mut config),
                Err(e) => {
                    startup_error =
                        append_note(startup_error, format!("同步设置读取失败: {e}"));
                }
            }
        }

        let store = Arc::new(Mutex::new(store));
        let read_store = match Store::open_readonly(db_path) {
            Ok(reader) => Arc::new(Mutex::new(reader)),
            Err(e) => {
                startup_error = append_note(
                    startup_error,
                    format!("只读数据库连接不可用，查询将共用写连接：{e}"),
                );
                store.clone()
            }
        };

        let (snapshot_tx, _) = watch::channel(Arc::new(UiSnapshot::default()));
        let (events_tx, _) = broadcast::channel(128);

        let rt = Arc::new(Self {
            store,
            read_store,
            config: Mutex::new(config),
            fetcher: Arc::new(Fetcher::new()),
            startup_error: Mutex::new(startup_error),
            config_broken: AtomicBool::new(config_broken),
            maintenance: Default::default(),
            last_refresh: AtomicI64::new(0),
            gateway_slot: OnceLock::new(),
            gateway_running: AtomicBool::new(false),
            sync_flow: sync_flow::SyncFlow::default(),
            checkin_running: Arc::new(Mutex::new(Vec::new())),
            cfg_write: AsyncMutex::new(()),
            snapshot_tx,
            events_tx,
        });
        rt.install_web_credential_source();
        Ok(rt)
    }

    /// 安装网页会话来源：取数时从本机加密会话里现取，不再依赖常驻 WebView2。
    fn install_web_credential_source(self: &Arc<Self>) {
        let reader = Arc::clone(&self.read_store);
        self.fetcher.set_web_credential_source(Box::new(move |id| {
            let store = lock_rw(&reader);
            web::credential_source(&store, id)
        }));
    }

    pub fn subscribe_snapshot(&self) -> watch::Receiver<Arc<UiSnapshot>> {
        self.snapshot_tx.subscribe()
    }

    /// 取走启动期的非致命错误（只提示一次）。
    pub fn take_startup_error(&self) -> Option<String> {
        lock_rw(&self.startup_error).take()
    }

    /// 追加一条启动期提示（窗口唤回、网页会话等运行中发现的错误）。
    pub fn note_startup_error(&self, message: String) {
        let mut slot = lock_rw(&self.startup_error);
        *slot = append_note(slot.take(), message);
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<RuntimeEvent> {
        self.events_tx.subscribe()
    }

    pub fn publish_snapshot(&self, next: UiSnapshot) {
        let _ = self.snapshot_tx.send(Arc::new(next));
        let _ = self.events_tx.send(RuntimeEvent::SnapshotUpdated);
    }

    /// 原子更新 `UiSnapshot` 的局部字段，避免并发调用方（服务状态 vs 视图推送）互相覆盖。
    pub fn modify_snapshot(&self, mutate: impl FnOnce(&mut UiSnapshot)) {
        self.snapshot_tx.send_modify(|cur| {
            let mut next = (**cur).clone();
            mutate(&mut next);
            *cur = Arc::new(next);
        });
        let _ = self.events_tx.send(RuntimeEvent::SnapshotUpdated);
    }

    pub fn emit(&self, event: RuntimeEvent) {
        let _ = self.events_tx.send(event);
    }

    pub fn refuse_if_config_broken(&self) -> Result<(), String> {
        if self.config_broken.load(Ordering::Relaxed) {
            return Err(
                "配置读取失败,现在按默认设置运行。为保住库里还能修的那份,已暂停保存设置。"
                    .to_string(),
            );
        }
        Ok(())
    }

    pub fn refuse_while_updating(&self, what: &str) -> Result<(), String> {
        if self.maintenance.maintenance() {
            return Err(format!("挂件正在更新或退出，{what}已暂缓"));
        }
        Ok(())
    }

    pub fn acquire_checkin(&self, id: &str) -> Result<CheckinBusy, String> {
        CheckinBusy::acquire(&self.checkin_running, id)
    }

    /// 串行保存配置：先落库成功再更新内存，遵循 `cfg_write` 串行闸与 `config_broken` 守卫。
    pub async fn save_config_off_main(
        &self,
        mutate: impl FnOnce(&mut Config),
    ) -> Result<Config, String> {
        self.refuse_if_config_broken()?;
        let _ser = self.cfg_write.lock().await;
        let mut next = lock_rw(&self.config).clone();
        mutate(&mut next);
        self.write_config_locked(next).await
    }

    /// 在同一 `cfg_write` 临界区内原子写入主配置与独立同步档案，防止并发旧快照覆盖新同步组。
    pub(crate) async fn save_config_and_sync_profile(
        &self,
        mutate: impl FnOnce(&mut Config),
    ) -> Result<Config, String> {
        self.refuse_if_config_broken()?;
        let _ser = self.cfg_write.lock().await;
        let mut next = lock_rw(&self.config).clone();
        mutate(&mut next);
        let saved = self.write_config_locked(next).await?;
        self.write_sync_profile_locked(&saved).await?;
        Ok(saved)
    }

    pub(crate) async fn write_sync_profile_locked(&self, cfg: &Config) -> Result<(), String> {
        let store = self.store.clone();
        let profile = tokenscope_core::sync::profile::SyncProfile::from_config(cfg);
        tokio::task::spawn_blocking(move || {
            let s = lock_rw(&store);
            tokenscope_core::sync::profile::save(&s, &profile)
        })
        .await
        .map_err(|e| format!("保存同步档案任务失败: {e}"))?
    }

    /// 原样写入整份配置（UI 已在内存里做过乐观更新，失败时由调用方回滚）。
    pub async fn save_config_exact(&self, next: Config) -> Result<Config, String> {
        self.refuse_if_config_broken()?;
        let _ser = self.cfg_write.lock().await;
        self.write_config_locked(next).await
    }

    async fn write_config_locked(&self, next: Config) -> Result<Config, String> {
        let json = serde_json::to_string(&next).map_err(|e| format!("配置序列化失败: {e}"))?;
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || {
            let s = lock_rw(&store);
            s.set_setting("config", &json)
        })
        .await
        .map_err(|e| format!("保存设置失败: {e}"))??;
        *lock_rw(&self.config) = next.clone();
        tokenscope_core::minimax::set_writeback_enabled(next.minimax_writeback);
        Ok(next)
    }

    /// 读取 UI 杂项设置（折叠组、布局偏好等），不写进配置 JSON。
    pub fn ui_setting(&self, key: &str) -> Option<String> {
        lock_rw(&self.read_store).get_setting(key).ok().flatten()
    }

    /// 写入 UI 杂项设置；失败必须由调用方提示用户。
    pub async fn set_ui_setting(&self, key: String, value: String) -> Result<(), String> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || lock_rw(&store).set_setting(&key, &value))
            .await
            .map_err(|e| format!("保存界面设置失败: {e}"))?
    }

    /// 在阻塞线程池执行只读/写数据库操作，避免阻塞 tokio 工作线程。
    pub async fn with_store<T: Send + 'static>(
        store: Arc<Mutex<Store>>,
        operation: impl FnOnce(&Store) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        tokio::task::spawn_blocking(move || operation(&lock_rw(&store)))
            .await
            .map_err(|e| format!("数据库任务失败: {e}"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gt-runtime-test-{}-{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("tokenscope.db")
    }

    #[tokio::test]
    async fn save_config_serializes_and_persists() {
        let path = temp_db("cfg");
        let _ = std::fs::remove_file(&path);
        let rt = AppRuntime::open(&path).expect("open runtime");
        let updated = rt
            .save_config_off_main(|c| c.panel_layout = "double".into())
            .await
            .expect("save config");
        assert_eq!(updated.panel_layout, "double");
        let reopened = AppRuntime::open(&path).expect("reopen runtime");
        assert_eq!(lock_rw(&reopened.config).panel_layout, "double");
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn broken_config_refuses_writes() {
        let path = temp_db("broken");
        let _ = std::fs::remove_file(&path);
        let rt = AppRuntime::open(&path).expect("open runtime");
        rt.config_broken.store(true, Ordering::Relaxed);
        let err = rt.save_config_off_main(|c| c.theme = "light".into()).await;
        assert!(err.is_err());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn checkin_busy_prevents_reentry_and_releases_on_drop() {
        let path = temp_db("ck");
        let _ = std::fs::remove_file(&path);
        let rt = AppRuntime::open(&path).expect("open runtime");
        {
            let _guard = rt.acquire_checkin("qoder").expect("first acquire");
            assert!(rt.acquire_checkin("qoder").is_err());
            assert!(rt.acquire_checkin("trae").is_ok());
        }
        assert!(rt.acquire_checkin("qoder").is_ok());
        let _ = std::fs::remove_file(&path);
    }
}
