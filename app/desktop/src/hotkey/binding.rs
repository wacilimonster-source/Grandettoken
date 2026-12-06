//! 热键线程只报告已确认的注册；通信失败则不猜当前注册状态。

use global_hotkey::hotkey::HotKey;
use global_hotkey::GlobalHotKeyManager;

#[derive(Debug, Clone)]
pub struct BindingChange {
    pub(crate) previous: String,
    pub(crate) active: String,
}

#[derive(Debug, Clone)]
pub struct BindingError {
    pub(crate) active: Option<String>,
    pub(crate) message: String,
}

impl BindingError {
    pub(super) fn unknown(message: impl Into<String>) -> Self {
        Self {
            active: None,
            message: message.into(),
        }
    }
}

pub(super) fn apply_one(
    manager: &GlobalHotKeyManager,
    current: &mut Option<(String, HotKey)>,
    accel: &str,
    desired: Option<HotKey>,
) -> Result<BindingChange, BindingError> {
    let previous = current.as_ref().map(|(a, _)| a.clone()).unwrap_or_default();
    if current.as_ref().map(|(_, key)| *key) == desired {
        return Ok(BindingChange {
            active: previous.clone(),
            previous,
        });
    }
    // 先确认注销，避免失败时系统绑了两把键而线程只记得一把。
    if let Some((_, old)) = current.as_ref() {
        manager.unregister(*old).map_err(|e| BindingError {
            active: None,
            message: format!("注销旧快捷键 {previous} 失败：{e}"),
        })?;
    }
    let old = current.take();
    if let Some(key) = desired {
        if let Err(e) = manager.register(key) {
            let mut message = format!("注册快捷键 {accel} 失败（可能已被占用）：{e}");
            if let Some((label, old_key)) = old {
                match manager.register(old_key) {
                    Ok(()) => *current = Some((label, old_key)),
                    Err(e) => message.push_str(&format!("；恢复原快捷键失败：{e}")),
                }
            }
            return Err(BindingError {
                active: Some(current.as_ref().map(|(a, _)| a.clone()).unwrap_or_default()),
                message,
            });
        }
        *current = Some((accel.to_owned(), key));
    }
    Ok(BindingChange {
        previous,
        active: accel.to_owned(),
    })
}
