//! PC 端远程访问链接（ZCode / Antigravity）离线探测、白名单校验与变更指纹。
//!
//! 只读取本机已落盘的配置文件与状态文件，不解密凭据、不触碰 Cookie/Token，
//! 也不把完整 URL、deviceSid、deviceMid、installation_uuid 或邮箱写入日志。

use std::path::{Path, PathBuf};

use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MAX_REMOTE_URL_CHARS: usize = 1024;
pub const MAX_REMOTE_LINKS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteLinkKind {
    Zcode,
    Antigravity,
}

impl RemoteLinkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Zcode => "zcode",
            Self::Antigravity => "antigravity",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteLinkEntry {
    pub id: String,
    pub kind: RemoteLinkKind,
    pub label: String,
    pub host: String,
    pub url: String,
    pub enabled: bool,
    #[serde(default)]
    pub account_hint: String,
    pub updated_at: i64,
}

/// 可注入的探测路径，测试不依赖真实用户目录。
#[derive(Debug, Clone, Default)]
pub struct ProbePaths {
    pub user_profile: Option<PathBuf>,
    pub app_data: Option<PathBuf>,
    pub computer_name: Option<String>,
}

impl ProbePaths {
    pub fn from_env() -> Self {
        let user_profile = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from);
        let app_data = std::env::var_os("APPDATA").map(PathBuf::from);
        let computer_name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            user_profile,
            app_data,
            computer_name,
        }
    }
}

/// 探测当前本机已配置的 ZCode 与 Antigravity 远程访问链接。
pub fn probe_local(now: i64) -> Vec<RemoteLinkEntry> {
    probe_with_paths(&ProbePaths::from_env(), now)
}

pub fn probe_with_paths(paths: &ProbePaths, now: i64) -> Vec<RemoteLinkEntry> {
    let mut out = Vec::new();
    if let Some(entry) = probe_zcode(paths, now) {
        out.push(entry);
    }
    if let Some(entry) = probe_antigravity(paths, now) {
        out.push(entry);
    }
    out
}

/// 对探测结果的稳定内容（不含随轮询变化的 `updated_at`）计算 SHA-256 指纹，用于变更检测。
pub fn links_fingerprint(entries: &[RemoteLinkEntry]) -> String {
    let mut sorted: Vec<&RemoteLinkEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| (a.kind, &a.id).cmp(&(b.kind, &b.id)));
    let mut hasher = Sha256::new();
    for item in sorted {
        hasher.update(item.id.as_bytes());
        hasher.update(b"\x1f");
        hasher.update(item.kind.as_str().as_bytes());
        hasher.update(b"\x1f");
        hasher.update(item.host.as_bytes());
        hasher.update(b"\x1f");
        hasher.update(item.url.as_bytes());
        hasher.update(b"\x1f");
        hasher.update(if item.enabled { b"1" } else { b"0" });
        hasher.update(b"\x1f");
        hasher.update(item.account_hint.as_bytes());
        hasher.update(b"\x1e");
    }
    hex_lower(&hasher.finalize())
}

/// 脱敏 URL 指纹（前 8 位十六进制），供日志与诊断使用，绝不输出原始 URL。
pub fn url_short_hash(url: &str) -> String {
    let digest = Sha256::digest(url.as_bytes());
    hex_lower(&digest[..4])
}

/// 界面与载荷预览用的脱敏摘要（仅保留域名 + 短哈希，绝不暴露 sid/mid 或明文邮箱）。
pub fn display_summary(url: &str) -> String {
    let host = Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| "remote".into());
    format!("{host} · #{}", url_short_hash(url))
}

/// 脱敏邮箱提示（如 `se***@gmail.com`），异常输入返回空字符串。
pub fn mask_email(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some((local, domain)) = trimmed.split_once('@') else {
        return String::new();
    };
    if local.is_empty() || domain.is_empty() || domain.contains('@') || trimmed.chars().any(char::is_whitespace) {
        return String::new();
    }
    let prefix: String = local.chars().take(2).collect();
    let masked = format!("{prefix}***@{domain}");
    masked.chars().take(64).collect()
}

