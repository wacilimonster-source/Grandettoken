//! 多 PC 远程访问界面状态与纯分组逻辑（与 Android `RemoteGrouping` 同口径）。

use std::collections::{BTreeMap, HashMap, HashSet};

use tokenscope_core::remote_links::RemoteLinkKind;
use tokenscope_core::sync::model::RemoteLinkSnapshot;
use tokenscope_runtime::sync_flow::RemoteLinksSnapshot;
use tokenscope_runtime::AppRuntime;

pub const REMOTE_ALIASES_KEY: &str = "remote-device-aliases-v1";
pub const REMOTE_PINNED_KEY: &str = "remote-pinned-devices-v1";
pub const MAX_ALIAS_CHARS: usize = 32;

#[derive(Debug, Clone, Default)]
pub struct RemoteUiState {
    pub links: RemoteLinksSnapshot,
    pub pulling: bool,
    pub filter: u8,
    pub show_self: bool,
    pub aliases: HashMap<String, String>,
    pub pinned: HashSet<String>,
    pub collapsed: HashSet<String>,
    /// 正在内联编辑备注的设备：`(group_key, draft)`。
    pub renaming: Option<(String, String)>,
}

impl RemoteUiState {
    pub fn load(runtime: &AppRuntime) -> Self {
        let aliases = runtime
            .ui_setting(REMOTE_ALIASES_KEY)
            .and_then(|raw| serde_json::from_str::<HashMap<String, String>>(&raw).ok())
            .map(|map| {
                map.into_iter()
                    .filter_map(|(k, v)| {
                        let clean = sanitize_alias(&v);
                        (!k.trim().is_empty() && !clean.is_empty()).then_some((k, clean))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let pinned = runtime
            .ui_setting(REMOTE_PINNED_KEY)
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .map(|list| list.into_iter().filter(|k| !k.trim().is_empty()).collect())
            .unwrap_or_default();
        Self {
            links: runtime.cached_remote_links(),
            aliases,
            pinned,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceRemoteStatus {
    Available,
    Partial,
    Stale,
    Disabled,
}

#[derive(Debug, Clone)]
pub struct DeviceRemoteGroup<'a> {
    pub group_key: String,
    pub host: String,
    pub alias: String,
    pub display_title: String,
    pub subtitle_host: String,
    pub pinned: bool,
    pub status: DeviceRemoteStatus,
    pub usable_count: usize,
    pub total_count: usize,
    pub links: Vec<&'a RemoteLinkSnapshot>,
}

pub fn group_key_of(link: &RemoteLinkSnapshot) -> String {
    let src = link.source.trim();
    if !src.is_empty() {
        src.to_string()
    } else {
        format!("host:{}", link.host.trim())
    }
}

pub fn sanitize_alias(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_ALIAS_CHARS)
        .collect()
}

pub fn matches_filter(kind: RemoteLinkKind, filter: u8) -> bool {
    match filter {
        1 => kind == RemoteLinkKind::Zcode,
        2 => kind == RemoteLinkKind::Antigravity,
        _ => true,
    }
}

fn pick_best_host(links: &[&RemoteLinkSnapshot]) -> String {
    let mut fallback = None;
    for l in links {
        let h = l.host.trim();
        if h.is_empty() {
            continue;
        }
        if !h.eq_ignore_ascii_case("PC") {
            return h.to_string();
        }
        if fallback.is_none() {
            fallback = Some(h.to_string());
        }
    }
    fallback.unwrap_or_else(|| "未命名设备".into())
}

fn short_disambiguator(source: &str, group_key: &str) -> String {
    let prefix: String = source.trim().chars().take(4).collect();
    if !prefix.is_empty() {
        return format!("#{prefix}");
    }
    let mut hash: u32 = 2166136261;
    for b in group_key.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    format!("#{:04x}", hash & 0xFFFF)
}

/// 按设备聚合对端链接：同名先全量消歧，再按「置顶 > 有可用入口 > 标题字典序」稳定排序。
pub fn group_peer_devices<'a>(
    snap: &'a RemoteLinksSnapshot,
    filter: u8,
    aliases: &HashMap<String, String>,
    pinned: &HashSet<String>,
) -> (Vec<DeviceRemoteGroup<'a>>, Vec<&'a RemoteLinkSnapshot>) {
    let local_src = snap.local_source.as_deref();
    let mut by_key: BTreeMap<String, Vec<&'a RemoteLinkSnapshot>> = BTreeMap::new();
    let mut self_links = Vec::new();
    for link in &snap.links {
        if local_src.is_some_and(|s| s == link.source.as_str()) {
            if matches_filter(link.kind, filter) {
                self_links.push(link);
            }
            continue;
        }
        by_key.entry(group_key_of(link)).or_default().push(link);
    }

    struct Meta<'a> {
        group_key: String,
        source: String,
        host: String,
        alias: String,
        base_name: String,
        all_links: Vec<&'a RemoteLinkSnapshot>,
    }

    let metas: Vec<Meta<'a>> = by_key
        .into_iter()
        .map(|(group_key, all_links)| {
            let source = all_links
                .iter()
                .find(|l| !l.source.trim().is_empty())
                .map(|l| l.source.trim().to_string())
                .unwrap_or_default();
            let host = pick_best_host(&all_links);
            let alias = aliases
                .get(&group_key)
                .map(|s| sanitize_alias(s))
                .unwrap_or_default();
            let base_name = if alias.is_empty() {
                host.clone()
            } else {
                alias.clone()
            };
            Meta {
                group_key,
                source,
                host,
                alias,
                base_name,
                all_links,
            }
        })
        .collect();

    let mut name_counts: HashMap<String, usize> = HashMap::new();
    for m in &metas {
        *name_counts.entry(m.base_name.to_lowercase()).or_insert(0) += 1;
    }

    let mut groups = Vec::new();
    for m in metas {
        let mut filtered: Vec<&'a RemoteLinkSnapshot> = m
            .all_links
            .into_iter()
            .filter(|l| matches_filter(l.kind, filter))
            .collect();
        if filtered.is_empty() {
            continue;
        }
        filtered.sort_by(|a, b| {
            let ka = matches!(a.kind, RemoteLinkKind::Antigravity) as u8;
            let kb = matches!(b.kind, RemoteLinkKind::Antigravity) as u8;
            (ka, a.id.as_str(), a.label.as_str()).cmp(&(kb, b.id.as_str(), b.label.as_str()))
        });
        let usable_count = filtered.iter().filter(|l| !l.stale && l.enabled).count();
        let total_count = filtered.len();
        let status = if filtered.iter().all(|l| l.stale) {
            DeviceRemoteStatus::Stale
        } else if usable_count == total_count {
            DeviceRemoteStatus::Available
        } else if usable_count > 0 {
            DeviceRemoteStatus::Partial
        } else {
            DeviceRemoteStatus::Disabled
        };
        let dup = name_counts
            .get(&m.base_name.to_lowercase())
            .copied()
            .unwrap_or(0)
            > 1;
        let display_title = if dup {
            format!(
                "{} · {}",
                m.base_name,
                short_disambiguator(&m.source, &m.group_key)
            )
        } else {
            m.base_name.clone()
        };
        let subtitle_host = if !m.alias.is_empty() && !m.alias.eq_ignore_ascii_case(&m.host) {
            m.host.clone()
        } else {
            String::new()
        };
        groups.push(DeviceRemoteGroup {
            pinned: pinned.contains(&m.group_key),
            group_key: m.group_key,
            host: m.host,
            alias: m.alias,
            display_title,
            subtitle_host,
            status,
            usable_count,
            total_count,
            links: filtered,
        });
    }

    groups.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| (b.usable_count > 0).cmp(&(a.usable_count > 0)))
            .then_with(|| a.display_title.to_lowercase().cmp(&b.display_title.to_lowercase()))
            .then_with(|| a.group_key.cmp(&b.group_key))
    });
    (groups, self_links)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(source: &str, host: &str, kind: RemoteLinkKind, enabled: bool) -> RemoteLinkSnapshot {
        RemoteLinkSnapshot {
            id: format!("{source}-{kind:?}"),
            kind,
            label: format!("{kind:?}"),
            host: host.into(),
            url: "https://remote.example/x".into(),
            enabled,
            account_hint: String::new(),
            updated_at: 100,
            source: source.into(),
            stale: false,
        }
    }

