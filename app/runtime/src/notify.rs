//! 「跌破红线」通知的日去重：同一渠道同一天只提示一次。

use tokenscope_core::fetch::local_day_of;

use crate::{lock_rw, AppRuntime};

impl AppRuntime {
    /// 返回是否应当发通知；首次通过时把渠道 id 记进当天的去重集合。
    pub fn crit_notify_gate(&self, id: &str, now: i64) -> bool {
        let key = format!("crit_notified_v1:{}", local_day_of(now));
        let store = lock_rw(&self.store);
        let mut ids: Vec<String> = store
            .get_setting(&key)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        if ids.iter().any(|x| x == id) {
            return false;
        }
        ids.push(id.to_string());
        if let Ok(json) = serde_json::to_string(&ids) {
            if store.set_setting(&key, &json).is_err() {
                // 写失败也要让用户看到这一次通知；下次仍会重试写。
                return true;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_db(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gt-notify-test-{}-{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("tokenscope.db");
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn same_channel_same_day_only_once() {
        let path = temp_db("gate");
        let rt = AppRuntime::open(&path).expect("open");
        let now = 1_764_720_000; // 2025-12-01 前后，只用于分天
        assert!(rt.crit_notify_gate("codex", now));
        assert!(!rt.crit_notify_gate("codex", now));
        assert!(rt.crit_notify_gate("deepseek", now));
        assert!(rt.crit_notify_gate("codex", now + 86_400));
        let _ = std::fs::remove_file(&path);
    }
}