/// 严格校验远程访问 URL：仅放行 HTTPS 与各工具官方白名单域名。
pub fn validate_remote_url(kind: RemoteLinkKind, raw: &str) -> Result<(), String> {
    if raw.is_empty() || raw.chars().count() > MAX_REMOTE_URL_CHARS {
        return Err("远程链接长度不合法".into());
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("远程链接包含非法空白或控制字符".into());
    }
    let parsed = Url::parse(raw).map_err(|_| "远程链接不是有效的 URL".to_string())?;
    if parsed.scheme() != "https" {
        return Err("远程链接必须使用 https".into());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("远程链接不得包含内嵌凭据".into());
    }
    let host = parsed
        .host_str()
        .map(|h| h.to_ascii_lowercase())
        .ok_or_else(|| "远程链接缺少主机名".to_string())?;
    match kind {
        RemoteLinkKind::Zcode => {
            if host != "zcode.z.ai" {
                return Err("ZCode 远程链接域名不在白名单内".into());
            }
            if !parsed.path().starts_with("/remote") {
                return Err("ZCode 远程链接路径不合法".into());
            }
            Ok(())
        }
        RemoteLinkKind::Antigravity => {
            if host == "antigravity.google.com" {
                let p = parsed.path();
                if p == "/" || p.starts_with("/r/") {
                    return Ok(());
                }
                return Err("Antigravity 远程链接路径不合法".into());
            }
            if host == "accounts.google.com" && parsed.path() == "/AccountChooser" {
                let cont = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "continue")
                    .map(|(_, v)| v.into_owned())
                    .ok_or_else(|| "AccountChooser 链接缺少 continue 参数".to_string())?;
                return validate_remote_url(RemoteLinkKind::Antigravity, &cont).and_then(|_| {
                    let inner = Url::parse(&cont).map_err(|_| "continue 不是有效 URL".to_string())?;
                    if inner.host_str().map(|h| h.to_ascii_lowercase()).as_deref()
                        != Some("antigravity.google.com")
                    {
                        return Err("AccountChooser 的 continue 必须指向 antigravity.google.com".into());
                    }
                    Ok(())
                });
            }
            Err("Antigravity 远程链接域名不在白名单内".into())
        }
    }
}

fn probe_zcode(paths: &ProbePaths, now: i64) -> Option<RemoteLinkEntry> {
    let home = paths.user_profile.as_ref()?;
    let v2 = home.join(".zcode").join("v2");
    let setting_path = v2.join("setting.json");
    let setting_text = std::fs::read_to_string(&setting_path).ok()?;
    let setting: serde_json::Value = serde_json::from_str(&setting_text).ok()?;
    let relay = setting.get("webRemoteControlRelayV2Device")?.as_object()?;

    let sid = relay.get("deviceSid")?.as_str()?.trim();
    if !valid_id_token(sid, 6, 128) {
        return None;
    }
    let origin = relay
        .get("endpointOrigin")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().trim_end_matches('/'))
        .filter(|s| !s.is_empty())
        .unwrap_or("https://zcode.z.ai");

    let mid = read_zcode_device_mid(&v2)?;
    let host = clean_host(paths.computer_name.as_deref().unwrap_or("PC"));
    let version = latest_zcode_version(&v2.join("runtime").join("provider").join("windows-x86_64"));

    let mut url = format!(
        "{origin}/remote/v4?sid={}&mid={}&name={}",
        percent_encode(sid),
        percent_encode(&mid),
        percent_encode(&host),
    );
    if let Some(ver) = version {
        url.push_str("&app_version=");
        url.push_str(&percent_encode(&ver));
    }
    if validate_remote_url(RemoteLinkKind::Zcode, &url).is_err() {
        return None;
    }

    let updated_at = file_mtime_secs(&setting_path).unwrap_or(now).max(1);
    Some(RemoteLinkEntry {
        id: "zcode".into(),
        kind: RemoteLinkKind::Zcode,
        label: "ZCode".into(),
        host,
        url,
        enabled: true,
        account_hint: String::new(),
        updated_at,
    })
}

fn read_zcode_device_mid(v2: &Path) -> Option<String> {
    for file in ["telemetry-state.json", "onboarding-record.json"] {
        let Ok(text) = std::fs::read_to_string(v2.join(file)) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if let Some(mid) = val.get("deviceMid").and_then(|v| v.as_str()).map(str::trim) {
            if valid_id_token(mid, 8, 128) {
                return Some(mid.to_string());
            }
        }
    }
    None
}

fn latest_zcode_version(provider_dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(provider_dir).ok()?;
    let mut best: Option<((u64, u64, u64), String)> = None;
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if let Some(ver) = parse_semver_triple(&name) {
            if best.as_ref().is_none_or(|(b, _)| ver > *b) {
                best = Some((ver, name));
            }
        }
    }
    best.map(|(_, s)| s)
}

