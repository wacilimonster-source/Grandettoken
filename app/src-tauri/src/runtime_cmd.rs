use serde::Serialize;
use tauri::{Manager, State};

use crate::commander::{self, Commander};
use crate::gateway::{lock, Gateway};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommanderRuntime {
    phase: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GatewayRuntime {
    running: bool,
    port: u16,
    startup_error: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct RuntimeStatus {
    commander: CommanderRuntime,
    gateway: GatewayRuntime,
}

/// 底栏服务状态：只读最小快照，不复用 `gateway_status` ——
/// 后者会读密钥箱与渠道清单，还可能在修复关联渠道时写配置，不适合秒级轮询。
#[tauri::command]
pub(crate) fn runtime_status(app: tauri::AppHandle, commander: State<Commander>) -> RuntimeStatus {
    let commander = match commander::runtime_phase(&commander) {
        Ok(phase) => CommanderRuntime { phase },
        Err(_) => CommanderRuntime {
            phase: "unavailable",
        },
    };
    let gateway = match app.try_state::<Gateway>() {
        Some(gateway) => {
            let inner = lock(&gateway.inner);
            GatewayRuntime {
                running: inner.shutdown.is_some(),
                port: inner.settings.port,
                startup_error: inner.startup_error.clone(),
            }
        }
        None => GatewayRuntime {
            running: false,
            port: 0,
            startup_error: Some("本地网关未初始化".into()),
        },
    };
    RuntimeStatus { commander, gateway }
}
