//! 网页会话回归使用合成数据，不打开真实登录窗或读取浏览器凭据。

use super::web_google_cloud::{persist_google_capture, persist_google_error};
use super::*;
use tokenscope_core::{google_cloud as gc, store::Store};
use tokenscope_webcapture::CaptureResult;

#[test]
fn sealed_web_session_roundtrips_and_rejects_tamper() {
    let sealed = seal_session("cookie:session=a; session_2=b", 1_700_000_000).unwrap();
    let opened = open_session(&sealed).expect("open");
    assert_eq!(opened.credential, "cookie:session=a; session_2=b");
    assert_eq!(opened.at, 1_700_000_000);
    let mut raw = base64::engine::general_purpose::STANDARD.decode(sealed.as_bytes()).unwrap();
    let middle = raw.len() / 2;
    raw[middle] ^= 0x01;
    let tampered = base64::engine::general_purpose::STANDARD.encode(raw);
    assert!(open_session(&tampered).is_none(), "被改过的会话必须拒绝");
}

#[test]
fn google_connection_and_refresh_share_profile() {
    let path = std::env::temp_dir().join(format!("gt-gc-profile-{}.db", std::process::id()));
    let root = std::env::temp_dir().join(format!("gt-gc-root-{}", std::process::id()));
    let rt = AppRuntime::open(&path).unwrap();
    let login = rt.capture_request_in(CaptureMode::GoogleCloudLogin, None, &root);
    let refresh = rt.capture_request_in(CaptureMode::GoogleCloudRefresh, None, &root);
    assert_eq!(login.profile_dir, refresh.profile_dir);
    assert!(login.cookie_urls.is_empty() && refresh.cookie_urls.is_empty());
    assert!(login.result_prefix.is_some() && refresh.result_prefix.is_some());
    drop(rt);
    let _ = std::fs::remove_file(path);
}

fn grants(account: &str) -> gc::Capture {
    gc::Capture {
        account: account.into(),
        rows: vec![gc::CaptureRow {
            id: "fixture-grant".into(),
            name: "合成赠金".into(),
            status: "available".into(),
            amount: "US$10.00".into(),
            scope: "fixture".into(),
            end_date: Some("2026-12-15".into()),
        }],
    }
}

#[test]
fn disconnected_google_account_rejects_late_refresh() {
    let store = Store::open(std::path::Path::new(":memory:")).unwrap();
    let a = "AAAAAA-AAAAAA-AAAAAA";
    let b = "BBBBBB-BBBBBB-BBBBBB";
    let refresh = |account, requested| {
        persist_google_capture(&store, grants(account), Some(requested), CaptureMode::GoogleCloudRefresh, 200)
    };
    gc::capture(&store, grants(a), None, 100).unwrap();
    gc::disconnect(&store).unwrap();
    assert!(refresh(a, a).is_err());
    assert!(gc::load(&store).unwrap().selected.is_none());

    gc::capture(&store, grants(b), None, 150).unwrap();
    assert!(refresh(a, a).is_err(), "旧请求不能切回已换掉的账号");
    assert!(refresh(a, b).is_err(), "返回的表格须属于请求的账号");
    refresh(b, b).unwrap();
    let saved = gc::load(&store).unwrap();
    assert_eq!(saved.selected.as_deref(), Some(b));
    assert_eq!(saved.accounts[a].updated_at, 100);
    assert_eq!(saved.accounts[b].updated_at, 200);
}

#[tokio::test]
async fn google_cloud_refresh_persists_success_auth_failure_and_empty_exit() {
    let path = std::env::temp_dir().join(format!(
        "gt-gc-refresh-outcomes-{}.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let rt = AppRuntime::open(&path).unwrap();
    let acc = "014751-1617A9-B05C4C";
    {
        let store = lock_rw(&rt.store);
        gc::capture(&store, grants(acc), None, 100).unwrap();
    }

    // 1. 跳转登录页快速失败：保留旧余额、落库错误原因、渠道视图标为过期错误。
    let auth_err = "Google 登录已失效，请点击「连接 / 切换结算账号」重新登录";
    let res = rt
        .finish_google_cloud_refresh(
            acc.into(),
            Ok(CaptureResult::err("google-cloud-refresh", auth_err)),
        )
        .await;
    assert_eq!(res.unwrap_err(), auth_err);
    {
        let store = lock_rw(&rt.read_store);
        let ledger = gc::load(&store).unwrap();
        assert_eq!(ledger.accounts[acc].updated_at, 100);
        assert_eq!(ledger.accounts[acc].error.as_deref(), Some(auth_err));
        let ch = gc::channel(&store, &tokenscope_core::config::Config::default(), 150);
        assert_eq!(ch.error.as_deref(), Some(auth_err));
        assert!(ch.stale && !ch.valid);
    }

    // 2. 子进程无结果退出：同样落库失败原因。
    let empty_err = "抓包子进程未返回结果";
    let res = rt
        .finish_google_cloud_refresh(acc.into(), Err(empty_err.into()))
        .await;
    assert_eq!(res.unwrap_err(), empty_err);
    {
        let store = lock_rw(&rt.read_store);
        assert_eq!(
            gc::load(&store).unwrap().accounts[acc].error.as_deref(),
            Some(empty_err)
        );
    }

    // 3. 正常表格返回：更新余额并清除旧错误。
    let payload_json = serde_json::json!({
        "account": acc,
        "rows": [{
            "id": "fixture-grant-2",
            "name": "新赠金",
            "status": "Available",
            "amount": "US$25.50",
            "scope": "fixture",
            "endDate": "2026-12-31"
        }]
    });
    let b64 = base64::engine::general_purpose::STANDARD.encode(payload_json.to_string().as_bytes());
    let ok_capture = CaptureResult {
        ok: true,
        provider: "google-cloud-refresh".into(),
        cancelled: false,
        cookies: std::collections::HashMap::new(),
        jar: Vec::new(),
        payload: Some(serde_json::json!({
            "resultUrl": format!("https://grandettoken.invalid/google-cloud/nonce#{b64}")
        })),
        error: None,
    };
    rt.finish_google_cloud_refresh(acc.into(), Ok(ok_capture))
        .await
        .unwrap();
    {
        let store = lock_rw(&rt.read_store);
        let ledger = gc::load(&store).unwrap();
        assert!(ledger.accounts[acc].error.is_none());
        assert_eq!(ledger.accounts[acc].credits[0].remaining, 25.50);
    }

    // 4. 断开账号后，迟到的失败不能污染已断开账号。
    {
        let store = lock_rw(&rt.store);
        gc::disconnect(&store).unwrap();
        persist_google_error(&store, acc, "迟到错误").unwrap();
        assert!(gc::load(&store).unwrap().accounts[acc].error.is_none());
    }

    drop(rt);
    let _ = std::fs::remove_file(&path);
}
