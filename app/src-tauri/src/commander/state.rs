use serde::{Serialize, Serializer};

const PAIRING_CODE_LINES: u8 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Phase {
    #[default]
    Stopped,
    Starting,
    Preparing,
    Connecting,
    Pairing,
    Online,
    Reconnecting,
    NeedsNode,
    Failed,
}

#[derive(Default, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Info {
    pub(super) active: bool,
    pub(super) elapsed: u64,
    phase: Phase,
    status: String,
    logs: Vec<String>,
    #[serde(
        rename = "hasVerificationUrl",
        serialize_with = "serialize_url_presence"
    )]
    verify: Option<String>,
    code: Option<String>,
    #[serde(skip)]
    pairing_code_lines: u8,
}

impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Phase::Stopped => "stopped",
            Phase::Starting => "starting",
            Phase::Preparing => "preparing",
            Phase::Connecting => "connecting",
            Phase::Pairing => "pairing",
            Phase::Online => "online",
            Phase::Reconnecting => "reconnecting",
            Phase::NeedsNode => "needsNode",
            Phase::Failed => "failed",
        }
    }
}

fn serialize_url_presence<S: Serializer>(url: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_bool(url.is_some())
}

fn without_timestamp(line: &str) -> &str {
    let line = line.trim_end();
    let timestamped = line.trim_start();
    match timestamped.as_bytes() {
        [b'[', h1, h2, b':', m1, m2, b':', s1, s2, b']', b' ', ..]
            if [h1, h2, m1, m2, s1, s2].iter().all(|b| b.is_ascii_digit()) =>
        {
            &timestamped[11..]
        }
        _ => line,
    }
}

