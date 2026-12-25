//! 跟随官方当前会话，持久保存每个账号的最后成功配额。
use crate::{
    antigravity::{self, CliAuthDiagnosis, ResolveError},
    antigravity_console::{CaptureFailure, CaptureFailureKind},
    config::Config,
    diaglog,
    errcodes,
    fetch::{self, ChannelView},
    providers::{self, FetchResult},
    store::Store,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, OnceLock};

const KEY: &str = "antigravity_accounts_v1";
pub const PREFIX: &str = "antigravity:";
pub const REMOTE_SYNC_LABEL: &str = "远程同步";
const REMOTE_FRESH_SECS: i64 = 3600;
static GATE: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
static CACHE: OnceLock<Mutex<Option<Attempt>>> = OnceLock::new();

pub fn is_channel(id: &str) -> bool {
    id == "antigravity" || account_id(id).is_some()
}

pub fn account_id(id: &str) -> Option<&str> {
    id.strip_prefix(PREFIX).filter(|s| {
        s.len() == 24
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ObserveErrKind {
    Auth,
    Timeout,
    Process,
    Parse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ObserveErr {
    kind: ObserveErrKind,
    message: String,
}

impl ObserveErr {
    fn new(kind: ObserveErrKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    fn code(&self) -> &'static str {
        match self.kind {
            ObserveErrKind::Auth => errcodes::CRED_EXPIRED,
            ObserveErrKind::Timeout => errcodes::TIMEOUT,
            ObserveErrKind::Process => errcodes::BIZ_FAIL,
            ObserveErrKind::Parse => errcodes::BODY_SHAPE,
        }
    }

    fn fail_kind(&self) -> &'static str {
        match self.kind {
            ObserveErrKind::Auth => "auth",
            ObserveErrKind::Timeout => "transport",
            ObserveErrKind::Process | ObserveErrKind::Parse => "business",
        }
    }

    fn reason_tag(&self) -> &'static str {
        match self.kind {
            ObserveErrKind::Auth => "auth",
            ObserveErrKind::Timeout => "timeout",
            ObserveErrKind::Process => "process",
            ObserveErrKind::Parse => "parse",
        }
    }
}

fn classify_capture_failure(err: CaptureFailure, auth: CliAuthDiagnosis) -> ObserveErr {
    match err.kind {
        CaptureFailureKind::Timeout => match auth {
            CliAuthDiagnosis::NotLoggedIn => {
                ObserveErr::new(ObserveErrKind::Auth, antigravity::AUTH_REQUIRED_MSG)
            }
            CliAuthDiagnosis::SignedIn => ObserveErr::new(
                ObserveErrKind::Timeout,
                "agy CLI 已登录，但状态栏回调超时，请检查网络或代理后重试",
            ),
            CliAuthDiagnosis::Unknown => ObserveErr::new(ObserveErrKind::Timeout, err.message),
        },
        CaptureFailureKind::ExitedEarly => match auth {
            CliAuthDiagnosis::NotLoggedIn => {
                ObserveErr::new(ObserveErrKind::Auth, antigravity::AUTH_REQUIRED_MSG)
            }
            CliAuthDiagnosis::SignedIn => ObserveErr::new(
                ObserveErrKind::Process,
                "agy CLI 已登录，但临时会话提前退出，请稍后重试",
            ),
            CliAuthDiagnosis::Unknown => ObserveErr::new(ObserveErrKind::Process, err.message),
        },
        CaptureFailureKind::Overflow | CaptureFailureKind::Spawn => {
            ObserveErr::new(ObserveErrKind::Process, err.message)
        }
    }
}

fn log_observe_outcome(result: &Result<Observation, ObserveErr>, cli_ver: &str, elapsed_ms: u64) {
    let ms = elapsed_ms.to_string();
    match result {
        Ok(obs) => {
            let fp8: String = obs.account.chars().take(8).collect();
            let count = obs.result.windows.len().to_string();
            diaglog::result(
                "fetch",
                Some("antigravity"),
                "capture",
                &[
                    ("ms", &ms),
                    ("count", &count),
                    ("key_fp", &fp8),
                    ("source", cli_ver),
                ],
            );
            diaglog::write_keyed(
                "antigravity",
                "channel",
                &format!("采集成功 · CLI {cli_ver} · 账号 fp={fp8} · 窗口 {count} 个"),
            );
        }
        Err(err) => {
            diaglog::wire(
                "fetch",
                Some("antigravity"),
                "capture",
                Some(err.code()),
                &[
                    ("ms", &ms),
                    ("err_kind", err.fail_kind()),
                    ("reason", err.reason_tag()),
                    ("source", cli_ver),
                ],
            );
            diaglog::write_keyed(
                "antigravity",
                "channel",
                &format!("采集失败 [{}] · CLI {cli_ver} · {}", err.code(), err.message),
            );
        }
    }
}

#[derive(Clone)]
struct Attempt {
    path: std::path::PathBuf,
    at: std::time::Instant,
    result: Result<Observation, ObserveErr>,
    failures: u32,
    cooldown: std::time::Duration,
}

impl Attempt {
    fn cached(
        &self,
        path: &std::path::Path,
        now: std::time::Instant,
    ) -> Option<Result<Observation, ObserveErr>> {
        if now.saturating_duration_since(self.at) >= self.cooldown {
            return None;
        }
        Some(if self.path == path {
            self.result.clone()
        } else {
            Err(ObserveErr::new(
                ObserveErrKind::Process,
                "CLI 路径已变更，将在采集冷却结束后生效",
            ))
        })
    }
}

#[derive(Debug, Clone)]
struct Observation {
    account: String,
    result: FetchResult,
    at: i64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Ledger {
    records: Vec<Record>,
    current: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Record {
    account: String,
    at: i64,
    result: FetchResult,
    #[serde(default)]
    synced_remote: bool,
}

impl Ledger {
    fn load(store: &Store) -> Result<Self, String> {
        match store.get_setting(KEY).map_err(|_| "账号记录读取失败")? {
            Some(raw) => {
                let ledger: Self =
                    serde_json::from_str(&raw).map_err(|_| "账号记录损坏，已保留原始数据")?;
                let unique: std::collections::HashSet<_> =
                    ledger.records.iter().map(|r| &r.account).collect();
                if unique.len() != ledger.records.len()
                    || ledger.records.iter().any(|r| {
                        account_id(&format!("{PREFIX}{}", r.account)).is_none()
                            || !r.result.valid
                            || r.at <= 0
                            || chrono::DateTime::from_timestamp(r.at, 0).is_none()
                    })
                {
                    return Err("账号记录格式异常，已保留原始数据".into());
                }
                Ok(ledger)
            }
            None => Ok(Self::default()),
        }
    }

    fn accept(&mut self, observation: &Observation) {
        if self
            .records
            .iter()
            .any(|r| !r.synced_remote && r.at > observation.at)
        {
            return;
        }
        if let Some(record) = self
            .records
            .iter_mut()
            .find(|r| r.account == observation.account)
        {
            if observation.at >= record.at {
                record.at = observation.at;
                record.result = observation.result.clone();
                record.synced_remote = false;
            }
        } else {
            self.records.push(Record {
                account: observation.account.clone(),
                at: observation.at,
                result: observation.result.clone(),
                synced_remote: false,
            });
        }
        self.current = Some(observation.account.clone());
    }
}

fn parse(body: &Value, at: i64) -> Result<Observation, String> {
    let account = body
        .get("account")
        .and_then(Value::as_str)
        .filter(|s| account_id(&format!("{PREFIX}{s}")).is_some())
        .ok_or("官方回调尚未提供可靠账号身份")?;
    let quota = body
        .get("quota")
        .and_then(Value::as_object)
        .ok_or("官方回调缺少额度")?;
    let mut groups = Vec::new();
    for (key, bucket) in quota {
        if key.len() > 80
            || !key
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
        {
            continue;
        }
        let Some(fraction) = bucket
            .get("remaining_fraction")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
        else {
            continue;
        };
        if bucket.get("disabled").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let group = if key == "gemini-weekly" || key == "gemini-5h" {
            "Gemini Models"
        } else if key.starts_with("3p-") {
            "Claude and GPT models"
        } else {
            key.as_str()
        };
        let reset = bucket
            .get("reset_time")
            .and_then(Value::as_str)
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.to_rfc3339())
            .or_else(|| {
                // 官方 statusLine 契约同时给 reset_in_seconds;reset_time 缺失或
                // 格式变化时用它按采集时刻换算,避免整张卡显示「到期未知」。
                bucket
                    .get("reset_in_seconds")
                    .and_then(Value::as_i64)
                    .filter(|seconds| (0..=31_536_000).contains(seconds))
                    .and_then(|seconds| at.checked_add(seconds))
                    .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
                    .map(|d| d.to_rfc3339())
            });
        groups.push(json!({"name": group, "buckets": [{"id": key, "name": key,
            "window": if key.ends_with("weekly") { "weekly" } else if key.ends_with("5h") { "5h" } else { "" },
            "remaining_fraction": fraction, "reset_time": reset}]}));
    }
    let result = antigravity::extract_antigravity(&json!({"groups": groups}));
    if !result.valid {
        return Err("官方回调尚未提供有效配额".into());
    }
    Ok(Observation {
        account: account.into(),
        result,
        at,
    })
}

async fn observe(path: std::path::PathBuf, backoff: u64) -> Result<Observation, ObserveErr> {
    tokio::task::spawn_blocking(move || {
        // 锁覆盖阻塞任务生命周期，调用方取消 await 后仍保证单飞和冷却记账。
        let mut cache = CACHE
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(result) = cache
            .as_ref()
            .and_then(|hit| hit.cached(&path, std::time::Instant::now()))
        {
            return result;
        }
        let started = std::time::Instant::now();
        let cli_ver = antigravity::probe_cli_version(&path).unwrap_or_else(|| "unknown".into());
        let result = match crate::antigravity_console::capture(&path) {
            Ok(body) => parse(&body, fetch::now_ts())
                .map_err(|msg| ObserveErr::new(ObserveErrKind::Parse, msg)),
            Err(cap_err) => {
                let auth = if matches!(
                    cap_err.kind,
                    CaptureFailureKind::Timeout | CaptureFailureKind::ExitedEarly
                ) {
                    antigravity::diagnose_cli_auth(&path)
                } else {
                    CliAuthDiagnosis::Unknown
                };
                Err(classify_capture_failure(cap_err, auth))
            }
        };
        let elapsed_ms = started.elapsed().as_millis() as u64;
        log_observe_outcome(&result, &cli_ver, elapsed_ms);
        let failures = if result.is_err() {
            cache
                .as_ref()
                .filter(|hit| hit.path == path)
                .map_or(1, |hit| hit.failures.saturating_add(1))
        } else {
            0
        };
        let minimum = antigravity::AUTO_COOLDOWN_SECS as u64;
        let cooldown = if failures >= 3 {
            backoff.max(minimum)
        } else {
            minimum
        };
        *cache = Some(Attempt {
            path,
            at: std::time::Instant::now(),
            result: result.clone(),
            failures,
            cooldown: std::time::Duration::from_secs(cooldown),
        });
        result
    })
    .await
    .map_err(|_| ObserveErr::new(ObserveErrKind::Process, "Antigravity 账号采集任务异常退出"))
    .and_then(|r| r)
}

pub(crate) async fn probe_usage(cli_path: &str) -> antigravity::AgyOutcome {
    let path = std::path::PathBuf::from(cli_path);
    let observed = {
        let _gate = GATE
            .get_or_init(|| tokio::sync::Mutex::new(()))
            .lock()
            .await;
        observe(path.clone(), Config::default().backoff_interval_sec).await
    };
    match observed {
        Ok(observation) => antigravity::AgyOutcome {
            result: observation.result,
            fail_kind: None,
            err_code: None,
            bytes: 0,
            shape: "account,quota".into(),
        },
        Err(error) => {
            if error.kind == ObserveErrKind::Auth {
                return antigravity::AgyOutcome {
                    result: FetchResult {
                        error: Some(error.message),
                        kind: providers::Kind::Percent,
                        unit: "%".into(),
                        ..Default::default()
                    },
                    fail_kind: Some("auth"),
                    err_code: Some(errcodes::CRED_EXPIRED),
                    bytes: 0,
                    shape: "auth".into(),
                };
            }
            // 只用于「测试连接」的诊断兜底:statusLine 失败时，官方 headless
            // `/usage` 仍能证明 CLI 是否登录。它没有账号邮箱，绝不能写进多账号账本。
            // 放到 blocking 线程池执行，避免阻塞 tokio worker 与全局 GATE（R2-P3-12）。
            let probe_path = path.clone();
            if let Ok(headless) =
                tokio::task::spawn_blocking(move || antigravity::probe_headless_usage(&probe_path))
                    .await
            {
                if headless.result.valid || headless.fail_kind == Some("auth") {
                    return headless;
                }
            }
            let fail_kind = error.fail_kind();
            let err_code = error.code();
            let shape = error.reason_tag().to_string();
            antigravity::AgyOutcome {
                result: FetchResult {
                    error: Some(error.message),
                    kind: providers::Kind::Percent,
                    unit: "%".into(),
                    ..Default::default()
                },
                fail_kind: Some(fail_kind),
                err_code: Some(err_code),
                bytes: 0,
                shape,
            }
        }
    }
}

/// 返回采集状态占位；最终列表在同一轮结束时展开为账号卡。
pub(crate) async fn collect(store: &Arc<Mutex<Store>>, cfg: &Config) -> ChannelView {
    let _gate = GATE
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let def = providers::find("antigravity").expect("built-in Antigravity");
    let mut base = fetch::placeholder(def);
    let path = antigravity::resolve_agy_path().map_err(|err| match err {
        ResolveError::CustomMissing(raw) => {
            format!("指定的 agy CLI 路径不存在: {raw} · 请检查路径或清空改用自动探测")
        }
        ResolveError::NotFound => "未检测到 agy CLI，请安装并在官方客户端完成登录".to_string(),
    });
    base.has_key = path.is_ok();
    let observed = match path {
        Ok(path) => observe(path, cfg.backoff_interval_sec)
            .await
            .map_err(|e| e.message),
        Err(error) => {
            diaglog::wire(
                "fetch",
                Some("antigravity"),
                "resolve",
                Some(errcodes::NO_CRED),
                &[("reason", "cli_missing")],
            );
            diaglog::write_keyed(
                "antigravity",
                "channel",
                &format!("采集失败 [{}] · {error}", errcodes::NO_CRED),
            );
            Err(error)
        }
    };
    let result = observed.and_then(|observation| {
        let store = store.lock().unwrap_or_else(|p| p.into_inner());
        persist(&store, cfg, &observation).map_err(|err| {
            diaglog::wire(
                "fetch",
                Some("antigravity"),
                "persist",
                Some(errcodes::DB),
                &[("reason", "db_write")],
            );
            diaglog::write_keyed(
                "antigravity",
                "channel",
                &format!("落盘失败 [{}] · {err}", errcodes::DB),
            );
            err
        })
    });
    base.valid = result.is_ok();
    base.error = result.err();
    base
}

fn persist(store: &Store, cfg: &Config, observation: &Observation) -> Result<(), String> {
    let mut ledger = Ledger::load(store)?;
    let id = format!("{PREFIX}{}", observation.account);
    if cfg.hidden_channels.contains(&id) {
        ledger.current = None;
    } else {
        ledger.accept(observation);
    }
    let raw = serde_json::to_string(&ledger).map_err(|_| "账号记录序列化失败")?;
    store
        .set_setting(KEY, &raw)
        .map_err(|_| "账号记录保存失败，本轮数据未持久化".into())
}

fn remote_window_reset(w: &crate::sync::model::WindowSnapshot) -> Option<String> {
    if let Some(ts) = w.reset_at {
        if let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) {
            return Some(dt.to_rfc3339());
        }
    }
    w.reset_text
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s.trim()).ok())
        .map(|dt| dt.to_rfc3339())
}

