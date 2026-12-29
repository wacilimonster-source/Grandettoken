//! 设置与管理页的交互增强消息（集中收敛，避免膨胀根 `msg.rs`）。

use tokenscope_runtime::gateway_svc::GatewayStatus;

#[derive(Debug, Clone)]
pub enum ManageUiMsg {
    // 渠道：自定义渠道编辑与高级区折叠
    CustomEdit(String),
    CustomCancelEdit,
    ToggleCustomAdv,
    // 密钥箱：更多预设折叠
    VaultToggleMorePresets,
    // 网关：上架高级区、网络草稿撤销、抽屉搜索、白名单防抖静默保存、账本行诊断展开、隐藏密钥
    GatewayTogglePublishAdv,
    GatewayDiscardNetwork,
    GatewayDrawerSearch(String, String),
    GatewayWhitelistFlush(u64),
    GatewayWhitelistFlushed(u64, Vec<String>, Result<GatewayStatus, String>),
    GatewayUsageToggleRow(i64),
    GatewayHideSecret,
    // 签到：90 天流水分页加载更多
    CheckinLoadMoreHistory,
    // 同步：收起载荷/组状态输出
    SyncClearDiagOutput,
    // 外观：一键清空收起/轮播选择
    DisplayClearFolded,
    DisplayClearPill,
    // 运行：快捷键录制无效键内联提示
    HotkeyRecordRejected(String),
    // 代理：一步复制配对码并打开验证页
    CommanderCopyAndOpen(String, String),
    // 关于：取消清空日志确认、收起体检报告与日志预览
    AboutCancelClearLog,
    AboutCloseReport,
    AboutCloseLogTail,
}
