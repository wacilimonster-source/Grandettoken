use base64::Engine;
use rusqlite::Connection;
use tokenscope_runtime::AppRuntime;

#[tokio::test]
async fn clear_web_login_reports_a_failed_delete_and_can_retry() {
    keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("channel-clear.db");
    let runtime = AppRuntime::open(&path).unwrap();
    let db = Connection::open(path).unwrap();
    let sealed =
        tokenscope_core::backup_crypto::seal(br#"{"credential":"fixture-session","at":1000}"#)
            .unwrap();
    let row = base64::engine::general_purpose::STANDARD.encode(sealed);
    runtime
        .set_ui_setting("web_session_v1:workbuddy".into(), row)
        .await
        .unwrap();
    assert!(runtime.has_web_session("workbuddy"));

    db.execute_batch(
        "CREATE TRIGGER qa_session_delete BEFORE DELETE ON settings
        WHEN OLD.key = 'web_session_v1:workbuddy'
        BEGIN SELECT RAISE(ABORT, 'fixture refuses session delete'); END;",
    )
    .unwrap();
    let result = runtime.delete_key("workbuddy".into()).await;
    assert!(
        runtime.has_web_session("workbuddy"),
        "删除被拒后旧会话确实仍可读"
    );
    let error = result.expect_err("网页登录仍有效时不得报告清除成功");
    assert!(error.contains("清除网页会话失败"), "{error}");

    db.execute_batch("DROP TRIGGER qa_session_delete").unwrap();
    runtime.delete_key("workbuddy".into()).await.unwrap();
    assert!(
        !runtime.has_web_session("workbuddy"),
        "重试成功后不能再读到旧会话"
    );
}
