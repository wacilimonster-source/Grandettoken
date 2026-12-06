//! 排查日志信息、详细日志开关与清理（无 Tauri 依赖）。

use serde::Serialize;
use tokenscope_core::diaglog;

use crate::AppRuntime;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagLogInfo {
    pub path: String,
    pub dir: String,
    pub size: u64,
    pub enabled: bool,
    pub verbose: bool,
    pub session: String,
}

impl AppRuntime {
    pub fn diag_log_info(&self) -> Result<DiagLogInfo, String> {
        let dir = diaglog::log_dir().ok_or("拿不到日志目录")?;
        let path = diaglog::log_path().unwrap_or_else(|| dir.join(diaglog::LOG_FILE));
        Ok(DiagLogInfo {
            path: path.display().to_string(),
            dir: dir.display().to_string(),
            size: diaglog::size_bytes(),
            enabled: !diaglog::is_disabled(),
            verbose: diaglog::is_verbose(),
            session: diaglog::session_id(),
        })
    }

    pub fn diag_log_tail(&self, lines: Option<usize>) -> String {
        let n = lines.unwrap_or(400).clamp(1, 5000);
        let got = diaglog::tail_lines(n);
        if got.is_empty() {
            "(日志还是空的 —— 等一轮取数之后再看,或者点一次「立即刷新」)".to_string()
        } else {
            got.join("\n")
        }
    }

    pub fn diag_log_clear(&self) -> Result<String, String> {
        diaglog::clear()?;
        diaglog::write("日志", "已清空(用户手动)");
        Ok("日志已清空".to_string())
    }

    pub async fn diag_log_verbose(&self, on: bool) -> Result<bool, String> {
        diaglog::set_verbose(on);
        diaglog::write("日志", &format!("详细日志已{}", if on { "打开" } else { "关闭" }));
        let _ = self.save_config_off_main(move |c| c.diag_verbose = on).await;
        Ok(on)
    }
}

impl AppRuntime {
    /// 一键体检：逐渠道真打一次 + 本机自检，产出可复制的纯文本（无密钥/完整响应体）。
    pub async fn run_diagnostic(&self, app_version: &str) -> String {
        let now = tokenscope_core::fetch::now_ts();
        let heading = format!(
            "Grandettoken v{app_version} 体检 · {}",
            tokenscope_core::fetch::local_datetime_string()
        );
        let mut lines = Vec::new();
        let config_broken = self.refuse_if_config_broken().is_err();
        if config_broken {
            lines.push("配置损坏：渠道体检降级 —— 只查本机，不外呼".into());
        }
        let cfg = crate::lock_rw(&self.config).clone();
        let total = tokenscope_core::providers::PROVIDERS.len();
        let mut need = 0usize;
        if !config_broken {
            for (i, def) in tokenscope_core::providers::PROVIDERS.iter().enumerate() {
                if cfg.hidden_channels.iter().any(|h| h == def.id) {
                    lines.push(format!("[{}/{}] {} 已隐藏（跳过）", i + 1, total, def.name));
                    continue;
                }
                let report = self.fetcher.probe_report(def, &self.store).await;
                if report.ok {
                    lines.push(format!(
                        "[{}/{}] {} ✓ {}ms · {} · {}",
                        i + 1,
                        total,
                        def.name,
                        report.elapsed_ms,
                        host_of(report.url_used.as_deref().unwrap_or("")),
                        report
                            .remaining
                            .map(|v| format!("{v:.1}"))
                            .unwrap_or_else(|| "—".into())
                    ));
                } else {
                    need += 1;
                    lines.push(format!(
                        "[{}/{}] {} ✗ {}",
                        i + 1,
                        total,
                        def.name,
                        report.error.unwrap_or_else(|| "失败".into())
                    ));
                }
            }
            for (i, ch) in cfg.custom_channels.iter().enumerate() {
                if cfg.hidden_channels.iter().any(|h| h == &ch.id) {
                    lines.push(format!("[自{}] {} 已隐藏（跳过）", i + 1, ch.name));
                    continue;
                }
                let key = {
                    let id = ch.id.clone();
                    tokio::task::spawn_blocking(move || tokenscope_core::secrets::channel_key(&id))
                        .await
                        .ok()
                        .and_then(Result::ok)
                };
                match key {
                    None => {
                        need += 1;
                        lines.push(format!("[自{}] {} ✗ 还没填密钥", i + 1, ch.name));
                    }
                    Some(None) => {
                        need += 1;
                        lines.push(format!("[自{}] {} ✗ 还没填密钥", i + 1, ch.name));
                    }
                    Some(Some(k)) => {
                        let r = tokenscope_core::custom::fetch_custom(&self.fetcher.http, ch, &k).await;
                        if r.valid {
                            lines.push(format!(
                                "[自{}] {} ✓ {}",
                                i + 1,
                                ch.name,
                                host_of(r.url_used.as_deref().unwrap_or(""))
                            ));
                        } else {
                            need += 1;
                            lines.push(format!(
                                "[自{}] {} ✗ {}",
                                i + 1,
                                ch.name,
                                r.error.unwrap_or_else(|| "失败".into())
                            ));
                        }
                    }
                }
            }
        }
        let db_ok = {
            let s = crate::lock_rw(&self.store);
            s.set_setting("diag_ping", &now.to_string()).is_ok()
        };
        lines.push(format!("本机：快照库可写 {}", if db_ok { "✓" } else { "✗" }));
        lines.push(format!(
            "      开机自启 {}",
            if cfg.autostart { "设置已开" } else { "未启用" }
        ));
        let proxy_env = proxy_env_summary(|key| std::env::var(key).ok());
        lines.push(format!("      环境代理 {proxy_env}"));
        lines.push(format!(
            "      详细日志 {} · 日志 {} 字节",
            if tokenscope_core::diaglog::is_verbose() { "开" } else { "关" },
            tokenscope_core::diaglog::size_bytes()
        ));
        lines.push(format!(
            "结果：{} 个渠道需要处理；共 {} 行",
            need,
            lines.len() + 1
        ));
        diaglog::write("体检", &format!("完成 · {need} 个渠道需要处理"));
        diagnostic_text(&heading, &lines)
    }

