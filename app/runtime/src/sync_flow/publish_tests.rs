use std::cell::Cell;
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Waker};

use super::*;

#[tokio::test]
async fn queued_auto_publish_rechecks_the_current_paused_group() {
    const NOW: i64 = 1_000;
    let dir = tempfile::tempdir().unwrap();
    let rt = AppRuntime::open(&dir.path().join("sync.db")).unwrap();
    rt.save_sync_fields(|c| {
        c.sync_enabled = true;
        c.sync_relay_id = Some("00112233445566778899aabbccddeeff".into());
        c.sync_source = Some("s_00112233445566778899aabbccddeeff".into());
        c.sync_publish_interval_sec = 60;
    })
    .await
    .unwrap();
    assert!(profile::automatic_publish_due(&rt.get_config(), NOW));

    let sends = Cell::new(0);
    let send = || async {
        sends.set(sends.get() + 1);
        Ok(SyncCreateResult {
            gist_id: String::new(),
            sync_code: String::new(),
            seq: 1,
            bytes: 0,
        })
    };
    let restoring = rt.sync_flow.publish.lock().await;
    let mut queued = pin!(rt.auto_publish_tick(NOW, send()));
    assert!(queued
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
        .is_pending());
    rt.save_sync_fields(|c| {
        c.sync_enabled = false;
        c.sync_relay_id = Some("ffeeddccbbaa99887766554433221100".into());
        c.sync_source = Some("s_ffeeddccbbaa99887766554433221100".into());
    })
    .await
    .unwrap();
    drop(restoring);
    queued.await;
    assert_eq!(sends.get(), 0, "找回后已暂停的组不能被旧任务发布");
    assert!(rt.get_config().sync_last_error.is_none());

    rt.save_sync_fields(|c| c.sync_enabled = true)
        .await
        .unwrap();
    rt.auto_publish_tick(NOW, send()).await;
    assert_eq!(sends.get(), 1, "明确启用的组到期仍可正常发布");
}
