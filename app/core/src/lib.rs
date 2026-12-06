//! TokenScope 纯逻辑层。
//!
//! 刻意不依赖 Tauri / WebView2:这样 `cargo test` 只需链接 serde、rusqlite 等
//! 基础库,测试秒级完成,也不会因为 WebView2 运行时缺失而启动失败。

pub mod antigravity;
pub mod antigravity_accounts;
mod antigravity_console;
pub mod appauth;
pub mod backup_crypto;
pub mod checkin;
pub mod codex;
pub mod codex_reset;
pub mod config;
pub mod custom;
pub mod diaglog;
pub mod doubao;
pub mod doubao_client;
pub mod errcodes;
pub mod fetch;
pub mod fx;
pub mod gateway;
pub mod gateway_proto;
pub mod grants;
pub mod google_cloud;
pub mod http_pool;
pub(crate) mod lockx;
pub mod minimax;
pub mod models;
pub mod peak;
pub mod providers;
mod progress;
pub mod proxy;
pub mod qoder;
pub mod qoderweb;
pub mod recovery;
pub mod release_links;
pub mod remote_links;
pub mod secrets;
pub mod store;
pub use store::gateway as store_gateway;
pub mod sync;
pub mod tray_icon;
pub mod vault;
pub mod vault_models;
pub mod view;
pub mod weblogin;
pub mod workbuddy;
mod workbuddy_cycle;