fn remote_channel_to_result(ch: &crate::sync::model::ChannelSnapshot) -> Option<FetchResult> {
    if ch.kind != crate::sync::model::ChannelKind::Quota || ch.windows.is_empty() {
        return None;
    }
    let mut windows = Vec::with_capacity(ch.windows.len());
    for w in &ch.windows {
        let Some(raw) = w.remain_percent.as_deref() else {
            continue;
        };
        let Ok(parsed) = raw.trim().parse::<f64>() else {
            continue;
        };
        if !parsed.is_finite() {
            continue;
        }
        let remain_pct = providers::round1(parsed.clamp(0.0, 100.0));
        let used_pct = providers::round1(100.0 - remain_pct);
        let status = if remain_pct <= 0.0 {
            "rate-limited".to_string()
        } else {
            "ok".to_string()
        };
        windows.push(providers::Window {
            key: w.key.clone(),
            label: w.label.clone(),
            percent: used_pct,
            remain_percent: remain_pct,
            status,
            resets_at: remote_window_reset(w),
            main: w.main,
        });
    }
    if windows.is_empty() {
        return None;
    }
    if !windows.iter().any(|w| w.main) {
        let main_idx = windows
            .iter()
            .position(|w| w.key == "gemini-weekly")
            .or_else(|| windows.iter().position(|w| w.key == "gemini-5h"))
            .unwrap_or(0);
        windows[main_idx].main = true;
    }
    let main_win = windows
        .iter()
        .find(|w| w.main)
        .unwrap_or(&windows[0])
        .clone();
    // AGENTS.md §8.5: 限流状态只看 Gemini 池，不混入 Claude/GPT。
    let limited = windows
        .iter()
        .filter(|w| matches!(w.key.as_str(), "gemini-weekly" | "gemini-5h"))
        .any(|w| w.status == "rate-limited");
    Some(FetchResult {
        valid: true,
        kind: providers::Kind::Percent,
        remaining: Some(main_win.remain_percent),
        used: Some(main_win.percent),
        total: Some(100.0),
        unit: "%".into(),
        windows,
        limited,
        ..Default::default()
    })
}

