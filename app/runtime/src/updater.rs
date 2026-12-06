//! 纯 Rust 自研更新器：兼容既有 GitHub Releases `latest.json` 与 minisign 公钥签名。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use futures::StreamExt;
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use tokenscope_core::fetch::now_ts;

use crate::maintenance::{Exclusive, Reservation};
use crate::{lock_rw, AppRuntime, RuntimeEvent};

pub const UPDATE_CHECK_INTERVAL_SEC: i64 = 24 * 60 * 60;
/// 安装包上限 200 MB：`Content-Length` 不可信，流式累计超过也必须立即失败。
pub const MAX_UPDATE_BYTES: u64 = 200 * 1024 * 1024;
pub const LATEST_JSON_URL: &str =
    "https://github.com/wacilimonster-source/Grandettoken/releases/latest/download/latest.json";
/// 与 `tauri.conf.json` 保持同一把公钥（base64 编码的 minisign 公钥文本）。
pub const UPDATER_PUBKEY_B64: &str =
    "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEUyMkYyQzQ1MzczQTUxQUQKUldTdFVUbzNSU3d2NGdkd2JoM0VYUFhsK2hURmVidm01djZZbWd6M21jREtnYVFKR1ZJVWxOZkEK";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub current: String,
    pub available: bool,
    pub version: String,
    pub notes: String,
    pub date: Option<String>,
    pub checked_now: bool,
    pub error: Option<String>,
    pub download_url: Option<String>,
    pub signature: Option<String>,
}

impl UpdateState {
    pub fn idle(current: &str) -> Self {
        Self {
            current: current.into(),
            available: false,
            version: String::new(),
            notes: String::new(),
            date: None,
            checked_now: false,
            error: None,
            download_url: None,
            signature: None,
        }
    }
}

#[derive(Debug, Deserialize)]
struct LatestManifest {
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    pub_date: Option<String>,
    #[serde(default)]
    platforms: HashMap<String, PlatformAsset>,
}

#[derive(Debug, Deserialize)]
struct PlatformAsset {
    signature: String,
    url: String,
}

fn update_too_large() -> String {
    format!(
        "安装包体积超出上限（{} MB），已拒绝下载",
        MAX_UPDATE_BYTES / 1024 / 1024
    )
}

fn checked_update_size(current: usize, chunk: usize) -> Result<usize, String> {
    let next = current.checked_add(chunk).ok_or_else(update_too_large)?;
    if next as u64 > MAX_UPDATE_BYTES {
        return Err(update_too_large());
    }
    Ok(next)
}

pub fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let s = v.trim().trim_start_matches('v');
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    if let Some(p) = pre {
        if p.is_empty()
            || p.contains("..")
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        {
            return None;
        }
    }
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn safe_version_for_filename(version: &str) -> Result<&str, String> {
    let trimmed = version.trim();
    if parse_semver(trimmed).is_none()
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        return Err(format!("非法更新版本号: {trimmed}"));
    }
    Ok(trimmed)
}

pub fn is_newer(remote: &str, current: &str) -> bool {
    match (parse_semver(remote), parse_semver(current)) {
        (Some(r), Some(c)) => r > c,
        _ => false,
    }
}

/// 校验证书与安装包签名（必须通过验签后才允许执行安装）。
pub fn verify_installer_signature(bytes: &[u8], sig_b64: &str) -> Result<(), String> {
    let pk_bytes = base64::engine::general_purpose::STANDARD
        .decode(UPDATER_PUBKEY_B64)
        .map_err(|e| format!("内置公钥解码失败: {e}"))?;
    let pk_str = String::from_utf8(pk_bytes).map_err(|e| format!("内置公钥格式异常: {e}"))?;
    let pk = PublicKey::decode(&pk_str).map_err(|e| format!("公钥解析失败: {e}"))?;

    let sig_decoded = base64::engine::general_purpose::STANDARD
        .decode(sig_b64.trim())
        .map_err(|e| format!("签名解码失败: {e}"))?;
    let sig_str = String::from_utf8(sig_decoded).map_err(|e| format!("签名格式异常: {e}"))?;
    let sig = Signature::decode(&sig_str).map_err(|e| format!("签名解析失败: {e}"))?;

    pk.verify(bytes, &sig, false)
        .map_err(|e| format!("安装包签名校验未通过: {e}"))
}