impl Info {
    pub(super) fn runtime_phase(&self) -> &'static str {
        self.phase.as_str()
    }

    pub(super) fn phase(&self) -> Phase {
        self.phase
    }

    pub(super) fn mark(&mut self, phase: Phase, message: &str) {
        self.code = None;
        self.verify = None;
        self.pairing_code_lines = 0;
        self.phase = phase;
        self.status = message.into();
        self.record(message);
    }

    fn record(&mut self, message: &str) {
        if self.logs.last().is_some_and(|last| last == message) {
            return;
        }
        if self.logs.len() == 40 {
            self.logs.remove(0);
        }
        self.logs.push(message.into());
    }

    pub(super) fn exited(&mut self, exit: impl std::fmt::Display) {
        self.active = false;
        if !matches!(self.phase, Phase::NeedsNode | Phase::Failed) {
            self.mark(Phase::Failed, &format!("代理已退出（{exit}）。请重试。"));
        }
    }

    pub(super) fn verification_url(&self) -> Option<&str> {
        if self.active && self.phase == Phase::Pairing && self.code.is_some() {
            return self.verify.as_deref();
        }
        None
    }

    pub(super) fn observe_line(&mut self, raw: &str) {
        use Phase::*;
        let payload = without_timestamp(raw);
        let line = payload.trim_start();
        if line.is_empty() || matches!(self.phase, NeedsNode | Failed) {
            return;
        }
        let expecting_code = self.pairing_code_lines > 0;
        self.pairing_code_lines = self.pairing_code_lines.saturating_sub(1);

        // Accept only known console messages from the pinned version. Tool output and account metadata stay out of the UI.
        match line {
            "DC_PREPARING" => self.mark(Preparing, "正在安装代理依赖"),
            "DC_NODE_TOO_OLD" | "DC_NPM_MISSING" => {
                self.mark(NeedsNode, "需要 Node.js 22.12 或更新版本（含 npm）")
            }
            "DC_PREPARE_TIMEOUT" => self.mark(Failed, "下载代理依赖超时。检查网络后重试。"),
            "DC_NPM_FAILED" => {
                self.mark(Failed, "无法准备代理依赖。检查 Node.js、npm 和网络后重试。")
            }
            "🚀 Starting MCP Device..." => self.mark(Connecting, "正在连接 Desktop Commander"),
            "1. Verify this device in your browser:" => self.mark(Pairing, "等待设备验证"),
            "2. Make sure the code matches:" if self.phase == Pairing && self.code.is_none() => {
                self.pairing_code_lines = PAIRING_CODE_LINES;
            }
            "✅ Device verified" => self.mark(Connecting, "设备已验证，正在连接"),
            "✅ Device ready:" | "✅ Desktop Commander Remote is connected" => {
                self.mark(Online, "设备已在线")
            }
            "⚠️  Remote session expired and could not be renewed." => {
                self.mark(Failed, "设备会话已过期。请停止代理后重新启动。");
            }
            "🔌 Device marked as offline" if self.phase == Online => {
                self.mark(Reconnecting, "连接中断，正在重连");
            }
            "🔌 Device marked as online" if self.phase == Reconnecting => {
                self.mark(Online, "设备已在线");
            }
            line if line.starts_with("✅ Device ready (device ") => {
                self.mark(Online, "设备已在线")
            }
            line if line.starts_with("❌ Channel error:")
                || line.starts_with("⏱️ Channel subscription timed out")
                || line.starts_with("⚠️ Channel closed —")
                || line.starts_with("- Retrying in the background;") =>
            {
                self.mark(Reconnecting, "连接中断，正在重连")
            }
            line if line.starts_with("- ❌ Device startup failed:") => {
                let message = if self.phase == Pairing
                    || line.contains("Authorization timeout")
                    || line.ends_with("expired_token")
                {
                    "设备验证未完成。重试可获取新的配对码。"
                } else {
                    "无法连接 Desktop Commander。检查网络后重试。"
                };
                self.mark(Failed, message);
            }
            line if self.phase == Pairing
                && line.starts_with("https://mcp.desktopcommander.app/")
                && line.bytes().all(|b| b.is_ascii_graphic()) =>
            {
                self.verify = Some(line.into())
            }
            line if line.starts_with("Code expires in ") => self.pairing_code_lines = 0,
            // The pinned CLI indents its code under the pairing prompt. A one-word
            // stderr message in the merged pipe can otherwise look like a code.
            line if expecting_code
                && payload.starts_with("      ")
                && (4..=16).contains(&line.len())
                && line.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
            {
                self.code = Some(line.into());
                self.pairing_code_lines = 0;
            }
            line => {
                if let Some(code) = line.strip_prefix("npm error code ").filter(|code| {
                    (1..=32).contains(&code.len())
                        && code.bytes().all(|b| b.is_ascii_alphanumeric())
                }) {
                    self.record(&format!("npm 错误：{code}"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamped_pairing_is_actionable_and_cleared_on_authorization() {
        let mut info = Info::default();
        info.active = true;
        info.observe_line("[09:30:11]    1. Verify this device in your browser:");
        info.observe_line("[09:30:11]    https://mcp.desktopcommander.app.example/pair");
        assert!(info.verify.is_none());
        for line in [
            "[09:30:11]    https://mcp.desktopcommander.app/pair?code=AB12-CD34",
            "[09:30:11]    2. Make sure the code matches:",
            "[09:30:11] connection check still running",
            "[09:30:11] Warning",
            "[09:30:11]       AB12-CD34",
        ] {
            info.observe_line(line);
        }
        assert_eq!(info.phase, Phase::Pairing);
        assert_eq!(
            info.verification_url(),
            Some("https://mcp.desktopcommander.app/pair?code=AB12-CD34")
        );
        let snapshot = serde_json::to_value(&info).unwrap();
        assert_eq!(snapshot["code"], "AB12-CD34");
        assert_eq!(snapshot["hasVerificationUrl"], true);
        assert!(!snapshot.to_string().contains("https://"));
        assert!(!snapshot["logs"].to_string().contains("AB12-CD34"));
        info.observe_line("[09:30:26] ✅ Device verified");
        assert_eq!(info.phase, Phase::Connecting);
        assert!(info.verification_url().is_none() && info.code.is_none());
    }

    #[test]
    fn pairing_code_window_closes_at_the_footer_or_line_limit() {
        let mut info = Info::default();
        info.observe_line("1. Verify this device in your browser:");
        info.observe_line("https://mcp.desktopcommander.app/pair");
        info.observe_line("2. Make sure the code matches:");
        for _ in 0..PAIRING_CODE_LINES {
            info.observe_line("unrelated diagnostic line");
        }
        info.observe_line("      AB12-CD34");
        assert!(info.code.is_none());
        info.observe_line("2. Make sure the code matches:");
        info.observe_line("   Code expires in 10 minutes.");
        info.observe_line("      AB12-CD34");
        assert!(info.code.is_none());
    }

    #[test]
    fn readiness_recovery_ignores_unrelated_offline_output() {
        let mut info = Info::default();
        info.observe_line("[09:30:00] ✅ Device ready (device fixture)");
        info.observe_line("[09:30:01] Notes about an offline build");
        assert_eq!(info.phase, Phase::Online);
        info.observe_line("[09:30:02] ⚠️ Channel closed — fixture");
        assert_eq!(info.phase, Phase::Reconnecting);
        info.observe_line("[09:30:03] ✅ Device ready (device fixture)");
        assert_eq!(info.phase, Phase::Online);
        info.observe_line("[09:30:04] 🔌 Device marked as offline");
        assert_eq!(info.phase, Phase::Reconnecting);
        info.observe_line("[09:30:05] 🔌 Device marked as online");
        assert_eq!(info.phase, Phase::Online);
    }

    #[test]
    fn exit_preserves_the_failure_and_clears_pairing() {
        let mut info = Info::default();
        info.observe_line("DC_PREPARING");
        info.observe_line("DC_PREPARE_TIMEOUT");
        info.exited("1");
        assert_eq!(info.phase, Phase::Failed);
        assert!(info.status.contains("下载代理依赖超时"));
        let mut info = Info::default();
        for line in [
            "1. Verify this device in your browser:",
            "https://mcp.desktopcommander.app/pair",
            "2. Make sure the code matches:",
            "      AB12-CD34",
            "- ❌ Device startup failed: Authorization timeout - user did not authorize within the time limit",
        ] {
            info.observe_line(line);
        }
        info.exited("1");
        assert_eq!(info.phase, Phase::Failed);
        assert!(info.status.contains("新的配对码"));
        assert!(info.code.is_none() && info.verify.is_none());
    }
}
