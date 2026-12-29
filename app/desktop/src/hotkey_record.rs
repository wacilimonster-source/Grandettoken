//! 快捷键录制：设置页里点一下框，直接按下组合键（对齐原版 `cfgHotkey` 录制框）。

use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use iced::Subscription;

use crate::Msg;

/// 一次按键翻译成与原版同格式的 accelerator（`Ctrl+Alt+Shift+KeyG`）。
/// 只按修饰键、或主键不在可录制范围内时返回 `None`，继续等下一次按键。
pub fn recorded_accel(key: &Key, modifiers: Modifiers) -> Option<String> {
    let mut mods = Vec::new();
    if modifiers.control() {
        mods.push("Ctrl");
    }
    if modifiers.alt() {
        mods.push("Alt");
    }
    if modifiers.shift() {
        mods.push("Shift");
    }
    if modifiers.logo() {
        mods.push("Super");
    }
    if mods.is_empty() {
        return None;
    }
    let code = match key {
        Key::Character(s) => {
            let mut chars = s.chars();
            let ch = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            // 按住 Shift 时字母以大写到达，仍记作同一个物理键。
            if ch.is_ascii_alphabetic() {
                format!("Key{}", ch.to_ascii_uppercase())
            } else if ch.is_ascii_digit() {
                format!("Digit{ch}")
            } else {
                return None;
            }
        }
        Key::Named(named) => match named {
            Named::F1 => "F1",
            Named::F2 => "F2",
            Named::F3 => "F3",
            Named::F4 => "F4",
            Named::F5 => "F5",
            Named::F6 => "F6",
            Named::F7 => "F7",
            Named::F8 => "F8",
            Named::F9 => "F9",
            Named::F10 => "F10",
            Named::F11 => "F11",
            Named::F12 => "F12",
            Named::Space => "Space",
            Named::Enter => "Enter",
            Named::Tab => "Tab",
            Named::ArrowUp => "ArrowUp",
            Named::ArrowDown => "ArrowDown",
            Named::ArrowLeft => "ArrowLeft",
            Named::ArrowRight => "ArrowRight",
            Named::Home => "Home",
            Named::End => "End",
            Named::PageUp => "PageUp",
            Named::PageDown => "PageDown",
            _ => return None,
        }
        .to_string(),
        _ => return None,
    };
    Some(format!("{}+{code}", mods.join("+")))
}

/// 录制期间的按键：Esc 取消录制，单按修饰键继续等待，无效单键/保留键提示原因。
pub fn recording_subscription() -> Subscription<Msg> {
    iced::event::listen_with(|event, status, _id| {
        if status != iced::event::Status::Ignored {
            return None;
        }
        let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key,
            modifiers,
            ..
        }) = event
        else {
            return None;
        };
        if matches!(key, Key::Named(Named::Escape)) {
            return Some(Msg::HotkeyRecordCancel);
        }
        if matches!(
            key,
            Key::Named(
                Named::Control
                    | Named::Shift
                    | Named::Alt
                    | Named::AltGraph
                    | Named::Super
                    | Named::Meta
            )
        ) {
            return None;
        }
        if let Some(accel) = recorded_accel(&key, modifiers) {
            return Some(Msg::HotkeyRecorded(accel));
        }
        let reason = if modifiers.is_empty() {
            "请搭配 Ctrl / Alt / Shift 等修饰键一起按下"
        } else {
            "该按键不支持绑定，请改用字母、数字、方向键或 F1–F12"
        };
        Some(Msg::Manage(
            crate::ui::manage::ManageUiMsg::HotkeyRecordRejected(reason.into()),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkey::{display_label, parse};
    use iced::keyboard::Modifiers as M;

    #[test]
    fn recorded_chords_match_legacy_accelerator_and_stay_parseable() {
        let cases = [
            (Key::Character("g".into()), M::SHIFT, "Shift+KeyG", "Shift+G"),
            (Key::Character("G".into()), M::CTRL | M::ALT | M::SHIFT, "Ctrl+Alt+Shift+KeyG", "Ctrl+Alt+Shift+G"),
            (Key::Character("1".into()), M::CTRL, "Ctrl+Digit1", "Ctrl+1"),
            (Key::Named(Named::F8), M::CTRL | M::SHIFT, "Ctrl+Shift+F8", "Ctrl+Shift+F8"),
            (Key::Named(Named::ArrowUp), M::ALT, "Alt+ArrowUp", "Alt+Up"),
            (Key::Named(Named::Space), M::CTRL, "Ctrl+Space", "Ctrl+Space"),
        ];
        for (key, mods, accel, label) in cases {
            let got = recorded_accel(&key, mods).unwrap();
            assert_eq!(got, accel);
            parse(&got).expect("recorded chord must register");
            assert_eq!(display_label(&got), label);
        }
    }

    #[test]
    fn modifier_only_and_unbindable_keys_keep_waiting() {
        let keys = [
            (Key::Character("g".into()), M::default()),
            (Key::Character("G".into()), M::default()),
            (Key::Character("!".into()), M::SHIFT),
            (Key::Character("ab".into()), M::CTRL),
            (Key::Named(Named::Escape), M::CTRL),
            (Key::Named(Named::Backspace), M::CTRL),
        ];
        for (key, mods) in keys {
            assert!(recorded_accel(&key, mods).is_none(), "{key:?}");
        }
    }
}
