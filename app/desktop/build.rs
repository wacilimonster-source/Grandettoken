//! Windows 资源：exe 图标、VERSIONINFO 与 Common Controls v6 + Per-Monitor V2 Manifest。
//!
//! 只用 GNU 工具链自带的 `windres`，不引入额外 crate（`--locked` 必须离线可构建）。
//! 目标不是 Windows 或找不到 windres 时只打印警告并跳过，不阻断编译。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 资源只链接进主 bin；测试等其它目标不重复嵌图标。
const BIN: &str = "tokenscope-desktop";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=../src-tauri/icons/icon.ico");

    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }
    embed_windows_resources();
}

fn embed_windows_resources() {
    let (Some(manifest_dir), Some(out_dir)) = (
        path_from_env("CARGO_MANIFEST_DIR"),
        path_from_env("OUT_DIR"),
    ) else {
        println!("cargo:warning=缺少 CARGO_MANIFEST_DIR/OUT_DIR，跳过 Windows 资源嵌入");
        return;
    };

    let icon = manifest_dir.join("../src-tauri/icons/icon.ico");
    let manifest = manifest_dir.join("assets/app.manifest");
    for (label, path) in [("图标", &icon), ("Manifest", &manifest)] {
        if !path.is_file() {
            println!(
                "cargo:warning=Windows 资源缺少{label} {}，跳过嵌入",
                path.display()
            );
            return;
        }
    }

    let version = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let [major, minor, patch, build] = version_quad(&version);
    // 资源 id 1 是 Windows 固定查找的 id；manifest 类型必须写数字 24（RT_MANIFEST）：
    // windres 不把它预定义成数字，写成字面量会变成“名为 RT_MANIFEST 的资源”，
    // 系统不会当 manifest 加载。
    let script = format!(
        "1 ICON \"{icon}\"\n\
         1 24 \"{manifest}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {major},{minor},{patch},{build}\n\
         PRODUCTVERSION {major},{minor},{patch},{build}\n\
         FILEOS 0x40004L\n\
         FILETYPE 0x1L\n\
         BEGIN\n\
           BLOCK \"StringFileInfo\"\n\
           BEGIN\n\
             BLOCK \"040904B0\"\n\
             BEGIN\n\
               VALUE \"CompanyName\", \"wacil\"\n\
               VALUE \"FileDescription\", \"Grandettoken desktop widget\"\n\
               VALUE \"FileVersion\", \"{version}\"\n\
               VALUE \"InternalName\", \"{BIN}\"\n\
               VALUE \"OriginalFilename\", \"{BIN}.exe\"\n\
               VALUE \"ProductName\", \"Grandettoken\"\n\
               VALUE \"ProductVersion\", \"{version}\"\n\
             END\n\
           END\n\
           BLOCK \"VarFileInfo\"\n\
           BEGIN\n\
             VALUE \"Translation\", 0x409, 1200\n\
           END\n\
         END\n",
        icon = rc_path(&icon),
        manifest = rc_path(&manifest),
    );
    let rc_file = out_dir.join("tokenscope_res.rc");
    let obj_file = out_dir.join("tokenscope_res.o");
    if let Err(e) = fs::write(&rc_file, script) {
        println!("cargo:warning=写入资源脚本失败({e})，跳过 Windows 资源嵌入");
        return;
    }

    let windres = env::var("WINDRES").unwrap_or_else(|_| "windres".into());
    let status = Command::new(&windres)
        .arg(&rc_file)
        .args(["-O", "coff"])
        .arg("-o")
        .arg(&obj_file)
        .status();
    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bin={BIN}={}", obj_file.display());
        }
        Ok(s) => println!(
            "cargo:warning=windres 退出 {s}，跳过 Windows 资源嵌入（图标/版本信息/Manifest 缺失）"
        ),
        Err(e) => println!(
            "cargo:warning=无法运行 windres({e})，跳过 Windows 资源嵌入（可安装 binutils 或设置 WINDRES）"
        ),
    }
}

fn path_from_env(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// RC 脚本里的路径：统一正斜杠，反斜杠是 RC 的转义符。
fn rc_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// `0.4.0` / `0.4.0-beta.1` → `[0, 4, 0, 0]`；VERSIONINFO 只接受四段数字。
fn version_quad(version: &str) -> [u16; 4] {
    let mut quad = [0u16; 4];
    for (slot, part) in quad.iter_mut().zip(version.split('.')) {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        *slot = digits.parse().unwrap_or(0);
    }
    quad
}