    /// 合成诊断导出：体检报告 + 最近 400 行脱敏日志。
    pub async fn diag_export(&self, app_version: &str) -> String {
        let report = self.run_diagnostic(app_version).await;
        format!(
            "{report}\n\n===== 最近日志 =====\n{}",
            self.diag_log_tail(Some(400))
        )
    }
}

fn proxy_env_summary(value_of: impl Fn(&str) -> Option<String>) -> String {
    // 代理地址可能带用户名和密码，体检只需要知道哪个变量开启。
    let proxies: Vec<_> = ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"]
        .into_iter()
        .filter(|key| value_of(key).is_some_and(|value| !value.trim().is_empty()))
        .collect();
    if proxies.is_empty() {
        "未设置".into()
    } else {
        proxies.join(" / ")
    }
}

fn diagnostic_text(heading: &str, lines: &[String]) -> String {
    // 标题只有固定文字、构建版本和时间，不经过面向渠道自由文本的脱敏。
    format!("{heading}\n{}", diaglog::redact(&lines.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_report_contains_only_variable_names() {
        let summary = proxy_env_summary(|key| match key {
            "HTTP_PROXY" => Some("  ".into()),
            "HTTPS_PROXY" => Some("http://fixture-user:fixture-password@127.0.0.1:1".into()),
            _ => None,
        });
        assert!(summary == "HTTPS_PROXY", "体检只应显示已设置的变量名");
        assert_eq!(proxy_env_summary(|_| None), "未设置");
    }

    #[test]
    fn report_masks_keyed_values_in_details() {
        let heading = "Grandettoken v0.4.0 体检";
        let report = diagnostic_text(heading, &["自定义渠道 api_key=fixture-private 取数失败".into()]);
        assert!(report.starts_with(heading));
        assert!(!report.contains("fixture-private"), "体检不可返回自由文本里的密钥");
        assert!(report.contains("取数失败"));
    }
}

fn host_of(url: &str) -> String {
    url.split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or(url)
        .to_string()
}
