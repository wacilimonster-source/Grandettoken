//! 设置索引页的全量实时副标题（结合密钥箱数量、网关/代理实况、渠道异常与折叠数）。

use std::collections::HashSet;

use super::helpers::{font_name, index_subtitle};
use super::{ManageCtx, ManageTab};

pub(super) fn index_subtitle_ctx(tab: ManageTab, ctx: &ManageCtx<'_>) -> String {
    match tab {
        ManageTab::Channels => {
            let active: Vec<_> = ctx
                .channels
                .iter()
                .filter(|c| c.has_key && !c.hidden)
                .collect();
            let issues = active.iter().filter(|c| !c.valid).count();
            let hidden = ctx.channels.iter().filter(|c| c.hidden).count();
            if active.is_empty() {
                return if hidden > 0 {
                    format!("尚未配置可见渠道 · {hidden} 个已隐藏")
                } else {
                    "尚未配置渠道".into()
                };
            }
            let mut parts = vec![format!("{} 个渠道", active.len())];
            if issues > 0 {
                parts.push(format!("{issues} 个需处理"));
            }
            if hidden > 0 {
                parts.push(format!("{hidden} 个已隐藏"));
            }
            parts.join(" · ")
        }
        ManageTab::Vault => {
            if ctx.vault_items.is_empty() {
                "管理 API 密钥、端点与可用模型".into()
            } else {
                let platforms: HashSet<String> = ctx
                    .vault_items
                    .iter()
                    .map(|i| i.platform.trim().to_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect();
                format!("{} 把密钥 · {} 个平台", ctx.vault_items.len(), platforms.len())
            }
        }
        ManageTab::Gateway => {
            if let Some(st) = &ctx.gateway.status {
                if st.running {
                    let models = ctx.gateway.unified_models().len();
                    return format!(
                        "运行中 · 端口 {} · {} 渠道 · {models} 模型",
                        st.settings.port,
                        st.settings.channels.len()
                    );
                }
                if let Some(err) = st.startup_error.as_deref().filter(|e| !e.is_empty()) {
                    let short: String = err.chars().take(28).collect();
                    return format!("启动失败 · {short}");
                }
                if !st.settings.channels.is_empty() {
                    return format!("已停止 · {} 个已上架渠道", st.settings.channels.len());
                }
            } else if ctx.services.gateway_running {
                return "运行中 · 点开查看渠道与账本".into();
            } else if let Some(err) = ctx
                .services
                .gateway_startup_error
                .as_deref()
                .filter(|e| !e.is_empty())
            {
                let short: String = err.chars().take(28).collect();
                return format!("启动失败 · {short}");
            }
            "已停止 · 汇聚模型供本机或局域网调用".into()
        }
        ManageTab::Commander => match ctx.commander.phase.as_str() {
            "online" => "设备已在线 · Gemini 可随时连接".into(),
            "pairing" => "等待设备验证 · 点开查看配对码".into(),
            "preparing" => "正在安装代理依赖…".into(),
            "starting" | "connecting" => "正在连接代理…".into(),
            "reconnecting" => "网络重连中…".into(),
            "needs-node" | "needsNode" => "需要 Node.js 22.12+".into(),
            "failed" => "代理运行失败 · 点开排查".into(),
            _ => "未启动 · 在 Gemini 网页版连接本机".into(),
        },
        ManageTab::Display => {
            let compact = if ctx.cfg.compact_enabled {
                "紧凑条开"
            } else {
                "紧凑条关"
            };
            let fold = if ctx.folded.is_empty() {
                String::new()
            } else {
                format!(" · 已收起 {} 个", ctx.folded.len())
            };
            format!("{}字号 · {compact}{fold}", font_name(&ctx.cfg.font_scale))
        }
        _ => index_subtitle(tab, ctx.cfg, ctx.channels, ctx.home, ctx.sync_brief),
    }
}
