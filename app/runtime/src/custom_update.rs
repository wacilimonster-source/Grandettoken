//! 更新已有自定义渠道定义（支持保留原有密钥或同步替换密钥）。

use std::sync::Arc;

use tokenscope_core::custom::CustomChannel;
use tokenscope_core::secrets;

use crate::{lock_rw, AppRuntime};

impl AppRuntime {
    pub async fn custom_update(
        &self,
        ch: CustomChannel,
        key: Option<String>,
    ) -> Result<String, String> {
        self.refuse_while_updating("更新自定义渠道")?;
        if ch.id.trim().is_empty() {
            return Err("缺少自定义渠道 ID".into());
        }
        ch.validate()?;
        self.refuse_if_config_broken()?;
        let _catalog = self.fetcher.lock_catalog_change().await;
        let id = ch.id.clone();
        let prev = lock_rw(&self.config)
            .custom_channels
            .iter()
            .find(|x| x.id == id)
            .cloned()
            .ok_or_else(|| "该自定义渠道不存在或已被删除".to_string())?;
        let mut saved = ch;
        saved.unit = saved.normalized_unit();
        let target_id = id.clone();
        self.save_config_off_main(move |c| {
            if let Some(slot) = c.custom_channels.iter_mut().find(|x| x.id == target_id) {
                *slot = saved;
            }
        })
        .await?;

        if let Some(new_key) = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
            let cid = id.clone();
            let store = Arc::clone(&self.store);
            let write_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
                // 先完成凭据库写入与旧链接清理，再清 SQLite 反查索引，避免凭据库失败时提前破坏反查表。
                secrets::set(&cid, &new_key)?;
                secrets::link_clear(&cid)?;
                let store = lock_rw(&store);
                store.vault_ref_clear(&cid)
            })
            .await
            .unwrap_or_else(|e| Err(format!("写密钥任务失败：{e}")));
            if let Err(e) = write_res {
                let rollback_id = id.clone();
                let rollback_ch = prev;
                return match self
                    .save_config_off_main(move |c| {
                        if let Some(slot) =
                            c.custom_channels.iter_mut().find(|x| x.id == rollback_id)
                        {
                            *slot = rollback_ch;
                        }
                    })
                    .await
                {
                    Ok(_) => Err(e),
                    Err(rb) => Err(format!("{e}；撤回未完成的渠道定义失败：{rb}")),
                };
            }
        }
        self.fetcher.invalidate();
        Ok(id)
    }
}
