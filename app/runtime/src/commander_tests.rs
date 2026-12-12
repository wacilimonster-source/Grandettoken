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

#[test]
fn startup_failure_classification_and_redaction() {
    use crate::commander_policy::{classify_startup_failure, final_failure_message, StartupFailureKind};

    assert_eq!(
        classify_startup_failure("- ❌ Device startup failed: fetch failed", false),
        StartupFailureKind::NetworkTransient("fetch failed")
    );
    assert_eq!(
        classify_startup_failure(
            "- ❌ Device startup failed: Failed to register device: TypeError: terminated",
            false
        ),
        StartupFailureKind::NetworkTransient("connection terminated")
    );
    assert_eq!(
        classify_startup_failure("- ❌ Device startup failed: Authorization timeout", false),
        StartupFailureKind::PairingTimeout
    );
    assert_eq!(
        classify_startup_failure("- ❌ Device startup failed: fetch failed", true),
        StartupFailureKind::PairingTimeout
    );
    assert_eq!(
        classify_startup_failure("- ❌ Device startup failed: invalid license", false),
        StartupFailureKind::Other
    );
    let exhausted = final_failure_message(StartupFailureKind::NetworkTransient("fetch failed"), 3);
    assert!(exhausted.contains("3 次") && exhausted.contains("fetch failed"));

    // 坏样本：原始行夹带 JWT 与配对码，绝不能泄露到 status 或 logs。
    let mut info = Info { active: true, can_retry: false, ..Default::default() };
    info.observe_line(
        "- ❌ Device startup failed: fetch failed token=eyJhbGciOiJIUzI1NiJ9.payload.sig code=AB12-CD34",
    );
    let snap = info.snapshot();
    assert_eq!(snap.phase, "failed");
    assert!(snap.status.contains("fetch failed"));
    assert!(!snap.status.contains("eyJhbGci") && !snap.status.contains("AB12-CD34"));
    assert!(!snap.logs.iter().any(|l| l.contains("eyJhbGci") || l.contains("AB12-CD34")));
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() { return true; }
        std::thread::sleep(Duration::from_millis(20));
    }
    pred()
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("gt-cmd-{tag}-{}-{nanos}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[test]
fn transient_startup_failure_retries_and_comes_online() {
    if find_node_exe().is_none() { return; }
    let dir = temp_test_dir("retry-ok");
    let script = r#"
const fs = require("node:fs");
process.stdin.once("data", () => {
  process.stdin.destroy();
  const n = (fs.existsSync("count.txt") ? Number(fs.readFileSync("count.txt", "utf8")) : 0) + 1;
  fs.writeFileSync("count.txt", String(n));
  if (n === 1) {
    console.log("[23:52:35]  - ❌ Device startup failed: fetch failed");
    process.exit(1);
  }
  console.log("[23:52:40] ✅ Desktop Commander Remote is connected");
  setInterval(() => {}, 10000);
});
"#;
    let svc = CommanderService::with_spec(LaunchSpec {
        script: script.into(),
        cwd: Some(dir.clone()),
        retry_backoff: vec![Duration::from_millis(30), Duration::from_millis(30)],
    });
    assert!(svc.start().is_ok());
    let online = wait_until(Duration::from_secs(5), || svc.status().phase == "online");
    let snap = svc.status();
    svc.stop();
    let count = std::fs::read_to_string(dir.join("count.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(online, "expected online after retry, got: {snap:?}");
    assert_eq!(count.trim(), "2");
}

#[test]
fn transient_startup_failure_stops_after_max_retries() {
    if find_node_exe().is_none() { return; }
    let dir = temp_test_dir("retry-exhaust");
    let script = r#"
const fs = require("node:fs");
process.stdin.once("data", () => {
  process.stdin.destroy();
  const n = (fs.existsSync("count.txt") ? Number(fs.readFileSync("count.txt", "utf8")) : 0) + 1;
  fs.writeFileSync("count.txt", String(n));
  console.log("[00:02:08]  - ❌ Device startup failed: Failed to register device: TypeError: terminated");
  process.exit(1);
});
"#;
    let svc = CommanderService::with_spec(LaunchSpec {
        script: script.into(),
        cwd: Some(dir.clone()),
        retry_backoff: vec![Duration::from_millis(20), Duration::from_millis(20)],
    });
    assert!(svc.start().is_ok());
    let failed = wait_until(Duration::from_secs(5), || {
        let s = svc.status();
        s.phase == "failed" && !s.active
    });
    let snap = svc.status();
    svc.stop();
    let count = std::fs::read_to_string(dir.join("count.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failed, "expected failed after max retries, got: {snap:?}");
    assert_eq!(count.trim(), "3", "首启 1 次 + 自动重试 2 次");
    assert!(snap.status.contains("connection terminated"), "status: {}", snap.status);
    assert!(snap.status.contains("2 次"), "status: {}", snap.status);
}

#[test]
fn non_retryable_failure_does_not_retry() {
    if find_node_exe().is_none() { return; }
    let dir = temp_test_dir("no-retry");
    let script = r#"
const fs = require("node:fs");
process.stdin.once("data", () => {
  process.stdin.destroy();
  const n = (fs.existsSync("count.txt") ? Number(fs.readFileSync("count.txt", "utf8")) : 0) + 1;
  fs.writeFileSync("count.txt", String(n));
  console.log("[00:02:08]  - ❌ Device startup failed: Authorization timeout");
  process.exit(1);
});
"#;
    let svc = CommanderService::with_spec(LaunchSpec {
        script: script.into(),
        cwd: Some(dir.clone()),
        retry_backoff: vec![Duration::from_millis(20)],
    });
    assert!(svc.start().is_ok());
    let failed = wait_until(Duration::from_secs(5), || {
        let s = svc.status();
        s.phase == "failed" && !s.active
    });
    std::thread::sleep(Duration::from_millis(80));
    let count = std::fs::read_to_string(dir.join("count.txt")).unwrap_or_default();
    svc.stop();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failed);
    assert_eq!(count.trim(), "1");
}

#[test]
fn stop_cancels_pending_retry_backoff() {
    if find_node_exe().is_none() { return; }
    let dir = temp_test_dir("cancel-retry");
    let script = r#"
const fs = require("node:fs");
process.stdin.once("data", () => {
  process.stdin.destroy();
  const n = (fs.existsSync("count.txt") ? Number(fs.readFileSync("count.txt", "utf8")) : 0) + 1;
  fs.writeFileSync("count.txt", String(n));
  console.log("[23:52:35]  - ❌ Device startup failed: fetch failed");
  process.exit(1);
});
"#;
    let svc = CommanderService::with_spec(LaunchSpec {
        script: script.into(),
        cwd: Some(dir.clone()),
        retry_backoff: vec![Duration::from_secs(10)],
    });
    assert!(svc.start().is_ok());
    let waiting = wait_until(Duration::from_secs(5), || {
        let s = svc.status();
        s.phase == "reconnecting" && s.status.contains("自动重试")
    });
    assert!(waiting, "expected reconnecting backoff, got: {:?}", svc.status());
    svc.stop();
    let snap = svc.status();
    assert_eq!(snap.phase, "stopped");
    assert!(!snap.active);
    std::thread::sleep(Duration::from_millis(120));
    let count = std::fs::read_to_string(dir.join("count.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(count.trim(), "1");
}
