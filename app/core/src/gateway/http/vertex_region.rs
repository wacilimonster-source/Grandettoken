//! Vertex 区域端点按模型自动回落 `global` 的内存状态缓存。
//!
//! 仅记录「某渠道在某优先区域下该模型返回 404、须直走 global」的短期结论，
//! 避免每轮对话重复打一次 404 往返；配置变更或 TTL 到期后自动失效。

use std::collections::BTreeMap;

/// 区域 404 回落 global 的记忆时长（30 分钟）。
pub(crate) const FALLBACK_TTL_SECS: i64 = 30 * 60;
const MAX_FALLBACK_ENTRIES: usize = 256;

#[derive(Default)]
pub struct VertexRegionFallbackCache {
    entries: BTreeMap<(String, String, String), i64>,
}

impl VertexRegionFallbackCache {
    pub fn is_global_only(
        &self,
        channel_id: &str,
        location: &str,
        upstream_model: &str,
        now: i64,
    ) -> bool {
        let key = (
            channel_id.to_string(),
            location.to_ascii_lowercase(),
            upstream_model.to_string(),
        );
        self.entries
            .get(&key)
            .is_some_and(|&expires_at| expires_at > now)
    }

    pub fn mark_global_only(
        &mut self,
        channel_id: &str,
        location: &str,
        upstream_model: &str,
        now: i64,
    ) {
        self.prune_expired(now);
        if self.entries.len() >= MAX_FALLBACK_ENTRIES {
            if let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, &exp)| exp)
                .map(|(k, _)| k.clone())
            {
                self.entries.remove(&oldest_key);
            }
        }
        let key = (
            channel_id.to_string(),
            location.to_ascii_lowercase(),
            upstream_model.to_string(),
        );
        self.entries
            .insert(key, now.saturating_add(FALLBACK_TTL_SECS));
    }

    pub fn clear_channel(&mut self, channel_id: &str) {
        self.entries.retain(|(cid, _, _), _| cid != channel_id);
    }

    fn prune_expired(&mut self, now: i64) {
        self.entries.retain(|_, &mut expires_at| expires_at > now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_cache_respects_ttl_channel_isolation_and_clear() {
        let mut cache = VertexRegionFallbackCache::default();
        assert!(!cache.is_global_only("ch1", "us-central1", "google/gemini-4-neon", 100));

        cache.mark_global_only("ch1", "us-central1", "google/gemini-4-neon", 100);
        assert!(cache.is_global_only("ch1", "us-central1", "google/gemini-4-neon", 100));
        assert!(cache.is_global_only("ch1", "US-CENTRAL1", "google/gemini-4-neon", 100 + FALLBACK_TTL_SECS - 1));
        assert!(!cache.is_global_only("ch1", "us-central1", "google/gemini-4-neon", 100 + FALLBACK_TTL_SECS));
        assert!(!cache.is_global_only("ch1", "asia-southeast1", "google/gemini-4-neon", 100));
        assert!(!cache.is_global_only("ch2", "us-central1", "google/gemini-4-neon", 100));

        cache.mark_global_only("ch2", "asia-southeast1", "google/gemini-4-hydrogen", 100);
        cache.clear_channel("ch1");
        assert!(!cache.is_global_only("ch1", "us-central1", "google/gemini-4-neon", 100));
        assert!(cache.is_global_only("ch2", "asia-southeast1", "google/gemini-4-hydrogen", 100));
    }
}
