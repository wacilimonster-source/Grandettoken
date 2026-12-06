//! 卸载钩子：NSIS PREUNINSTALL 调 `--cleanup-inject`，摘掉外部 CLI 客户端里
//! 指向已消失网关的托管配置并还原值级 stash（AGENTS §8.6）。
//!
//! 与 `--capture` 一样在单实例互斥体之前执行并立即退出：卸载时旧实例可能还在
//! 运行，拿不到互斥体会让清理整个跳过。清理失败只写诊断日志，退出码恒为 0，
//! 绝不阻断卸载。

use tokenscope_core::inject;

/// 去掉 argv[0] 后的启动方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch<'a> {
    /// 常规 GUI；`hidden` 对应 `--hidden`（开机自启时不弹面板）。
    Gui { hidden: bool },
    /// `--capture <mode>`，`mode` 缺省为空串（与旧实现一致）。
    Capture { mode: &'a str },
    /// 卸载清理后直接退出。
    CleanupInject,
}

/// 分发命令行。`--capture` 只在首参时生效（与历史行为一致）；
/// `--cleanup-inject` 与旧版 `args().any()` 一样可出现在任意位置。
pub fn parse_args(args: &[String]) -> Launch<'_> {
    if args.first().map(String::as_str) == Some("--capture") {
        return Launch::Capture {
            mode: args.get(1).map(String::as_str).unwrap_or(""),
        };
    }
    if args.iter().any(|a| a == "--cleanup-inject") {
        return Launch::CleanupInject;
    }
    Launch::Gui {
        hidden: args.iter().any(|a| a == "--hidden"),
    }
}

/// 清理入口，返回值即进程退出码（恒 0）。
pub fn run() -> i32 {
    run_with(inject::cleanup_leftovers)
}

/// 把清理实现注入进来，单测不需要真的改本机客户端配置。
fn run_with(clean: impl FnOnce() -> usize) -> i32 {
    let _removed = clean();
    0
}

#[cfg(test)]
mod tests {
    use super::{parse_args, run_with, Launch};

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn gui_is_default_and_hidden_flag_is_read() {
        assert_eq!(parse_args(&args(&[])), Launch::Gui { hidden: false });
        assert_eq!(
            parse_args(&args(&["--hidden"])),
            Launch::Gui { hidden: true }
        );
    }

    #[test]
    fn capture_keeps_mode_and_defaults_to_empty() {
        assert_eq!(
            parse_args(&args(&["--capture", "codex"])),
            Launch::Capture { mode: "codex" }
        );
        assert_eq!(
            parse_args(&args(&["--capture"])),
            Launch::Capture { mode: "" }
        );
        // 老行为：--capture 只认首参；出现在后面时按普通 GUI 启动。
        assert_eq!(
            parse_args(&args(&["--hidden", "--capture", "x"])),
            Launch::Gui { hidden: true }
        );
    }

    #[test]
    fn cleanup_inject_is_recognized_anywhere() {
        assert_eq!(
            parse_args(&args(&["--cleanup-inject"])),
            Launch::CleanupInject
        );
        assert_eq!(
            parse_args(&args(&["--hidden", "--cleanup-inject"])),
            Launch::CleanupInject
        );
    }

    #[test]
    fn cleanup_entry_always_exits_zero_and_runs_once() {
        let mut calls = 0;
        let code = run_with(|| {
            calls += 1;
            2
        });
        assert_eq!(code, 0, "卸载清理失败也不能阻断 NSIS");
        assert_eq!(calls, 1, "清理入口必须调用一次 core 的清理/还原");
    }
}