impl AppRuntime {
    pub async fn check_update(&self, current_version: &str, force: bool) -> UpdateState {
        let (auto, last_check_at, skipped) = {
            let cfg = lock_rw(&self.config);
            (
                cfg.auto_check_update,
                cfg.last_check_at,
                cfg.skipped_version.clone(),
            )
        };
        if !force && !auto {
            return UpdateState::idle(current_version);
        }
        if !force {
            if let Some(last) = last_check_at {
                if now_ts() - last < UPDATE_CHECK_INTERVAL_SEC {
                    return UpdateState::idle(current_version);
                }
            }
        }
        let now = now_ts();
        let resp = match self.fetcher.http.get(LATEST_JSON_URL).send().await {
            Ok(r) => r,
            Err(e) => {
                return UpdateState {
                    checked_now: true,
                    error: Some(format!("检查更新失败: {e}")),
                    ..UpdateState::idle(current_version)
                };
            }
        };
        if !resp.status().is_success() {
            return UpdateState {
                checked_now: true,
                error: Some(format!("检查更新失败: HTTP {}", resp.status().as_u16())),
                ..UpdateState::idle(current_version)
            };
        }
        let manifest = match resp.json::<LatestManifest>().await {
            Ok(m) => m,
            Err(e) => {
                return UpdateState {
                    checked_now: true,
                    error: Some(format!("解析更新清单失败: {e}")),
                    ..UpdateState::idle(current_version)
                };
            }
        };
        // 仅在成功获取并解析清单后记录本次检查时间，避免一次断网导致 24h 内不再自动检查。
        let _ = self
            .save_config_off_main(move |c| c.last_check_at = Some(now))
            .await;
        if !is_newer(&manifest.version, current_version)
            || (!force && skipped.as_deref() == Some(manifest.version.as_str()))
        {
            return UpdateState {
                checked_now: true,
                ..UpdateState::idle(current_version)
            };
        }
        let Some(asset) = manifest.platforms.get("windows-x86_64") else {
            return UpdateState {
                checked_now: true,
                error: Some("更新清单缺少 windows-x86_64 安装包".into()),
                ..UpdateState::idle(current_version)
            };
        };
        UpdateState {
            current: current_version.into(),
            available: true,
            version: manifest.version,
            notes: manifest.notes,
            date: manifest.pub_date,
            checked_now: true,
            error: None,
            download_url: Some(asset.url.clone()),
            signature: Some(asset.signature.clone()),
        }
    }

    pub async fn skip_update_version(&self, version: String) -> Result<(), String> {
        self.save_config_off_main(|c| c.skipped_version = Some(version))
            .await?;
        Ok(())
    }

    pub fn begin_maintenance(self: &Arc<Self>) -> Result<Maintenance, String> {
        Ok(Maintenance {
            runtime: Arc::clone(self),
            reservation: self.maintenance.reserve()?,
        })
    }

    async fn stop_services_for_exit(&self) {
        self.gateway_shutdown().await;
        crate::commander::shutdown_all();
        self.wal_checkpoint_blocking();
    }