fn parse_semver_triple(raw: &str) -> Option<(u64, u64, u64)> {
    let mut parts = raw.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn probe_antigravity(paths: &ProbePaths, now: i64) -> Option<RemoteLinkEntry> {
    let home = paths.user_profile.as_ref()?;
    let state_path = home.join(".gemini").join("antigravity").join("antigravity_state.pbtxt");
    let state_text = std::fs::read_to_string(&state_path).ok()?;
    let uuid = parse_pbtxt_string(&state_text, "installation_uuid")?;
    if !valid_id_token(&uuid, 8, 128) {
        return None;
    }

    let cfg_path = home.join(".gemini").join("config").join("config.json");
    let (enabled, cfg_host) = read_antigravity_config(&cfg_path);
    let host = clean_host(
        cfg_host
            .as_deref()
            .or(paths.computer_name.as_deref())
            .unwrap_or("PC"),
    );

    let storage_path = paths
        .app_data
        .as_ref()
        .map(|d| d.join("Antigravity").join("app_storage.json"));
    let email = storage_path
        .as_deref()
        .and_then(read_antigravity_email);

    let target = format!("https://antigravity.google.com/r/{uuid}-v2");
    let (url, account_hint) = match email {
        Some(mail) => {
            let chooser = format!(
                "https://accounts.google.com/AccountChooser?Email={}&continue={}",
                percent_encode(&mail),
                percent_encode(&target),
            );
            (chooser, mask_email(&mail))
        }
        None => (target, String::new()),
    };
    if validate_remote_url(RemoteLinkKind::Antigravity, &url).is_err() {
        return None;
    }

    let updated_at = [
        file_mtime_secs(&state_path),
        file_mtime_secs(&cfg_path),
        storage_path.as_deref().and_then(file_mtime_secs),
    ]
    .into_iter()
    .flatten()
    .max()
    .unwrap_or(now)
    .max(1);

    Some(RemoteLinkEntry {
        id: "antigravity".into(),
        kind: RemoteLinkKind::Antigravity,
        label: "Antigravity".into(),
        host,
        url,
        enabled,
        account_hint,
        updated_at,
    })
}

fn read_antigravity_config(path: &Path) -> (bool, Option<String>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (false, None);
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
        return (false, None);
    };
    let Some(us) = val.get("userSettings").and_then(|v| v.as_object()) else {
        return (false, None);
    };
    let enabled = us
        .get("remoteControlEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let host = us
        .get("remoteControlHostname")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    (enabled, host)
}

fn read_antigravity_email(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&text).ok()?;
    let email = val
        .get("agy.onboarding.lastLoginUsername")
        .and_then(|v| v.as_str())?
        .trim();
    if email.is_empty()
        || email.len() > 254
        || email.chars().any(char::is_whitespace)
        || !email.contains('@')
    {
        return None;
    }
    Some(email.to_string())
}

fn parse_pbtxt_string(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix(key) else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        let rest = rest.trim();
        if let Some(inner) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            return Some(inner.to_string());
        }
    }
    None
}

