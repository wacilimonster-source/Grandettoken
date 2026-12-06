//! 开机自启：写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Grandettoken`。
//!
//! 开发构建（路径里带 `\target\`）拒绝写入 —— 否则一次调试就会把用户的开机项
//! 指向一个随时会被 cargo clean 掉的 exe。

fn is_non_installable_path(path: &std::path::Path) -> bool {
    let text = path.to_string_lossy().to_lowercase();
    if text.contains("\\target\\debug\\")
        || text.contains("\\target\\release\\")
        || text.contains("\\appdata\\local\\temp\\")
    {
        return true;
    }
    let temp = std::env::temp_dir().to_string_lossy().to_lowercase();
    !temp.is_empty() && text.starts_with(&temp)
}

/// 返回当前 exe 是否是可正式自启的安装版路径。
pub fn installable_exe() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("取当前程序路径失败: {e}"))?;
    if is_non_installable_path(&exe) {
        return Err("开发或临时目录构建不写入开机自启（请使用安装版）".into());
    }
    Ok(exe)
}

#[cfg(windows)]
pub async fn apply(on: bool) -> Result<(), String> {
    tokio::task::spawn_blocking(move || apply_blocking(on, write_run_entry))
        .await
        .map_err(|e| format!("开机自启任务失败: {e}"))?
}

#[cfg(windows)]
fn apply_blocking(
    on: bool,
    write: impl FnOnce(Option<std::path::PathBuf>) -> Result<(), String>,
) -> Result<(), String> {
    // 开发版与安装版并存时，关自启也不能删掉安装版的入口。
    let exe = installable_exe()?;
    write(on.then_some(exe))
}

#[cfg(windows)]
fn remove_entry(run: &winreg::RegKey, name: &str) -> Result<(), String> {
    match run.delete_value(name) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("清理开机自启 {name} 失败: {e}")),
    }
}

#[cfg(windows)]
fn write_run_entry(exe: Option<std::path::PathBuf>) -> Result<(), String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
    use winreg::RegKey;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (run, _) = hkcu
        .create_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_SET_VALUE,
        )
        .map_err(|e| format!("打开注册表启动项失败: {e}"))?;
    if let Some(exe) = exe {
        // 旧版本注册的是 TokenScope，留着会同时拉起已过期的旧程序。
        remove_entry(&run, "TokenScope")?;
        let value = format!("\"{}\" --hidden", exe.display());
        run.set_value("Grandettoken", &value)
            .map_err(|e| format!("写入开机自启失败: {e}"))
    } else {
        remove_entry(&run, "TokenScope")?;
        remove_entry(&run, "Grandettoken")
    }
}

#[cfg(not(windows))]
pub async fn apply(_on: bool) -> Result<(), String> {
    Err("仅支持 Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn dev_build_does_not_update_run_entry() {
        for on in [true, false] {
            let result = apply_blocking(on, |_| panic!("开发版不应写注册表，on={on}"));
            assert!(result.is_err());
        }
    }

    #[test]
    fn dev_build_is_rejected() {
        let exe = installable_exe();
        // 测试进程跑在 target/debug 下，必须被拒绝。
        assert!(exe.is_err());
        assert!(is_non_installable_path(std::path::Path::new(
            r"C:\Users\demo\AppData\Local\Temp\gt-final-verify\tokenscope-desktop.exe"
        )));
        assert!(!is_non_installable_path(std::path::Path::new(
            r"C:\Users\demo\AppData\Local\Grandettoken\Grandettoken.exe"
        )));
    }
}