    /// 下载并验签安装包（绝不落盘未验签的可执行文件）。
    async fn download_verified_update(
        &self,
        version: &str,
        url: &str,
        sig_b64: &str,
    ) -> Result<PathBuf, String> {
        let resp = self
            .fetcher
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| format!("下载安装包失败: {e}"))?;
        let total = resp.content_length();
        if total.is_some_and(|len| len > MAX_UPDATE_BYTES) {
            return Err(update_too_large());
        }
        // 预分配只参考声明体积，最多 8 MB；真正的上限由流式累计判定。
        let initial = total.unwrap_or(0).min(8 * 1024 * 1024) as usize;
        let mut buf = Vec::with_capacity(initial);
        let mut stream = resp.bytes_stream();
        let mut last_emit = std::time::Instant::now();
        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(|e| format!("读取安装包流失败: {e}"))?;
            checked_update_size(buf.len(), bytes.len())?;
            buf.extend_from_slice(&bytes);
            if last_emit.elapsed() >= std::time::Duration::from_millis(200)
                || total.is_some_and(|t| buf.len() as u64 >= t)
            {
                self.emit(RuntimeEvent::UpdateProgress {
                    received: buf.len() as u64,
                    total,
                });
                last_emit = std::time::Instant::now();
            }
        }
        verify_installer_signature(&buf, sig_b64)?;

        let safe_ver = safe_version_for_filename(version)?;
        let temp_dir = std::env::temp_dir();
        let out = temp_dir.join(format!("Grandettoken_{safe_ver}_x64-setup.exe"));
        if out.parent() != Some(temp_dir.as_path()) {
            return Err("安装包临时路径越界".into());
        }
        std::fs::write(&out, &buf).map_err(|e| format!("写入安装包失败: {e}"))?;
        Ok(out)
    }

    /// 从两端的正式版清单读取可分享的安装包直链（与原版 `download.rs` 同口径）。
    pub async fn download_link(&self, platform: &str) -> Result<String, String> {
        let path = match platform {
            "windows" => "latest/download/latest.json",
            "android" => "download/android-stable/android-latest.json",
            _ => return Err("不支持的下载平台".into()),
        };
        let url = format!("{}/{path}", tokenscope_core::release_links::RELEASES);
        let manifest = self
            .fetcher
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("获取正式版下载链接失败: {e}"))?
            .error_for_status()
            .map_err(|e| format!("正式版下载暂不可用: {e}"))?
            .json::<serde_json::Value>()
            .await
            .map_err(|e| format!("读取下载清单失败: {e}"))?;
        tokenscope_core::release_links::parse_link(platform, manifest)
    }
}

/// 预约后即拒绝新的客户端写入。实际退出之前，许可随操作一起移动。
pub struct Maintenance {
    runtime: Arc<AppRuntime>,
    reservation: Reservation,
}

impl Maintenance {
    async fn quiesce(self) -> Result<Exclusive, String> {
        let permit = self.reservation.drain(Duration::from_secs(15)).await?;
        self.runtime.stop_services_for_exit().await;
        Ok(permit)
    }

    pub async fn prepare_exit(self) -> Result<(), String> {
        self.quiesce().await?.commit_exit();
        Ok(())
    }

    pub async fn prepare_update(
        self,
        version: &str,
        url: &str,
        signature: &str,
    ) -> Result<PreparedUpdate, String> {
        let path = self.runtime.download_verified_update(version, url, signature).await?;
        let permit = self.quiesce().await?;
        Ok(PreparedUpdate { path, permit })
    }
}

pub struct PreparedUpdate {
    path: PathBuf,
    permit: Exclusive,
}

