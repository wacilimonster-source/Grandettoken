//! 桌面回滚入口必须先确定备份归属，再执行文件恢复。

use std::path::{Component, Path};

use super::{restore, sites, Site};

pub fn restore_client_backup(backup_dir: &Path) -> Result<String, String> {
    guarded_restore(backup_dir, sites, restore)
}

fn backup_root(dir: &Path) -> Option<&Path> {
    let parent = dir.parent()?;
    parent
        .file_name()?
        .eq_ignore_ascii_case("backup-inject")
        .then(|| parent.parent())
        .flatten()
}

fn guarded_restore(
    backup_dir: &Path,
    scan_sites: impl FnOnce() -> Vec<Site>,
    restore_files: impl FnOnce(&Path) -> Result<String, String>,
) -> Result<String, String> {
    const UNKNOWN: &str = "这条备份不在已知客户端的 backup-inject 目录下，来历不明，不执行回滚";
    if backup_dir.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err("备份路径不允许包含上级目录".into());
    }
    let original_root = backup_root(backup_dir).ok_or(UNKNOWN)?;
    let canon = std::fs::canonicalize(backup_dir).map_err(|e| format!("备份目录无效：{e}"))?;
    if !canon.is_dir() {
        return Err("备份目录不存在".into());
    }
    let root = backup_root(&canon).ok_or(UNKNOWN)?;
    // 以真实配置根归属备份，不能让重定向的备份目录决定恢复落点。
    let expected_root = std::fs::canonicalize(original_root).map_err(|e| format!("配置目录无效：{e}"))?;
    if expected_root.as_path() != root
        || !canon.file_name().zip(backup_dir.file_name()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
    {
        return Err(UNKNOWN.into());
    }
    let owner = scan_sites().into_iter().find(|site| {
        std::fs::canonicalize(&site.root).is_ok_and(|known| known.as_path() == root)
    });
    let Some(site) = owner else {
        return Err(UNKNOWN.into());
    };
    if site.running && site.client.blocks_when_running() {
        return Err(format!("{} 正在运行，请退出后再回滚", site.label));
    }
    restore_files(&canon)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inject::Client;

    #[test]
    fn client_rollback_rejects_unowned_or_running_backup() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("gt-restore-{}-{nonce}", std::process::id()));
        let root = dir.join("client");
        let owned = root.join("backup-inject").join("20261205-120000");
        let unrelated = dir.join("unrelated").join("backup-inject").join("20261205-120000");
        std::fs::create_dir_all(&owned).unwrap();
        std::fs::create_dir_all(&unrelated).unwrap();
        let site = |running| Site {
            client: Client::Workbuddy,
            label: "合成客户端".into(),
            running,
            process: "fixture.exe".into(),
            root: root.clone(),
            files: vec![],
        };
        let result = guarded_restore(&unrelated, || vec![site(false)], |_| {
            panic!("未归属的目录不能派发给恢复器")
        });
        assert!(result.unwrap_err().contains("来历不明"));
        let result = guarded_restore(&owned, || vec![site(true)], |_| {
            panic!("客户端在跑时不能派发给恢复器")
        });
        assert!(result.unwrap_err().contains("正在运行"));
        let result = guarded_restore(&owned, || vec![site(false)], |path| {
            assert_eq!(path, std::fs::canonicalize(&owned).unwrap());
            Ok("恢复合成备份".into())
        });
        assert_eq!(result.unwrap(), "恢复合成备份");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
