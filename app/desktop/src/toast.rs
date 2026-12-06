//! 全局底部 Toast 浮层（对应原版 `#toast`：2.6 秒自动消失，错误态红框）。

use std::time::{Duration, Instant};

use iced::widget::container;
use iced::{Border, Element, Length};

use crate::theme::{body_px, txt as label, Tokens};

/// 与 `app-core.js::toast` 同一展示时长。
pub const TOAST_MS: u64 = 2600;

#[derive(Debug, Clone)]
pub struct Toast {
    pub id: u64,
    pub message: String,
    pub is_error: bool,
}

#[derive(Debug, Default)]
pub struct ToastQueue {
    pub current: Option<Toast>,
    next_id: u64,
}

impl ToastQueue {
    /// 入队并返回新 Toast 的 id（订阅用 id 派生自动消失定时器）。
    pub fn push(&mut self, message: impl Into<String>, is_error: bool) -> u64 {
        self.next_id += 1;
        self.current = Some(Toast {
            id: self.next_id,
            message: message.into(),
            is_error,
        });
        self.next_id
    }

    pub fn expire(&mut self, id: u64) {
        if self.current.as_ref().map(|t| t.id) == Some(id) {
            self.current = None;
        }
    }

    pub fn deadline(&self) -> Option<(u64, Instant)> {
        self.current
            .as_ref()
            .map(|t| (t.id, Instant::now() + Duration::from_millis(TOAST_MS)))
    }
}

pub fn view<'a>(t: Tokens, u: f32, toast: &'a Toast) -> Element<'a, crate::Msg> {
    let border = if toast.is_error { t.bad } else { t.line2 };
    container(
        label(&toast.message)
            .size(body_px(12.0, u))
            .color(if toast.is_error { t.bad } else { t.tx }),
    )
    .padding([7, 12])
    .max_width(420.0)
    .style(move |_| container::Style {
        background: Some(t.bg2.into()),
        border: Border {
            color: border,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    })
    .width(Length::Shrink)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_expires_only_with_matching_id() {
        let mut q = ToastQueue::default();
        let first = q.push("已保存", false);
        let second = q.push("写盘失败", true);
        q.expire(first);
        assert_eq!(q.current.as_ref().map(|t| t.id), Some(second));
        q.expire(second);
        assert!(q.current.is_none());
    }
}