impl PreparedUpdate {
    pub fn launch_with(self, launch: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
        launch(&self.path)?;
        self.permit.commit_exit();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    fn temp_db(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gt-updater-test-{}-{}",
            name,
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("tokenscope.db");
        let _ = std::fs::remove_file(&p);
        p
    }

    fn runtime(name: &str) -> Arc<AppRuntime> {
        let path = temp_db(name);
        match AppRuntime::open(&path) {
            Ok(rt) => rt,
            Err(e) => panic!("打开测试数据库失败: {e}"),
        }
    }

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer("0.4.0", "0.3.89"));
        assert!(is_newer("v0.3.90", "0.3.89"));
        assert!(!is_newer("0.3.89", "0.3.89"));
        assert!(!is_newer("0.3.88", "0.3.89"));
    }

    #[test]
    fn invalid_signature_is_rejected() {
        let err = verify_installer_signature(b"hello", "not-a-valid-sig");
        assert!(err.is_err());
    }

    #[test]
    fn oversized_update_is_rejected_before_and_during_download() {
        assert!(checked_update_size(0, MAX_UPDATE_BYTES as usize + 1).is_err());
        assert!(checked_update_size(usize::MAX, 1).is_err());
        assert_eq!(checked_update_size(1, 2).unwrap(), 3);
        assert!(checked_update_size(MAX_UPDATE_BYTES as usize, 1).is_err());
    }

    #[tokio::test]
    async fn maintenance_reservation_drains_writer_without_an_idle_gap() {
        let rt = runtime("injecting-release");
        let writer = rt.acquire_injecting().expect("first writer");
        let reservation = rt.maintenance.reserve().expect("reserve maintenance");
        assert!(rt.acquire_injecting().is_err());
        assert!(rt.begin_maintenance().is_err());
        let mut drain = std::pin::pin!(reservation.drain(Duration::from_secs(5)));
        assert!(futures::poll!(drain.as_mut()).is_pending());
        drop(writer);
        assert!(rt.acquire_injecting().is_err());
        drop(drain.await.expect("drained"));
        assert!(rt.acquire_injecting().is_ok());
    }

    #[tokio::test]
    async fn maintenance_timeout_releases_only_its_reservation() {
        let rt = runtime("injecting-timeout");
        let writer = rt.acquire_injecting().expect("first writer");
        let reservation = rt.maintenance.reserve().expect("reserve maintenance");
        let message = reservation.drain(Duration::ZERO).await.err().expect("must time out");
        assert!(message.contains("客户端配置") && message.contains("退出已取消"));
        assert!(rt.refuse_while_updating("fixture").is_ok());
        assert!(rt.acquire_injecting().is_err());
        drop(writer);
        assert!(rt.acquire_injecting().is_ok());
    }

    #[tokio::test]
    async fn aborted_client_write_waiter_keeps_gate_until_worker_finishes() {
        let rt = runtime("injecting-cancelled-waiter");
        let worker_rt = Arc::clone(&rt);
        let (started, entered) = tokio::sync::oneshot::channel();
        let (release, resume) = std::sync::mpsc::channel();
        let waiter = tokio::spawn(async move {
            worker_rt.acquire_injecting().expect("first writer")
                .run_blocking(move || {
                    started.send(()).expect("notify test");
                    resume.recv_timeout(Duration::from_secs(10)).expect("release worker");
                })
                .await
        });
        tokio::time::timeout(Duration::from_secs(10), entered)
            .await.expect("worker starts").expect("worker signal");
        waiter.abort();
        assert!(waiter.await.expect_err("waiter cancelled").is_cancelled());
        let rejected = rt.acquire_injecting().is_err();
        release.send(()).expect("release worker");
        assert!(rejected, "取消等待不代表后台写入已经结束");
    }

    #[tokio::test]
    async fn install_handoff_keeps_gate_through_launch_and_exit() {
        let rt = runtime("install-handoff");
        for succeeds in [false, true] {
            let permit = rt.maintenance.reserve().expect("reserve maintenance")
                .drain(Duration::from_secs(5)).await.expect("drain writers");
            let prepared = PreparedUpdate { path: "合成安装包.exe".into(), permit };
            assert!(rt.acquire_injecting().is_err());
            let result = prepared.launch_with(|path| {
                assert_eq!(path, Path::new("合成安装包.exe"));
                assert!(rt.acquire_injecting().is_err());
                if succeeds { Ok(()) } else { Err("fixture launch rejected".into()) }
            });
            assert_eq!(result.is_ok(), succeeds);
            assert_eq!(rt.acquire_injecting().is_err(), succeeds);
        }
        assert!(rt.begin_maintenance().is_err());
    }

    #[tokio::test]
    async fn prepare_exit_commits_gate_without_services() {
        let rt = runtime("prepare-exit");
        rt.begin_maintenance().expect("reserve exit").prepare_exit().await.expect("ready to quit");
        assert!(rt.acquire_injecting().is_err());
    }

    #[test]
    fn parse_semver_rejects_path_traversal_versions() {
        assert_eq!(parse_semver("0.4.1"), Some((0, 4, 1)));
        assert_eq!(parse_semver("0.4.1-beta.1"), Some((0, 4, 1)));
        assert_eq!(parse_semver("1.2.3-/../../evil"), None);
        assert_eq!(parse_semver("1.2.3-..\\evil"), None);
        assert!(safe_version_for_filename("1.2.3-/../../evil").is_err());
        assert!(safe_version_for_filename("0.4.1").is_ok());
    }
}
