//! Codex 重置顾问运行时接口（纯本地计算，不发网络请求、不兑换卡）。

use tokenscope_core::codex_reset::{advise, local_today_end, Advice, AdviceInput, Profile, ProfilePatch};
use tokenscope_core::fetch::now_ts;
use tokenscope_core::recovery::Snapshot;
use tokenscope_core::store::Store;

use crate::AppRuntime;

const PROFILE_PREFIX: &str = "codex_reset_profile_v1";

fn profile_key(scope: &str) -> String {
    format!("{PROFILE_PREFIX}:{scope}")
}

fn load_profile(store: &Store, id: &str) -> Result<(Profile, Option<String>), String> {
    let Some(scope) = Snapshot::stored_scope(store, id) else {
        return Ok((Profile::default(), None));
    };
    let raw = store.get_setting(&profile_key(&scope))?;
    let mut profile = match raw {
        Some(raw) => serde_json::from_str::<Profile>(&raw).unwrap_or_default(),
        None => Profile::default(),
    };
    profile.scope = Some(scope.clone());
    Ok((profile, Some(scope)))
}

impl AppRuntime {
    pub async fn codex_reset_profile_get(&self) -> Result<Profile, String> {
        Self::with_store(self.read_store.clone(), |store| {
            let (profile, _) = load_profile(store, "codex")?;
            Ok(profile)
        })
        .await
    }

    pub async fn codex_reset_profile_set(&self, patch: ProfilePatch) -> Result<Profile, String> {
        Self::with_store(self.store.clone(), move |store| {
            let (mut current, scope) = load_profile(store, "codex")?;
            let Some(scope) = scope else {
                return Err("没找到 Codex 账号范围，订阅到期日只在本轮生效，未落盘".into());
            };
            if patch.scope.as_deref() != Some(scope.as_str()) {
                return Err("Codex 账号已变化，请刷新后重新设置".into());
            }
            if patch.clear_sub_end {
                current.sub_end_at = None;
            } else if let Some(at) = patch.sub_end_at {
                if at <= 0 {
                    return Err("订阅到期日必须是有效日期".into());
                }
                current.sub_end_at = Some(at);
            }
            if let Some(need) = patch.need {
                current.need = need;
            }
            current.updated_at = now_ts();
            let raw = serde_json::to_string(&current)
                .map_err(|e| format!("序列化重置顾问设置失败: {e}"))?;
            store.set_setting(&profile_key(&scope), &raw)?;
            Ok(current)
        })
        .await
    }

    pub async fn codex_reset_advice(&self, mut input: AdviceInput) -> Result<Advice, String> {
        let now = now_ts();
        Self::with_store(self.read_store.clone(), move |store| {
            let scope = Snapshot::stored_scope(store, "codex");
            if input.scope != scope {
                return Err("Codex 账号已变化，请刷新后重新计算".into());
            }
            if input.today_end_at.is_none() {
                input.today_end_at = local_today_end(now);
            }
            Ok(advise(&input, now))
        })
        .await
    }
}
