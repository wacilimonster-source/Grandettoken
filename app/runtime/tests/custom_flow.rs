use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{http::HeaderMap, routing::get, Json, Router};
use keyring::credential::{Credential, CredentialApi, CredentialBuilderApi};
use keyring::mock::MockCredential;
use serde_json::json;
use tokenscope_core::{config::Config, custom::CustomChannel, secrets, store::Store};
use tokenscope_runtime::{lock_rw, AppRuntime};

// An integration-test binary owns its keyring builder for the whole process.
// Persist mock entries by identity without reading or writing the system store.
type KeyId = (Option<String>, String, String);

#[derive(Clone, Default)]
struct TestKeys(Arc<Mutex<HashMap<KeyId, Arc<MockCredential>>>>);

impl TestKeys {
    fn fail_next_for_saved_key(&self, id: &str) {
        let keys = self.0.lock().expect("test credential map");
        let (_, key) = keys
            .iter()
            .find(|((_, _, user), key)| user == id && key.get_secret().is_ok())
            .expect("saved test key");
        key.set_error(keyring::Error::NoStorageAccess(Box::new(
            std::io::Error::new(std::io::ErrorKind::PermissionDenied, "fixture denied"),
        )));
    }
}

impl CredentialBuilderApi for TestKeys {
    fn build(
        &self,
        target: Option<&str>,
        service: &str,
        user: &str,
    ) -> keyring::Result<Box<Credential>> {
        let id = (
            target.map(str::to_owned),
            service.to_owned(),
            user.to_owned(),
        );
        let mut keys = self.0.lock().expect("test credential map");
        Ok(Box::new(TestEntry(keys.entry(id).or_default().clone())))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct TestEntry(Arc<MockCredential>);

impl CredentialApi for TestEntry {
    fn set_secret(&self, value: &[u8]) -> keyring::Result<()> {
        self.0.set_secret(value)
    }

    fn get_secret(&self) -> keyring::Result<Vec<u8>> {
        self.0.get_secret()
    }

    fn delete_credential(&self) -> keyring::Result<()> {
        self.0.delete_credential()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[tokio::test]
async fn custom_channel_probe_save_and_remove_keep_history_but_clear_live_state() {
    let keys = TestKeys::default();
    keyring::set_default_credential_builder(Box::new(keys.clone()));
    let dir = tempfile::tempdir().expect("isolated settings directory");
    tokenscope_core::diaglog::set_dir(dir.path().to_path_buf());
    let db = dir.path().join("custom-flow.db");
    let mut runtime = AppRuntime::open(&db).expect("isolated runtime");
    let fetcher = &mut Arc::get_mut(&mut runtime)
        .expect("unshared runtime")
        .fetcher;
    Arc::get_mut(fetcher).expect("unshared fetcher").http = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("loopback client");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fixture");
    let addr = listener.local_addr().expect("fixture address");
    let server = tokio::spawn(async move {
        let router = Router::new().route(
            "/balance",
            get(|headers: HeaderMap| async move {
                assert_eq!(
                    headers.get("authorization").and_then(|v| v.to_str().ok()),
                    Some("Bearer fixture")
                );
                Json(json!({"data": {"remaining": 42.5}}))
            }),
        );
        axum::serve(listener, router)
            .await
            .expect("serve balance fixture");
    });
    let ch = CustomChannel {
        name: "合成余额渠道".into(),
        short: "验收".into(),
        url: format!("http://{addr}/balance"),
        method: "GET".into(),
        path: "data.remaining".into(),
        unit: "CNY".into(),
        ..Default::default()
    };
    let mut invalid = ch.clone();
    invalid.path = "data.unknown".into();
    assert!(
        !runtime
            .custom_test(invalid, "fixture".into())
            .await
            .unwrap()
            .ok
    );
    let report = runtime
        .custom_test(ch.clone(), "fixture".into())
        .await
        .unwrap();
    server.abort();
    assert!(report.ok, "{:?}", report.error);
    assert_eq!(report.remaining, Some(42.5));
    let before_save = Store::open_readonly(&db).unwrap();
    assert!(Config::try_load(&before_save)
        .unwrap()
        .custom_channels
        .is_empty());
    assert_eq!(
        before_save.latest_snapshot(&ch.id).unwrap(),
        None,
        "自检只读取远端，不写历史"
    );
    drop(before_save);

    let id = runtime
        .custom_add(ch.clone(), "fixture".into())
        .await
        .expect("save definition and key");
    let persisted = Config::try_load(&Store::open_readonly(&db).unwrap()).unwrap();
    assert_eq!(persisted.custom_channels.len(), 1);
    assert_eq!(persisted.custom_channels[0].id, id);
    assert_eq!(
        secrets::channel_key(&id).unwrap().as_deref(),
        Some("fixture")
    );

    let restore_key = format!("quota_snapshot_v1:{id}");
    {
        let store = lock_rw(&runtime.store);
        store
            .record_fp(
                &id,
                "fixture-scope",
                86_400,
                Some(42.5),
                None,
                None,
                "balance",
            )
            .unwrap();
        store
            .set_setting(&restore_key, "temporary recovery row")
            .unwrap();
        store.vault_ref_set(&id, "qa-vault").unwrap();
    }
    secrets::link_set(&id, "qa-vault").unwrap();
    let warning = runtime
        .custom_remove(id.clone())
        .await
        .expect("remove definition");
    assert_eq!(warning, None);
    let store = Store::open_readonly(&db).unwrap();
    assert!(Config::try_load(&store).unwrap().custom_channels.is_empty());
    assert_eq!(secrets::channel_key(&id).unwrap(), None);
    assert_eq!(secrets::link_get(&id).unwrap(), None);
    assert_eq!(store.latest_snapshot(&id).unwrap(), Some((86_400, 42.5)));
    assert_eq!(
        (
            store.get_setting(&restore_key).unwrap(),
            store.vault_ref_pairs().unwrap()
        ),
        (None, Vec::new()),
        "删除定义后，余额恢复缓存和密钥箱反查索引都必须清理"
    );

    // 新定义分配单调递增新号，不再复用旧 id，彻底隔离历史余额与恢复缓存（R2-P2-10）。
    let next_id = runtime
        .custom_add(ch.clone(), "replacement-fixture".into())
        .await
        .unwrap();
    assert_ne!(next_id, id);
    assert_eq!(next_id, "custom-2");
    assert_eq!(store.latest_snapshot(&id).unwrap(), Some((86_400, 42.5)));
    assert_eq!(store.latest_snapshot(&next_id).unwrap(), None);

    // P1-1 回归：custom_update 写密钥失败时，配置定义与既有密钥箱引用须完整回滚。
    // 先锁定渠道密钥条目（再写 link_set），避免 HashMap 匹配到同名 link 条目。
    keys.fail_next_for_saved_key(&next_id);
    secrets::link_set(&next_id, "qa-vault").unwrap();
    lock_rw(&runtime.store)
        .vault_ref_set(&next_id, "qa-vault")
        .unwrap();
    let mut updated = ch.clone();
    updated.id = next_id.clone();
    updated.name = "不应落盘的新名称".into();
    updated.path = "data.should_rollback".into();
    assert!(
        runtime
            .custom_update(updated, Some("new-secret".into()))
            .await
            .is_err(),
        "写密钥失败必须返回错误"
    );
    let after_fail = Config::try_load(&store).unwrap();
    let cur = after_fail
        .custom_channels
        .iter()
        .find(|c| c.id == next_id)
        .expect("原定义仍在");
    assert_eq!(cur.name, "合成余额渠道", "定义名称须回滚");
    assert_eq!(cur.path, "data.remaining", "定义路径须回滚");
    assert_eq!(
        secrets::link_get(&next_id).unwrap().as_deref(),
        Some("qa-vault"),
        "既有链接不得提前被清除"
    );
    assert_eq!(
        store.vault_ref_pairs().unwrap(),
        vec![(next_id.clone(), "qa-vault".to_string())],
        "既有密钥箱反查索引不得提前被清除"
    );
    // 清理回滚回归留下的链接以便继续测试删除路径
    secrets::link_clear(&next_id).unwrap();
    lock_rw(&runtime.store).vault_ref_clear(&next_id).unwrap();

    // 清凭据失败不是定义删除失败，且其余清理仍要完成。
    keys.fail_next_for_saved_key(&next_id);
    secrets::link_set(&next_id, "qa-vault").unwrap();
    lock_rw(&runtime.store)
        .vault_ref_set(&next_id, "qa-vault")
        .unwrap();
    let warning = runtime
        .custom_remove(next_id.clone())
        .await
        .unwrap()
        .expect("partial success warning");
    assert!(warning.contains("fixture denied"), "{warning}");
    assert!(Config::try_load(&store).unwrap().custom_channels.is_empty());
    assert_eq!(secrets::link_get(&next_id).unwrap(), None);
    assert_eq!(store.vault_ref_pairs().unwrap(), Vec::new());
    assert_eq!(
        secrets::channel_key(&next_id).unwrap().as_deref(),
        Some("replacement-fixture")
    );

    secrets::set("deepseek", "builtin-fixture").unwrap();
    assert!(runtime.custom_remove("deepseek".into()).await.is_err());
    assert_eq!(
        secrets::channel_key("deepseek").unwrap().as_deref(),
        Some("builtin-fixture")
    );
}
