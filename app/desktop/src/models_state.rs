//! 模型目录页状态：来源缓存、搜索、价格/可用排序、模型/客户端详情面板与单客户端注入预览。

use std::collections::{HashMap, HashSet};
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct ModelsState {
    pub source: String,
    pub search: String,
    pub catalog: Option<serde_json::Value>,
    pub catalogs: HashMap<String, serde_json::Value>,
    /// 已确认可用数（仅 `usableAt > 0` 时写入；若在 `catalogs` 中但不在本表，说明可用数未知）。
    pub source_counts: HashMap<String, usize>,
    pub clients_error: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub busy: String,
    pub note: String,
    pub selected: String,
    pub detail_id: Option<String>,
    pub client_detail: Option<String>,
    pub target_client: Option<String>,
    pub vault_id: String,
    pub source_key_hint: HashMap<String, String>,
    pub source_key_revealed: Option<String>,
    pub source_key_reveal_until: Option<Instant>,
    pub source_key_reveal_gen: u64,
    pub preview_gen: u64,
    pub preview_loading: bool,
    pub previews: Vec<tokenscope_core::inject::Preview>,
    pub reports: Vec<String>,
}

impl Default for ModelsState {
    fn default() -> Self {
        Self {
            source: "4sapi".into(),
            search: String::new(),
            catalog: None,
            catalogs: HashMap::new(),
            source_counts: HashMap::new(),
            clients_error: None,
            loading: false,
            error: None,
            busy: String::new(),
            note: String::new(),
            selected: String::new(),
            detail_id: None,
            client_detail: None,
            target_client: None,
            vault_id: String::new(),
            source_key_hint: HashMap::new(),
            source_key_revealed: None,
            source_key_reveal_until: None,
            source_key_reveal_gen: 0,
            preview_gen: 0,
            preview_loading: false,
            previews: Vec::new(),
            reports: Vec::new(),
        }
    }
}

impl ModelsState {
    pub fn conceal_source_key(&mut self) {
        self.source_key_revealed = None;
        self.source_key_reveal_until = None;
        self.source_key_reveal_gen += 1;
    }

    pub fn clear_preview(&mut self) {
        self.preview_gen += 1;
        self.preview_loading = false;
        self.previews.clear();
    }

    pub fn can_confirm_preview(&self, removing: bool) -> bool {
        !self.preview_loading
            && self.busy.is_empty()
            && self.previews.iter().all(|p| p.blocked.is_none())
            && self.previews.iter().any(|p| {
                if removing { p.removal.is_some() } else { p.changed }
            })
    }

    pub fn has_price(&self) -> bool {
        self.catalog
            .as_ref()
            .and_then(|c| c.get("hasPrice"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    pub fn has_key(&self) -> bool {
        self.catalog
            .as_ref()
            .and_then(|c| c.get("hasKey"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    pub fn list_public(&self) -> bool {
        self.catalog
            .as_ref()
            .and_then(|c| c.get("listPublic"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    pub fn usable_at(&self) -> i64 {
        self.catalog
            .as_ref()
            .and_then(|c| c.get("usableAt"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
    }

    pub fn usable_error(&self) -> Option<&str> {
        self.catalog
            .as_ref()
            .and_then(|c| c.get("usableError"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
    }

    pub fn fetched_at(&self) -> i64 {
        self.catalog
            .as_ref()
            .and_then(|c| c.get("fetchedAt").or_else(|| c.get("at")))
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
    }

    pub fn base_url(&self) -> Option<&str> {
        self.catalog
            .as_ref()
            .and_then(|c| c.get("baseUrl").or_else(|| c.get("endpoint")))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
    }

    pub fn source_name(&self) -> &str {
        self.catalog
            .as_ref()
            .and_then(|c| c.get("sourceName"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| tokenscope_core::models::find_source(&self.source).map(|d| d.name))
            .unwrap_or(self.source.as_str())
    }

    pub fn host(&self) -> &str {
        self.catalog
            .as_ref()
            .and_then(|c| c.get("host"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
    }

    pub fn raw_rows(&self) -> Option<&Vec<serde_json::Value>> {
        let catalog = self.catalog.as_ref()?;
        catalog
            .get("rows")
            .and_then(|m| m.as_array())
            .or_else(|| {
                catalog
                    .get("catalog")
                    .and_then(|c| c.get("rows"))
                    .and_then(|m| m.as_array())
            })
    }

    /// 严格遵循「不列不可用模型」口径：
    /// - `usableAt > 0` 时保留 `usable == true || configured`；
    /// - `usableAt == 0`（未配密钥或 `/v1/models` 失败）时仅保留 `configured`。
    pub fn rows(&self, configured: &HashSet<String>) -> Vec<serde_json::Value> {
        let Some(models) = self.raw_rows() else {
            return Vec::new();
        };
        let know_usable = self.usable_at() > 0;
        let q = self.search.trim().to_lowercase();
        let mut out: Vec<serde_json::Value> = models
            .iter()
            .filter(|m| {
                let id = m.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let usable = m.get("usable").and_then(|v| v.as_bool()) == Some(true);
                let useful = if know_usable {
                    usable || configured.contains(id)
                } else {
                    configured.contains(id)
                };
                if !useful {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                if id.to_lowercase().contains(&q) {
                    return true;
                }
                for key in ["vendor", "description", "name"] {
                    if m.get(key)
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| s.to_lowercase().contains(&q))
                    {
                        return true;
                    }
                }
                m.get("tags")
                    .and_then(|v| v.as_array())
                    .is_some_and(|arr| {
                        arr.iter().any(|x| {
                            x.as_str()
                                .is_some_and(|s| s.to_lowercase().contains(&q))
                        })
                    })
            })
            .cloned()
            .collect();
        if self.has_price() {
            out.sort_by(|a, b| {
                let pa = price_rank(a);
                let pb = price_rank(b);
                pb.partial_cmp(&pa)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| {
                        let ia = a.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        let ib = b.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        ia.cmp(ib)
                    })
            });
        } else {
            out.sort_by(|a, b| {
                let ia = a.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let ib = b.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let da = !configured.contains(ia);
                let db = !configured.contains(ib);
                da.cmp(&db).then_with(|| ia.cmp(ib))
            });
        }
        out
    }

    pub fn find_row(&self, id: &str) -> Option<&serde_json::Value> {
        self.raw_rows()?
            .iter()
            .find(|r| r.get("id").and_then(|v| v.as_str()) == Some(id))
    }
}

pub fn price_rank(row: &serde_json::Value) -> f64 {
    if let Some(p) = row.get("price") {
        if let Some(inp) = p.get("input").and_then(|v| v.as_f64()) {
            return inp;
        }
        if let Some(pc) = p.get("perCall").and_then(|v| v.as_f64()) {
            return pc;
        }
    }
    -1.0
}

pub fn count_usable_rows(v: &serde_json::Value) -> Option<usize> {
    let usable_at = v.get("usableAt").and_then(|x| x.as_i64()).unwrap_or(0);
    if usable_at <= 0 {
        return None;
    }
    let rows = v
        .get("rows")
        .and_then(|m| m.as_array())
        .or_else(|| {
            v.get("catalog")
                .and_then(|c| c.get("rows"))
                .and_then(|m| m.as_array())
        });
    if let Some(arr) = rows {
        return Some(
            arr.iter()
                .filter(|r| r.get("usable").and_then(|u| u.as_bool()) == Some(true))
                .count(),
        );
    }
    v.get("usableCount")
        .and_then(|x| x.as_u64())
        .map(|n| n as usize)
}
