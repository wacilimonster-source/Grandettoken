//! 更新提示与 AI 优惠浮层的共享状态与本地缓存（从 `app.rs` 拆出，保持单文件 ≤480 行）。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use tokenscope_runtime::promo::PromoItem;
use tokenscope_runtime::AppRuntime;

pub const PROMO_PAGE_SIZE: usize = 24;
pub const PROMO_STORAGE_KEY: &str = "promo-feed-v1";
pub const PROMO_REFRESH_SEC: i64 = 30 * 60;
pub const UPDATE_POLL_SEC: i64 = 10 * 60;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UpdatePhase {
    #[default]
    Idle,
    Ready,
    Downloading,
    Installing,
    Failed,
}

impl UpdatePhase {
    pub fn is_busy(self) -> bool {
        matches!(self, Self::Downloading | Self::Installing)
    }
}

/// 顶栏更新 chip 文案：4 态与原版 `app-update.js:105-119` 对齐。
pub fn update_chip_label(
    phase: UpdatePhase,
    has_available: bool,
    progress: Option<(u64, Option<u64>)>,
) -> Option<String> {
    match phase {
        UpdatePhase::Ready if has_available => Some("新版本".into()),
        UpdatePhase::Downloading => {
            let pct = progress
                .and_then(|(rec, tot)| {
                    tot.filter(|t| *t > 0)
                        .map(|t| ((rec as f64 * 100.0 / t as f64).round() as u64).min(100))
                })
                .unwrap_or(0);
            Some(format!("↓{pct}%"))
        }
        UpdatePhase::Installing => Some("安装中".into()),
        UpdatePhase::Failed => Some("重试".into()),
        _ => None,
    }
}

/// 更新下载进度文案：`42% · 12.3 MB / 29.1 MB` 或 `安装中…`。
pub fn update_progress_text(
    phase: UpdatePhase,
    progress: Option<(u64, Option<u64>)>,
) -> String {
    if phase == UpdatePhase::Installing {
        return "安装中…".into();
    }
    let Some((rec, total)) = progress else {
        return String::new();
    };
    let fmt_mb = |b: u64| format!("{:.1} MB", b as f64 / 1_048_576.0);
    match total.filter(|t| *t > 0) {
        Some(tot) => {
            let pct = ((rec as f64 * 100.0 / tot as f64).round() as u64).min(100);
            format!("{pct}% · {} / {}", fmt_mb(rec), fmt_mb(tot))
        }
        None => fmt_mb(rec),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct CachedPromoItem {
    #[serde(alias = "link")]
    url: String,
    title: String,
    #[serde(alias = "description")]
    summary: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct PromoCacheDoc {
    items: Vec<CachedPromoItem>,
    seen: Vec<String>,
    updated: i64,
}

pub struct LoadedPromo {
    pub items: Vec<PromoItem>,
    pub read: HashSet<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct PromoUiState {
    pub text: String,
    pub items: Vec<PromoItem>,
    /// 已读优惠条目（按 URL），用于底栏「N 条新」。
    pub read: HashSet<String>,
    pub refreshing: bool,
    pub failed: bool,
    pub query: String,
    pub shown: usize,
    pub expanded: HashSet<String>,
    pub updated_at: i64,
}

impl Default for PromoUiState {
    fn default() -> Self {
        Self {
            text: String::new(),
            items: Vec::new(),
            read: HashSet::new(),
            refreshing: false,
            failed: false,
            query: String::new(),
            shown: PROMO_PAGE_SIZE,
            expanded: HashSet::new(),
            updated_at: 0,
        }
    }
}

impl PromoUiState {
    pub fn load(runtime: &AppRuntime) -> Self {
        let cached = load_promo_cache(runtime);
        Self {
            items: cached.items,
            read: cached.read,
            updated_at: cached.updated_at,
            ..Default::default()
        }
    }

    pub fn unread_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| !self.read.contains(&item.url))
            .count()
    }
}

pub fn load_promo_cache(runtime: &AppRuntime) -> LoadedPromo {
    let mut read: HashSet<String> = runtime
        .ui_setting("promo_read_v1")
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default();
    let Some(raw) = runtime.ui_setting(PROMO_STORAGE_KEY) else {
        return LoadedPromo {
            items: Vec::new(),
            read,
            updated_at: 0,
        };
    };
    let Ok(doc) = serde_json::from_str::<PromoCacheDoc>(&raw) else {
        return LoadedPromo {
            items: Vec::new(),
            read,
            updated_at: 0,
        };
    };
    for s in doc.seen {
        read.insert(s);
    }
    let items = doc
        .items
        .into_iter()
        .filter(|i| !i.url.is_empty() && !i.title.is_empty())
        .map(|i| PromoItem {
            title: i.title,
            summary: i.summary,
            url: i.url,
        })
        .collect();
    // 兼容原版 JS 的毫秒时间戳与本机秒级时间戳。
    let updated_at = if doc.updated > 10_000_000_000 {
        doc.updated / 1000
    } else {
        doc.updated
    };
    LoadedPromo {
        items,
        read,
        updated_at,
    }
}

pub fn serialize_promo_cache(
    items: &[PromoItem],
    read: &HashSet<String>,
    updated_at: i64,
) -> Option<String> {
    let doc = PromoCacheDoc {
        items: items
            .iter()
            .map(|i| CachedPromoItem {
                url: i.url.clone(),
                title: i.title.clone(),
                summary: i.summary.clone(),
            })
            .collect(),
        seen: read.iter().cloned().collect(),
        updated: updated_at,
    };
    serde_json::to_string(&doc).ok()
}
