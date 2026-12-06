use super::*;

#[test]
fn pairing_code_and_url_are_actionable_then_cleared() {
    let mut info = Info::default();
    info.active = true;
    info.observe_line("1. Verify this device in your browser:");
    info.observe_line("    https://mcp.desktopcommander.app/pair?code=AB12-CD34");
    info.observe_line("2. Make sure the code matches:");
    info.observe_line("      AB12-CD34");
    let snap = info.snapshot();
    assert_eq!(snap.phase, "pairing");
    assert_eq!(snap.code.as_deref(), Some("AB12-CD34"));
    assert!(snap.verification_url.is_some());
    info.observe_line("✅ Device verified");
    let snap = info.snapshot();
    assert_eq!(snap.phase, "connecting");
    assert!(snap.code.is_none() && snap.verification_url.is_none());
}

#[test]
fn node_too_old_is_sticky() {
    let mut info = Info::default();
    info.active = true;
    info.observe_line("DC_NODE_TOO_OLD");
    info.observe_line("✅ Device ready");
    assert_eq!(info.snapshot().phase, "needs-node");
}

#[test]
fn verify_accepts_pinned_launcher_and_supported_node() {
    let report = build_verify_report(
        LAUNCH,
        Ok("v22.12.0".into()),
        false,
        true,
        &Info::default(),
    );
    assert!(report.ok, "issues: {:?}", report.issues);
    assert_eq!(report.pinned_version, launcher_version(LAUNCH));
    assert!(report.pinned_version.is_some());
    assert!(report.node_ok);
    assert!(report.job_managed);
    assert!(report.pairing_redacted);
}

#[test]
fn unpinned_launcher_and_missing_node_are_reported() {
    let bad = "const PKG = \"@wonderwhy-er/desktop-commander\";\nconst VERSION = \"1.2.3\";\n";
    let report = build_verify_report(
        bad,
        Err("未找到 node.exe（需要 Node.js 22.12 或更新版本）".into()),
        false,
        true,
        &Info::default(),
    );
    assert!(!report.ok);
    assert!(!report.node_ok);
    assert!(report.node_version.is_none());
    assert!(report.issues.iter().any(|i| i.contains("PKG@VERSION")));
    assert!(report.issues.iter().any(|i| i.contains("node.exe")));
}

#[test]
fn floating_package_version_is_rejected() {
    let launch = format!(
        "const VERSION = \"0.3.4\";\n`${{PKG}}@${{VERSION}}`\n{LAUNCH_PKG}@0.3.4"
    );
    let report = build_verify_report(
        &launch,
        Ok("v22.12.0".into()),
        false,
        true,
        &Info::default(),
    );
    assert!(!report.ok);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("带版本号的包名字面量")));
}

#[test]
fn leaked_pairing_code_is_reported() {
    let info = Info {
        active: true,
        code: Some("AB12-CD34".into()),
        verify: Some("https://mcp.desktopcommander.app/pair?code=AB12-CD34".into()),
        logs: vec!["      AB12-CD34".into()],
        ..Default::default()
    };
    let report = build_verify_report(
        LAUNCH,
        Ok("v22.12.0".into()),
        false,
        true,
        &info,
    );
    assert!(!report.pairing_redacted);
    assert!(!report.ok);
    assert!(report
        .issues
        .iter()
        .any(|i| i.contains("配对码或验证链接")));
}

#[test]
fn pairing_flow_keeps_secrets_out_of_logs() {
    let mut info = Info::default();
    info.active = true;
    info.observe_line("1. Verify this device in your browser:");
    info.observe_line("    https://mcp.desktopcommander.app/pair?code=AB12-CD34");
    info.observe_line("2. Make sure the code matches:");
    info.observe_line("      AB12-CD34");
    let report = build_verify_report(
        LAUNCH,
        Ok("v22.12.0".into()),
        true,
        true,
        &info,
    );
    assert!(report.pairing_redacted);
    assert!(!info.logs.iter().any(|line| line.contains("AB12-CD34")));
}

#[test]
fn running_without_job_is_reported() {
    let report = build_verify_report(
        LAUNCH,
        Ok("v22.12.0".into()),
        true,
        false,
        &Info::default(),
    );
    assert!(!report.job_managed);
    assert!(!report.ok);
    assert!(report.issues.iter().any(|i| i.contains("Job")));
}

#[test]
fn last_run_summary_reports_phase() {
    let info = Info {
        active: true,
        phase: CommanderPhase::Online,
        status: "设备已在线".into(),
        ..Default::default()
    };
    let report = build_verify_report(
        LAUNCH,
        Ok("v22.12.0".into()),
        true,
        true,
        &info,
    );
    assert!(report.last_run.is_some_and(|s| s.contains("online")));
}

#[test]
fn node_version_threshold_matches_launcher() {
    assert!(node_is_supported("v22.12.0"));
    assert!(node_is_supported("23.0.1"));
    assert!(!node_is_supported("v22.11.0"));
    assert!(!node_is_supported("garbage"));
}

#[test]
fn shutdown_all_tracks_live_sessions() {
    let before = shutdown_all();
    let service = CommanderService::default();
    let during = shutdown_all();
    assert!(during > before);
    let report = service.verify();
    assert!(report.pinned_version.is_some());
    assert!(report.pairing_redacted);
    drop(service);
    assert!(shutdown_all() < during);
}