fn main_reset_passed(result: &FetchResult, now: i64) -> bool {
    let win = result
        .windows
        .iter()
        .find(|w| w.key == "gemini-weekly")
        .or_else(|| result.windows.iter().find(|w| w.main))
        .or_else(|| result.windows.first());
    win.and_then(|w| w.resets_at.as_deref())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s.trim()).ok())
        .is_some_and(|dt| dt.timestamp() <= now)
}

/// 用同同步组其它电脑的新鲜快照更新本机账本中**已有**的同指纹 Antigravity 账号。
/// 严格按 24 位账号指纹匹配（禁止按备注/名称猜账号），不新增本机从未登录过的账号，
/// 不修改 `ledger.current`，也不接收其它电脑的陈旧/报错记录。
pub fn merge_remote_snapshots(
    store: &Store,
    cfg: &Config,
    local_source: Option<&str>,
    snapshots: &[crate::sync::model::SyncSnapshot],
) -> Result<bool, String> {
    let mut ledger = Ledger::load(store)?;
    if ledger.records.is_empty() {
        return Ok(false);
    }
    let mut best: std::collections::BTreeMap<String, (&str, i64, FetchResult)> =
        std::collections::BTreeMap::new();
    for snap in snapshots {
        if local_source.is_some_and(|s| s == snap.source) {
            continue;
        }
        for ch in &snap.channels {
            let Some(account) = account_id(&ch.platform_id) else {
                continue;
            };
            if ch.stale
                || ch.error_code.is_some()
                || ch.updated_at <= 0
                || chrono::DateTime::from_timestamp(ch.updated_at, 0).is_none()
            {
                continue;
            }
            if cfg.hidden_channels.contains(&ch.platform_id) {
                continue;
            }
            if !ledger.records.iter().any(|r| r.account == account) {
                continue;
            }
            let Some(result) = remote_channel_to_result(ch) else {
                continue;
            };
            match best.get(account) {
                Some((cur_src, cur_at, _))
                    if ch.updated_at < *cur_at
                        || (ch.updated_at == *cur_at && snap.source.as_str() >= *cur_src) => {}
                _ => {
                    best.insert(
                        account.to_string(),
                        (snap.source.as_str(), ch.updated_at, result),
                    );
                }
            }
        }
    }
    let mut updated_fps = Vec::new();
    for record in &mut ledger.records {
        if let Some((_, at, result)) = best.remove(&record.account) {
            if at > record.at {
                record.at = at;
                record.result = result;
                record.synced_remote = true;
                updated_fps.push(record.account.chars().take(8).collect::<String>());
            }
        }
    }
    if updated_fps.is_empty() {
        return Ok(false);
    }
    let raw = serde_json::to_string(&ledger).map_err(|_| "账号记录序列化失败")?;
    store
        .set_setting(KEY, &raw)
        .map_err(|_| "账号记录保存失败，本轮远程同步未持久化")?;
    diaglog::write_keyed(
        "antigravity",
        "sync",
        &format!(
            "远程同步更新 {} 个账号 · fp={}",
            updated_fps.len(),
            updated_fps.join(",")
        ),
    );
    Ok(true)
}

