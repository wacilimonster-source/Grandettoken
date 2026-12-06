//! 写入客户端前的预览必须属于当前选择；测试只注入合成回执，不读写客户端配置。

use serde_json::json;
use tokenscope_core::inject::Preview;

use super::test_app;
use crate::Msg;

fn fixture_preview() -> Vec<Preview> {
    vec![Preview {
        client: "opencode".into(),
        changed: true,
        ..Default::default()
    }]
}

#[test]
fn closed_client_preview_ignores_late_result() {
    let mut app = test_app("wave4-late-inject-preview");
    app.models.target_client = Some("opencode".into());
    app.models.preview_loading = true;
    let old = app.models.preview_gen;
    let _ = app.update(Msg::ModelsCloseInject);
    let _ = app.update(Msg::ModelsPreviews(old, fixture_preview()));
    assert!(app.models.previews.is_empty(), "关闭后旧预览不能重新出现");

    let _ = app.update(Msg::ModelsApply);
    assert!(app.toast.current.as_ref().is_some_and(|t| t.message.contains("核对当前配置")));
}

#[test]
fn changed_vault_or_endpoint_requires_new_preview() {
    let mut app = test_app("wave4-changed-inject-target");
    app.models.preview_loading = true;
    let old = app.models.preview_gen;
    let _ = app.update(Msg::ModelsVault("fixture-vault".into()));
    app.models.preview_loading = true;
    let current = app.models.preview_gen;
    let _ = app.update(Msg::ModelsPreviews(old, fixture_preview()));
    assert!(app.models.preview_loading, "迟到结果不能结束新预览");
    assert!(!app.models.can_confirm_preview(false));

    let _ = app.update(Msg::ModelsPreviews(current, fixture_preview()));
    assert!(app.models.can_confirm_preview(false));
    assert!(!app.models.can_confirm_preview(true));
    let _ = app.update(Msg::ModelsLoaded(Ok(json!({
        "source": "4sapi", "baseUrl": "http://127.0.0.1:12345/v1"
    }))));
    assert!(!app.models.can_confirm_preview(false));
}
