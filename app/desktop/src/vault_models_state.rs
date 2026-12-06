//! 密钥箱内嵌可用模型目录状态：按密钥 ID 独立缓存、筛选、折叠分页与内联模型详情。

use std::collections::{HashMap, HashSet};

use tokenscope_core::vault_models::{VaultModelCatalog, VaultModelRow};

/// 单卡默认展示模型条数，超过后需点「展开全部」（搜索时始终全量匹配）。
pub const DEFAULT_MODEL_LIMIT: usize = 20;

#[derive(Debug, Clone, Default)]
pub struct VaultModelsState {
    /// `vault_id -> 可用模型目录`（启动/进密钥箱时加载 SQLite 缓存，点刷新拉实时）
    pub catalogs: HashMap<String, VaultModelCatalog>,
    /// 正在请求可用模型的 `vault_id` 集合
    pub loading: HashSet<String>,
    /// 最近一次拉取错误（`vault_id -> 错误文案`）
    pub errors: HashMap<String, String>,
    /// 每张卡片内的模型筛选词（`vault_id -> query`）
    pub searches: HashMap<String, String>,
    /// 已点「展开全部」的卡片集合
    pub expanded_all: HashSet<String>,
    /// 当前展开内联详情的模型 `(vault_id, model_id)`
    pub detail: Option<(String, String)>,
    /// 从首页渠道详情跳转过来时待自动展开的目标渠道 ID（等 `VaultLoaded` 回来后定位）
    pub pending_channel: Option<String>,
}

impl VaultModelsState {
    pub fn catalog(&self, vault_id: &str) -> Option<&VaultModelCatalog> {
        self.catalogs.get(vault_id)
    }

    pub fn model_count(&self, vault_id: &str) -> Option<usize> {
        self.catalogs.get(vault_id).map(|c| c.rows.len())
    }

    /// 顶部全局搜索命中了该把密钥下多少个已缓存模型。
    pub fn matching_model_count(&self, vault_id: &str, query: &str) -> usize {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return 0;
        }
        let Some(cat) = self.catalogs.get(vault_id) else {
            return 0;
        };
        cat.rows.iter().filter(|r| row_matches(r, &q)).count()
    }

    /// 按筛选词返回可见模型列表（当卡内搜索为空且顶部全局搜索命中模型时，自动沿用顶部搜索词）。
    pub fn filtered_rows<'a>(
        &'a self,
        vault_id: &str,
        global_query: &str,
    ) -> (Vec<&'a VaultModelRow>, bool) {
        let Some(cat) = self.catalogs.get(vault_id) else {
            return (Vec::new(), false);
        };
        let local_q = self
            .searches
            .get(vault_id)
            .map(String::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let active_q = if !local_q.is_empty() {
            local_q
        } else {
            let gq = global_query.trim().to_lowercase();
            if !gq.is_empty() && cat.rows.iter().any(|r| row_matches(r, &gq)) {
                gq
            } else {
                String::new()
            }
        };
        let filtering = !active_q.is_empty();
        let rows: Vec<&VaultModelRow> = if filtering {
            cat.rows
                .iter()
                .filter(|r| row_matches(r, &active_q))
                .collect()
        } else {
            cat.rows.iter().collect()
        };
        (rows, filtering)
    }

    pub fn clear_for(&mut self, vault_id: &str) {
        self.catalogs.remove(vault_id);
        self.loading.remove(vault_id);
        self.errors.remove(vault_id);
        self.searches.remove(vault_id);
        self.expanded_all.remove(vault_id);
        if self
            .detail
            .as_ref()
            .is_some_and(|(vid, _)| vid == vault_id)
        {
            self.detail = None;
        }
    }
}

pub fn row_matches(r: &VaultModelRow, q_lower: &str) -> bool {
    if q_lower.is_empty() {
        return true;
    }
    r.id.to_lowercase().contains(q_lower)
        || r.vendor.to_lowercase().contains(q_lower)
        || r.description.to_lowercase().contains(q_lower)
        || r.tags
            .iter()
            .any(|t| t.to_lowercase().contains(q_lower))
}