pub(crate) fn expand(base: &ChannelView, store: &Store, cfg: &Config) -> Vec<ChannelView> {
    expand_at(base, store, cfg, fetch::now_ts())
}

pub(crate) fn expand_at(
    base: &ChannelView,
    store: &Store,
    cfg: &Config,
    now: i64,
) -> Vec<ChannelView> {
    let ledger = match Ledger::load(store) {
        Ok(ledger) => ledger,
        Err(error) => {
            let mut view = base.clone();
            view.valid = false;
            view.error = Some(error);
            return vec![view];
        }
    };
    if ledger.records.is_empty() {
        if let Some(scope) = crate::recovery::Snapshot::stored_scope(store, "antigravity") {
            if let Some(snapshot) = crate::recovery::Snapshot::load(store, "antigravity", &scope) {
                let mut view = fetch::build_view(
                    providers::find("antigravity").unwrap(),
                    snapshot.result,
                    true,
                    snapshot.ts,
                    store,
                    cfg,
                    None,
                    "",
                    1,
                );
                view.name = "Antigravity · 账号待确认".into();
                view.auth_label = "旧版快照 · 账号待确认".into();
                view.error = base.error.clone();
                view.hidden = base.hidden;
                return vec![view];
            }
        }
        return vec![base.clone()];
    }
    ledger
        .records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let id = format!("{PREFIX}{}", record.account);
            let current = base.valid
                && !base.hidden
                && !record.synced_remote
                && ledger.current.as_deref() == Some(&record.account);
            let remote_fresh = record.synced_remote
                && !base.hidden
                && now.saturating_sub(record.at) <= REMOTE_FRESH_SECS
                && !main_reset_passed(&record.result, now);
            let stale = !current && !remote_fresh;
            let mut view = fetch::build_view(
                providers::find("antigravity").unwrap(),
                record.result.clone(),
                stale,
                record.at,
                store,
                cfg,
                None,
                "",
                1,
            );
            view.id = id.clone();
            let alias = cfg
                .antigravity_account_names
                .get(&id)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            view.name = format!(
                "Antigravity · {}",
                alias
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("账号 {}", index + 1))
            );
            view.auth_label = if current {
                "当前账号"
            } else if record.synced_remote {
                REMOTE_SYNC_LABEL
            } else {
                "上次记录"
            }
            .into();
            view.error = if remote_fresh {
                None
            } else {
                base.error.clone()
            };
            view.hidden = base.hidden || cfg.hidden_channels.contains(&id);
            view.extra
                .push(("账号状态".into(), view.auth_label.clone()));
            view.extra.push((
                "采集时间".into(),
                chrono::DateTime::from_timestamp(record.at, 0)
                    .map(|dt| dt.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
                    .unwrap_or_else(|| "-".into()),
            ));
            view
        })
        .collect()
}