    #[test]
    fn peer_grouping_disambiguates_duplicate_hosts_and_sorts_pinned_first() {
        let snap = RemoteLinksSnapshot {
            synced_group: true,
            local_source: Some("s_local".into()),
            links: vec![
                mk("s_local", "MyPC", RemoteLinkKind::Zcode, true),
                mk("s_aaaa", "Workstation", RemoteLinkKind::Zcode, true),
                mk("s_bbbb", "Workstation", RemoteLinkKind::Antigravity, true),
                mk("s_cccc", "Alpha", RemoteLinkKind::Zcode, false),
            ],
            ..Default::default()
        };
        let mut aliases = HashMap::new();
        aliases.insert("s_cccc".into(), "  办公室主控\n ".into());
        let mut pinned = HashSet::new();
        pinned.insert("s_cccc".into());

        let (groups, self_links) = group_peer_devices(&snap, 0, &aliases, &pinned);
        assert_eq!(self_links.len(), 1);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].group_key, "s_cccc");
        assert_eq!(groups[0].display_title, "办公室主控");
        assert_eq!(groups[0].subtitle_host, "Alpha");
        assert!(groups[0].pinned);
        assert!(groups[1].display_title.contains("#s_aa"));
        assert!(groups[2].display_title.contains("#s_bb"));

        // 筛选 ZCode 时，s_aaaa 仍保留同名消歧后缀，不发生标题跳变。
        let (z_groups, _) = group_peer_devices(&snap, 1, &aliases, &pinned);
        let ws = z_groups.iter().find(|g| g.group_key == "s_aaaa").unwrap();
        assert!(ws.display_title.contains("#s_aa"));
    }

    #[test]
    fn sanitize_alias_strips_controls_and_caps_length() {
        assert_eq!(sanitize_alias("  \t客厅\r\n主机  "), "客厅主机");
        assert_eq!(sanitize_alias(&"a".repeat(60)).chars().count(), MAX_ALIAS_CHARS);
    }
}