fn valid_id_token(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn clean_host(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(40)
        .collect();
    if cleaned.is_empty() {
        "PC".into()
    } else {
        cleaned
    }
}

fn file_mtime_secs(path: &Path) -> Option<i64> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?;
    let dur = mtime.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(dur.as_secs()).ok()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gt-remote-links-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn probes_zcode_and_antigravity_and_detects_changes() {
        let root = temp_dir("happy");
        let home = root.join("home");
        let appdata = root.join("appdata");

        // ZCode 合成目录
        let zc = home.join(".zcode").join("v2");
        std::fs::create_dir_all(zc.join("runtime/provider/windows-x86_64/4.0.0")).unwrap();
        std::fs::create_dir_all(zc.join("runtime/provider/windows-x86_64/4.1.2")).unwrap();
        std::fs::write(
            zc.join("setting.json"),
            r#"{"webRemoteControlRelayV2Device":{"deviceSid":"d_sampleSid1234567890ab","userId":"12345","endpointOrigin":"https://zcode.z.ai"}}"#,
        )
        .unwrap();
        std::fs::write(
            zc.join("telemetry-state.json"),
            r#"{"deviceMid":"11111111-2222-3333-4444-555555555555"}"#,
        )
        .unwrap();

        // Antigravity 合成目录
        let ag_state = home.join(".gemini").join("antigravity");
        let ag_cfg = home.join(".gemini").join("config");
        let ag_app = appdata.join("Antigravity");
        std::fs::create_dir_all(&ag_state).unwrap();
        std::fs::create_dir_all(&ag_cfg).unwrap();
        std::fs::create_dir_all(&ag_app).unwrap();
        std::fs::write(
            ag_state.join("antigravity_state.pbtxt"),
            "installation_uuid:  \"aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee\"\n",
        )
        .unwrap();
        std::fs::write(
            ag_cfg.join("config.json"),
            r#"{"userSettings":{"remoteControlEnabled":true,"remoteControlHostname":"测试PC"}}"#,
        )
        .unwrap();
        std::fs::write(
            ag_app.join("app_storage.json"),
            r#"{"agy.onboarding.lastLoginUsername":"alice@example.com"}"#,
        )
        .unwrap();

        let paths = ProbePaths {
            user_profile: Some(home.clone()),
            app_data: Some(appdata.clone()),
            computer_name: Some("测试PC".into()),
        };

        let entries = probe_with_paths(&paths, 1_796_560_000);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].kind, RemoteLinkKind::Zcode);
        assert_eq!(
            entries[0].url,
            "https://zcode.z.ai/remote/v4?sid=d_sampleSid1234567890ab&mid=11111111-2222-3333-4444-555555555555&name=%E6%B5%8B%E8%AF%95PC&app_version=4.1.2"
        );
        assert_eq!(entries[1].kind, RemoteLinkKind::Antigravity);
        assert!(entries[1].enabled);
        assert_eq!(entries[1].account_hint, "al***@example.com");
        assert_eq!(
            entries[1].url,
            "https://accounts.google.com/AccountChooser?Email=alice%40example.com&continue=https%3A%2F%2Fantigravity.google.com%2Fr%2Faaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee-v2"
        );

        let fp1 = links_fingerprint(&entries);

        // 模拟切换账号后邮箱变更 → 指纹必须变化
        std::fs::write(
            ag_app.join("app_storage.json"),
            r#"{"agy.onboarding.lastLoginUsername":"bob@example.com"}"#,
        )
        .unwrap();
        let entries2 = probe_with_paths(&paths, 1_796_560_100);
        let fp2 = links_fingerprint(&entries2);
        assert_ne!(fp1, fp2);
        assert!(entries2[1].url.contains("Email=bob%40example.com"));

        // 模拟 ZCode 重新注册 sid 变更 → 指纹必须变化
        std::fs::write(
            zc.join("setting.json"),
            r#"{"webRemoteControlRelayV2Device":{"deviceSid":"d_rotatedSid9876543210","endpointOrigin":"https://zcode.z.ai"}}"#,
        )
        .unwrap();
        let entries3 = probe_with_paths(&paths, 1_796_560_200);
        assert_ne!(fp2, links_fingerprint(&entries3));
        assert!(entries3[0].url.contains("sid=d_rotatedSid9876543210"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_invalid_or_untrusted_remote_urls() {
        assert!(validate_remote_url(
            RemoteLinkKind::Zcode,
            "https://zcode.z.ai/remote/v4?sid=abc"
        )
        .is_ok());
        assert!(validate_remote_url(
            RemoteLinkKind::Zcode,
            "http://zcode.z.ai/remote/v4?sid=abc"
        )
        .is_err());
        assert!(validate_remote_url(
            RemoteLinkKind::Zcode,
            "https://evil.example/remote/v4?sid=abc"
        )
        .is_err());
        assert!(validate_remote_url(
            RemoteLinkKind::Antigravity,
            "https://accounts.google.com/AccountChooser?Email=a%40b.com&continue=https%3A%2F%2Fevil.example%2Fr%2F1"
        )
        .is_err());
        assert!(validate_remote_url(
            RemoteLinkKind::Antigravity,
            "https://antigravity.google.com/r/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee-v2"
        )
        .is_ok());
        assert!(validate_remote_url(
            RemoteLinkKind::Antigravity,
            "javascript:alert(1)"
        )
        .is_err());
    }

    #[test]
    fn antigravity_without_email_falls_back_to_direct_url_and_respects_disabled_flag() {
        let root = temp_dir("fallback");
        let home = root.join("home");
        let ag_state = home.join(".gemini").join("antigravity");
        std::fs::create_dir_all(&ag_state).unwrap();
        std::fs::write(
            ag_state.join("antigravity_state.pbtxt"),
            "installation_uuid: \"12345678-1234-1234-1234-1234567890ab\"\n",
        )
        .unwrap();
        let entries = probe_with_paths(
            &ProbePaths {
                user_profile: Some(home),
                app_data: Some(root.join("missing")),
                computer_name: Some("DEV-BOX".into()),
            },
            100,
        );
        assert_eq!(entries.len(), 1);
        assert!(!entries[0].enabled);
        assert!(entries[0].account_hint.is_empty());
        assert_eq!(
            entries[0].url,
            "https://antigravity.google.com/r/12345678-1234-1234-1234-1234567890ab-v2"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
