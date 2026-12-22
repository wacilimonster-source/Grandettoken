//! 网关表单通过实际保存任务写入 SQLite，重开时仍区分停用全部模型与不限制。

use std::time::Duration;

use iced::futures::StreamExt;
use iced_runtime::{task::into_stream, Action};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokenscope_core::gateway::effective_models;
use tokenscope_runtime::{gateway_svc::GatewayStatus, AppRuntime};

use super::{test_app, test_db_path};
use crate::gateway_state::GatewayField;
use crate::{DesktopApp, Msg};

async fn submit_form(app: &mut DesktopApp) -> GatewayStatus {
    let task = app.update(Msg::GatewayPublish);
    let mut stream = into_stream(task).expect("saving schedules a gateway task");
    let reply = tokio::time::timeout(Duration::from_secs(10), stream.next())
        .await
        .expect("gateway task did not finish");
    let Some(Action::Output(Msg::GatewayOpDone(result))) = reply else {
        panic!("gateway form did not return its save result");
    };
    let status = result.expect("gateway form save");
    let _ = app.update(Msg::GatewayOpDone(Ok(status.clone())));
    status
}

#[tokio::test]
async fn gateway_form_save_persists_empty_allowlist() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
    let fixture = tokio::spawn(async move {
        let body = r#"{"object":"list","data":[{"id":"fixture-model"}]}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        loop {
            let (conn, _) = listener.accept().await.unwrap();
            let mut conn = BufReader::new(conn);
            let mut line = String::new();
            conn.read_line(&mut line).await.unwrap();
            assert!(line.starts_with("GET /v1/models "));
            loop {
                line.clear();
                if conn.read_line(&mut line).await.unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            conn.get_mut().write_all(response.as_bytes()).await.unwrap();
        }
    });

    let name = "wave4-gw-form-save";
    let mut app = test_app(name);
    app.gateway.alias = "fixture".into();
    app.gateway.base_url = base_url;
    app.gateway.no_key = true;
    app.gateway.system_proxy = false;
    let status = submit_form(&mut app).await;
    let channel = &status.settings.channels[0];
    let id = channel.channel_id.clone();
    assert_eq!(channel.allowed_models, None);
    assert_eq!(effective_models(channel), ["fixture-model"]);

    let _ = app.update(Msg::GatewayEdit(id.clone()));
    let _ = app.update(Msg::GatewayWhitelistAll(false));
    let status = submit_form(&mut app).await;
    assert!(effective_models(&status.settings.channels[0]).is_empty());

    let _ = app.update(Msg::GatewayEdit(id));
    let _ = app.update(Msg::GatewayField(GatewayField::Alias, "fixture-renamed".into()));
    let _ = submit_form(&mut app).await;
    let saved = AppRuntime::open(&test_db_path(name)).unwrap().gateway_status().unwrap();
    let channel = &saved.settings.channels[0];
    assert_eq!(channel.alias, "fixture-renamed");
    assert_eq!(channel.models, ["fixture-model"]);
    assert_eq!(channel.allowed_models, Some(vec![]));
    assert!(effective_models(channel).is_empty());
    fixture.abort();
}

#[test]
fn gateway_overhaul_tabs_inline_edit_model_probe_and_usage_filter() {
    let mut app = test_app("wave4-gw-overhaul");

    // 1. 仅保留 3 个标签（0 渠道 / 1 接入设置 / 2 用量账本），越界索引被钳制到 2
    let _ = app.update(Msg::GatewayTab(3));
    assert_eq!(app.gateway.tab, 2);
    let _ = app.update(Msg::GatewayTab(1));
    assert_eq!(app.gateway.tab, 1);
    let _ = app.update(Msg::GatewayTab(0));
    assert_eq!(app.gateway.tab, 0);

    // 2. 渠道内联编辑：再次点同一渠道会收起编辑，且不展开顶部新建表单
    let mut status = app.runtime.gateway_status().unwrap();
    status.settings.channels.push(tokenscope_core::gateway::Published {
        channel_id: "ch-inline".into(),
        vault_id: String::new(),
        no_upstream_key: true,
        source: "openai_compat".into(),
        wire: Default::default(),
        template: String::new(),
        base_url: "https://example.com/v1".into(),
        alias: "demo".into(),
        host: "example.com".into(),
        models: vec!["gpt-5".into()],
        manual_models: vec![],
        updated_at: 1,
        allowed_models: None,
        system_proxy: false,
        custom_headers: Default::default(),
        thinking_mode: Default::default(),
        thought_policy: Default::default(),
        safety_policy: Default::default(),
        vertex_location: String::new(),
        last_status: "ok".into(),
        last_error: None,
        last_checked_at: None,
    });
    app.gateway.status = Some(status);
    app.gateway.publish_form_open = true;

    let _ = app.update(Msg::GatewayEdit("ch-inline".into()));
    assert_eq!(app.gateway.editing.as_deref(), Some("ch-inline"));
    assert!(!app.gateway.publish_form_open);

    let _ = app.update(Msg::GatewayEdit("ch-inline".into()));
    assert_eq!(app.gateway.editing, None);

    // 3. 右键模型菜单 + 单模型测连通结果回写到该渠道卡
    let _ = app.update(Msg::GatewayModelMenu(Some(("ch-inline".into(), "gpt-5".into()))));
    assert_eq!(
        app.gateway.model_menu,
        Some(("ch-inline".into(), "gpt-5".into()))
    );
    let _ = app.update(Msg::GatewayProbeModelDone(
        "ch-inline".into(),
        "gpt-5".into(),
        Ok("✓ HTTP 200 · 123ms".into()),
    ));
    assert_eq!(
        app.gateway.probe_results.get("ch-inline"),
        Some(&(true, "[gpt-5] ✓ HTTP 200 · 123ms".into()))
    );
    let _ = app.update(Msg::GatewayProbeModelDone(
        "ch-inline".into(),
        "gpt-5".into(),
        Err("timeout".into()),
    ));
    assert_eq!(
        app.gateway.probe_results.get("ch-inline"),
        Some(&(false, "[gpt-5] ✗ timeout".into()))
    );

    // 4. 用量账本「全部 / 仅失败」筛选切换
    assert!(!app.gateway.usage_only_errors);
    let _ = app.update(Msg::GatewayUsageFilter(true));
    assert!(app.gateway.usage_only_errors);
    let _ = app.update(Msg::GatewayUsageFilter(false));
    assert!(!app.gateway.usage_only_errors);
}