pub(crate) fn expand_all(rows: Vec<ChannelView>, store: &Store, cfg: &Config) -> Vec<ChannelView> {
    rows.into_iter()
        .flat_map(|view| {
            if view.id == "antigravity" {
                expand(&view, store, cfg)
            } else {
                vec![view]
            }
        })
        .collect()
}

pub(crate) fn previous_view(rows: &[ChannelView], id: &str) -> Option<ChannelView> {
    if let Some(view) = rows.iter().find(|view| view.id == id) {
        return Some(view.clone());
    }
    if id != "antigravity" {
        return None;
    }
    let first = rows.iter().find(|view| account_id(&view.id).is_some())?;
    let mut base = fetch::placeholder(providers::find("antigravity").unwrap());
    base.has_key = true;
    base.valid = rows.iter().any(|view| {
        account_id(&view.id).is_some()
            && view.valid
            && !view.stale
            && view.auth_label != REMOTE_SYNC_LABEL
    });
    base.error = first.error.clone();
    Some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "需要本机官方 agy 登录，验证真实采集与账本展开"]
    fn live_current_account_roundtrip() {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(async {
                let store = Arc::new(Mutex::new(Store::open_memory().unwrap()));
                let cfg = Config::default();
                let base = collect(&store, &cfg).await;
                assert!(base.valid, "{}", base.error.as_deref().unwrap_or_default());
                let rows = expand(&base, &store.lock().unwrap(), &cfg);
                assert_eq!(rows.len(), 1);
                assert!(account_id(&rows[0].id).is_some());
                assert!(!rows[0].stale);
                assert_eq!(rows[0].auth_label, "当前账号");
                assert!(rows[0].windows.iter().any(|w| w.main));
                let cli = antigravity::resolve_agy_path().unwrap();
                let probe = probe_usage(&cli.to_string_lossy()).await;
                assert!(probe.result.valid);
                assert_eq!(probe.result.remaining, rows[0].remaining);
            });
    }

    fn observed(account: &str, percent: f64, at: i64) -> Observation {
        parse(&json!({"account": account, "quota": {"gemini-weekly": {"remaining_fraction": percent / 100.0}}}), at).unwrap()
    }

    #[test]
    fn switching_keeps_two_ledgers_and_returning_updates_original() {
        let a = "aaaaaaaaaaaaaaaaaaaaaaaa";
        let b = "bbbbbbbbbbbbbbbbbbbbbbbb";
        let mut ledger = Ledger::default();
        ledger.accept(&observed(a, 80.0, 100));
        ledger.accept(&observed(b, 30.0, 200));
        assert_eq!(ledger.records.len(), 2);
        assert_eq!(ledger.records[0].at, 100);
        assert_eq!(ledger.records[0].result.remaining, Some(80.0));
        ledger.accept(&observed(a, 70.0, 300));
        assert_eq!(ledger.records.len(), 2);
        assert_eq!(ledger.current.as_deref(), Some(a));
        assert_eq!(ledger.records[1].result.remaining, Some(30.0));
        ledger.accept(&observed(a, 90.0, 50));
        assert_eq!(ledger.records[0].result.remaining, Some(70.0));
        ledger.accept(&observed(b, 99.0, 200));
        assert_eq!(ledger.current.as_deref(), Some(a));
    }

    #[test]
    fn reset_in_seconds_is_used_when_reset_time_is_absent() {
        let at = 1_700_000_000i64;
        let o = parse(
            &json!({
                "account": "aaaaaaaaaaaaaaaaaaaaaaaa",
                "quota": {
                    "gemini-weekly": {
                        "remaining_fraction": 0.8,
                        "reset_in_seconds": 3600
                    }
                }
            }),
            at,
        )
        .unwrap();
        assert_eq!(
            o.result.windows[0].resets_at.as_deref(),
            chrono::DateTime::from_timestamp(at + 3600, 0)
                .map(|d| d.to_rfc3339())
                .as_deref()
        );
    }

    #[test]
    fn missing_identity_or_quota_is_rejected() {
        assert!(parse(&json!({"quota":{}}), 100).is_err());
        assert!(parse(
            &json!({"account":"aaaaaaaaaaaaaaaaaaaaaaaa", "quota":{}}),
            100
        )
        .is_err());
        assert!(!is_channel("antigravity:token"));
        assert!(is_channel("antigravity:aaaaaaaaaaaaaaaaaaaaaaaa"));
    }

    #[test]
    fn cooldown_covers_success_failure_and_path_changes_with_injected_clock() {
        let at = std::time::Instant::now();
        let path = std::path::PathBuf::from("fixture-agy");
        let interval = std::time::Duration::from_secs(antigravity::AUTO_COOLDOWN_SECS as u64);
        let mut attempt = Attempt {
            path: path.clone(),
            at,
            result: Ok(observed("aaaaaaaaaaaaaaaaaaaaaaaa", 80.0, 100)),
            failures: 0,
            cooldown: interval,
        };
        assert!(attempt.cached(&path, at + interval / 2).unwrap().is_ok());
        assert!(attempt
            .cached(std::path::Path::new("another-agy"), at + interval / 2)
            .unwrap()
            .is_err());
        assert!(attempt.cached(&path, at + interval).is_none());
        attempt.result = Err(ObserveErr::new(ObserveErrKind::Process, "读取失败"));
        assert!(attempt.cached(&path, at + interval / 2).unwrap().is_err());
        assert!(attempt.cached(&path, at + interval).is_none());
        attempt.failures = 3;
        attempt.cooldown = std::time::Duration::from_secs(Config::default().backoff_interval_sec);
        assert!(attempt.cached(&path, at + interval).unwrap().is_err());
        assert!(attempt.cached(&path, at + attempt.cooldown).is_none());
    }

    #[test]
    fn hidden_account_keeps_snapshot_and_ledger_survives_restart() {
        let store = Store::open_memory().unwrap();
        let a = observed("aaaaaaaaaaaaaaaaaaaaaaaa", 80.0, 100);
        let mut cfg = Config::default();
        persist(&store, &cfg, &a).unwrap();
        let id = format!("{PREFIX}{}", a.account);
        cfg.hidden_channels.push(id);
        persist(&store, &cfg, &observed(&a.account, 20.0, 200)).unwrap();
        let reloaded = Ledger::load(&store).unwrap();
        assert_eq!(reloaded.records[0].at, 100);
        assert_eq!(reloaded.records[0].result.remaining, Some(80.0));
        assert!(reloaded.current.is_none());
        let b = observed("bbbbbbbbbbbbbbbbbbbbbbbb", 30.0, 300);
        persist(&store, &cfg, &b).unwrap();
        let switched = Ledger::load(&store).unwrap();
        assert_eq!(switched.records[0].at, 100);
        assert_eq!(switched.records[0].result.remaining, Some(80.0));
        assert_eq!(switched.records[1].result.remaining, Some(30.0));
        assert_eq!(switched.current.as_deref(), Some(b.account.as_str()));
    }

    #[test]
    fn legacy_unassigned_snapshot_survives_failure_and_new_identity_starts_own_record() {
        let store = Store::open_memory().unwrap();
        let old = observed("aaaaaaaaaaaaaaaaaaaaaaaa", 80.0, 100);
        crate::recovery::Snapshot::new("legacy-path-scope".into(), old.at, old.result)
            .save(&store, "antigravity")
            .unwrap();
        let cfg = Config::default();
        let base = fetch::placeholder(providers::find("antigravity").unwrap());
        let previous = expand(&base, &store, &cfg);
        assert_eq!(previous[0].id, "antigravity");
        assert!(previous[0].stale);
        assert!(previous[0].name.contains("账号待确认"));
        assert_eq!(previous[0].remaining, Some(80.0));
        persist(
            &store,
            &cfg,
            &observed("bbbbbbbbbbbbbbbbbbbbbbbb", 30.0, 200),
        )
        .unwrap();
        let identified = expand(&base, &store, &cfg);
        assert_eq!(identified.len(), 1);
        assert_eq!(identified[0].id, "antigravity:bbbbbbbbbbbbbbbbbbbbbbbb");
        assert_eq!(identified[0].remaining, Some(30.0));
    }

    #[test]
    fn unrelated_retry_reuses_account_rows_as_provider_status() {
        let rows = vec![ChannelView {
            id: "antigravity:aaaaaaaaaaaaaaaaaaaaaaaa".into(),
            valid: true,
            stale: false,
            ..Default::default()
        }];
        assert!(previous_view(&rows, "antigravity").unwrap().valid);
        assert!(previous_view(&rows, "codex").is_none());
        let old = vec![ChannelView {
            stale: true,
            ..rows[0].clone()
        }];
        assert!(!previous_view(&old, "antigravity").unwrap().valid);
    }

    #[test]
    fn database_write_failure_preserves_original_ledger() {
        let mut random = [0u8; 8];
        getrandom::getrandom(&mut random).unwrap();
        let suffix: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let file = std::env::temp_dir().join(format!("grandettoken-ag-accounts-{suffix}.db"));
        {
            let store = Store::open(&file).unwrap();
            let cfg = Config::default();
            persist(
                &store,
                &cfg,
                &observed("aaaaaaaaaaaaaaaaaaaaaaaa", 80.0, 100),
            )
            .unwrap();
            let original = store.get_setting(KEY).unwrap();
            let connection = rusqlite::Connection::open(&file).unwrap();
            connection.execute_batch("CREATE TRIGGER fail_account_write BEFORE INSERT ON settings BEGIN SELECT RAISE(ABORT, 'fixture write failure'); END;").unwrap();
            let failure = persist(
                &store,
                &cfg,
                &observed("bbbbbbbbbbbbbbbbbbbbbbbb", 20.0, 200),
            );
            assert!(failure.unwrap_err().contains("保存失败"));
            assert_eq!(store.get_setting(KEY).unwrap(), original);
        }
        for suffix in ["", "-wal", "-shm"] {
            let path = std::path::PathBuf::from(format!("{}{suffix}", file.display()));
            if path.exists() {
                std::fs::remove_file(path).unwrap();
            }
        }
    }

    #[test]
    fn persisted_accounts_expand_independently_and_failures_preserve_records() {
        let store = Store::open_memory().unwrap();
        let mut ledger = Ledger::default();
        ledger.accept(&observed("aaaaaaaaaaaaaaaaaaaaaaaa", 80.0, 100));
        ledger.accept(&observed("bbbbbbbbbbbbbbbbbbbbbbbb", 30.0, 200));
        store
            .set_setting(KEY, &serde_json::to_string(&ledger).unwrap())
            .unwrap();
        let mut cfg = Config::default();
        cfg.hidden_channels
            .push("antigravity:aaaaaaaaaaaaaaaaaaaaaaaa".into());
        let mut base = fetch::placeholder(providers::find("antigravity").unwrap());
        base.valid = true;
        let rows = expand(&base, &store, &cfg);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].stale && rows[0].hidden);
        assert!(!rows[1].stale);
        assert_eq!(rows[0].remaining, Some(80.0));
        assert_eq!(rows[1].remaining, Some(30.0));
        base.valid = false;
        base.error = Some("读取失败".into());
        let old = expand(&base, &store, &cfg);
        assert!(old.iter().all(|r| r.stale && r.error.is_some()));
        assert_eq!(Ledger::load(&store).unwrap().records.len(), 2);
        base.hidden = true;
        assert!(expand(&base, &store, &cfg)
            .iter()
            .all(|r| r.hidden && r.stale));
    }

    #[test]
    fn capture_failure_diagnosis_distinguishes_auth_vs_signed_in_timeout_vs_unknown() {
        let timeout_auth = classify_capture_failure(
            CaptureFailure::new(CaptureFailureKind::Timeout, "原始超时"),
            CliAuthDiagnosis::NotLoggedIn,
        );
        assert_eq!(timeout_auth.kind, ObserveErrKind::Auth);
        assert_eq!(timeout_auth.code(), errcodes::CRED_EXPIRED);
        assert_eq!(timeout_auth.fail_kind(), "auth");
        assert!(timeout_auth.message.contains("agy login"));
        assert!(timeout_auth.message.contains("agy update"));

        let exited_auth = classify_capture_failure(
            CaptureFailure::new(CaptureFailureKind::ExitedEarly, "提前退出"),
            CliAuthDiagnosis::NotLoggedIn,
        );
        assert_eq!(exited_auth.kind, ObserveErrKind::Auth);
        assert_eq!(exited_auth.code(), errcodes::CRED_EXPIRED);

        let signed_in_timeout = classify_capture_failure(
            CaptureFailure::new(CaptureFailureKind::Timeout, "原始超时"),
            CliAuthDiagnosis::SignedIn,
        );
        assert_eq!(signed_in_timeout.kind, ObserveErrKind::Timeout);
        assert_eq!(signed_in_timeout.code(), errcodes::TIMEOUT);
        assert!(signed_in_timeout.message.contains("已登录"));
        assert!(signed_in_timeout.message.contains("超时"));

        let signed_in_exit = classify_capture_failure(
            CaptureFailure::new(CaptureFailureKind::ExitedEarly, "提前退出"),
            CliAuthDiagnosis::SignedIn,
        );
        assert_eq!(signed_in_exit.kind, ObserveErrKind::Process);
        assert_eq!(signed_in_exit.code(), errcodes::BIZ_FAIL);
        assert!(signed_in_exit.message.contains("已登录"));

        let unknown_timeout = classify_capture_failure(
            CaptureFailure::new(CaptureFailureKind::Timeout, "原始超时"),
            CliAuthDiagnosis::Unknown,
        );
        assert_eq!(unknown_timeout.kind, ObserveErrKind::Timeout);
        assert_eq!(unknown_timeout.message, "原始超时");

        let overflow = classify_capture_failure(
            CaptureFailure::new(CaptureFailureKind::Overflow, "超限"),
            CliAuthDiagnosis::NotLoggedIn,
        );
        assert_eq!(overflow.kind, ObserveErrKind::Process);
        assert_eq!(overflow.message, "超限");
    }

    #[test]
    fn diaglog_records_sanitized_antigravity_failure_and_success_without_leaking_secrets() {
        let _lock = diaglog::test_lock();
        let mut random = [0u8; 8];
        getrandom::getrandom(&mut random).unwrap();
        let suffix: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("grandettoken-ag-diag-{suffix}"));
        std::fs::create_dir_all(&dir).unwrap();
        {
            let _arm = diaglog::arm_test_dir(dir.clone());
            log_observe_outcome(
                &Err(ObserveErr::new(
                    ObserveErrKind::Auth,
                    antigravity::AUTH_REQUIRED_MSG,
                )),
                "1.5.9",
                35_120,
            );
            log_observe_outcome(
                &Ok(observed("aaaaaaaaaaaaaaaaaaaaaaaa", 58.7, 100)),
                "1.5.31",
                6_200,
            );
            let log = diaglog::read_log();
            assert!(log.contains("E_CRED_EXPIRED"), "缺少未登录错误码: {log}");
            assert!(log.contains("antigravity"), "缺少渠道标识: {log}");
            assert!(log.contains("CLI 1.5.9"), "缺少失败时的 CLI 版本: {log}");
            assert!(log.contains("err_kind=auth"), "缺少结构化失败分类: {log}");
            assert!(log.contains("采集成功"), "缺少恢复后的成功日志: {log}");
            assert!(log.contains("CLI 1.5.31"), "缺少恢复时的 CLI 版本: {log}");
            assert!(log.contains("fp=aaaaaaaa"), "缺少截断账号指纹: {log}");
            assert!(!log.contains('@'), "日志绝不能包含邮箱: {log}");
            assert!(
                !log.contains("aaaaaaaaaaaaaaaaaaaaaaaa"),
                "日志只应记录前 8 位指纹，不写完整 24 位账号 ID: {log}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn remote_snap(
        source: &str,
        account: &str,
        percent: &str,
        at: i64,
        stale: bool,
        reset_text: Option<&str>,
    ) -> crate::sync::model::SyncSnapshot {
        use crate::sync::model::{ChannelKind, ChannelSnapshot, SyncSnapshot, WindowSnapshot};
        let pid = format!("{PREFIX}{account}");
        SyncSnapshot {
            v: 1,
            source: source.into(),
            seq: 1,
            at,
            app: "test".into(),
            channels: vec![ChannelSnapshot {
                platform_id: pid.clone(),
                id: pid,
                name: "Antigravity · m1".into(),
                kind: ChannelKind::Quota,
                unit: "%".into(),
                remaining: None,
                total: None,
                percent: Some(percent.into()),
                windows: vec![
                    WindowSnapshot {
                        key: "gemini-weekly".into(),
                        label: "Gemini 周".into(),
                        remain_percent: Some(percent.into()),
                        reset_at: None,
                        reset_text: reset_text.map(str::to_string),
                        main: true,
                    },
                    WindowSnapshot {
                        key: "gemini-5h".into(),
                        label: "Gemini 5h".into(),
                        remain_percent: Some("74.0".into()),
                        reset_at: None,
                        reset_text: None,
                        main: false,
                    },
                ],
                expiring: vec![],
                day: None,
                week: None,
                month: None,
                estimated: false,
                stale,
                error_code: None,
                updated_at: at,
                history: vec![],
            }],
            checkin: None,
            totals: Default::default(),
            remote_links: vec![],
        }
    }

    #[test]
    fn remote_sync_updates_matching_logged_out_account_without_hijacking_current_or_echoing() {
        let store = Store::open_memory().unwrap();
        let cfg = Config::default();
        let a = "aaaaaaaaaaaaaaaaaaaaaaaa";
        let b = "bbbbbbbbbbbbbbbbbbbbbbbb";
        let c = "cccccccccccccccccccccccc";
        // 本机曾登录 A（后切到 B，A 变成上次记录）
        persist(&store, &cfg, &observed(a, 14.2, 1000)).unwrap();
        persist(&store, &cfg, &observed(b, 74.2, 2000)).unwrap();

        let local_src = "s_00000000000000000000000000000001";
        let peer_src = "s_00000000000000000000000000000002";
        let snaps = vec![
            // 本机自身快照应被忽略
            remote_snap(local_src, a, "99.0", 9000, false, None),
            // 远端陈旧记录应被忽略
            remote_snap(peer_src, b, "10.0", 3000, true, None),
            // 本机从未登录过的账号 C 不应被新增进来
            remote_snap(peer_src, c, "88.0", 2500, false, None),
            // 远端新鲜记录更新本机已退出的账号 A
            remote_snap(
                peer_src,
                a,
                "78.3",
                2500,
                false,
                Some("2026-12-29T10:00:00+00:00"),
            ),
        ];
        assert!(merge_remote_snapshots(&store, &cfg, Some(local_src), &snaps).unwrap());
        // 重复拉取同一快照不应再次落盘
        assert!(!merge_remote_snapshots(&store, &cfg, Some(local_src), &snaps).unwrap());

        let ledger = Ledger::load(&store).unwrap();
        assert_eq!(ledger.records.len(), 2, "不应引入未登录过的账号 C");
        assert_eq!(ledger.current.as_deref(), Some(b), "不应改写本机当前账号 B");
        assert!(ledger.records[0].synced_remote);
        assert_eq!(ledger.records[0].at, 2500);
        assert_eq!(ledger.records[0].result.remaining, Some(78.3));
        assert_eq!(ledger.records[1].result.remaining, Some(74.2));

        let mut base = fetch::placeholder(providers::find("antigravity").unwrap());
        base.valid = true;
        // 远端更新在新鲜窗内：显示「远程同步」且不标陈旧
        let rows = expand_at(&base, &store, &cfg, 2600);
        assert_eq!(rows[0].auth_label, REMOTE_SYNC_LABEL);
        assert!(!rows[0].stale);
        assert_eq!(rows[0].remaining, Some(78.3));
        assert_eq!(rows[1].auth_label, "当前账号");
        assert!(!rows[1].stale);

        // 超过新鲜窗后标陈旧，仍保留「远程同步」来源标记
        let aged = expand_at(&base, &store, &cfg, 2500 + REMOTE_FRESH_SECS + 1);
        assert_eq!(aged[0].auth_label, REMOTE_SYNC_LABEL);
        assert!(aged[0].stale);

        // 远端时钟略快于本机时，本机继续采集当前账号 B 不应被远端记录阻塞
        persist(&store, &cfg, &observed(b, 70.0, 2400)).unwrap();
        let after_local = Ledger::load(&store).unwrap();
        assert_eq!(after_local.records[1].result.remaining, Some(70.0));
        assert!(!after_local.records[1].synced_remote);

        // 同步发布时不应回传「远程同步」的账号 A，只发布本机当前账号 B
        let built = crate::sync::builder::build_preview(
            &cfg,
            &rows,
            &store,
            local_src,
            2600,
            "test",
        )
        .unwrap();
        assert_eq!(built.channels.len(), 1);
        assert_eq!(built.channels[0].platform_id, format!("{PREFIX}{b}"));
    }
}
