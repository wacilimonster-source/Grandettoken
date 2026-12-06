//! 设置入口图标来自 `app/src/index.html`，预渲染为深色主题的线框图标。

use iced::Element;

use super::ManageTab;
use crate::icons::{png_icon, PngIcon};
use crate::theme::px;
use crate::Msg;

pub(super) fn entry(u: f32, tab: ManageTab) -> Element<'static, Msg> {
    let icon = match tab {
        ManageTab::Channels | ManageTab::Gateway => PngIcon::ManageLayers,
        ManageTab::Models | ManageTab::Promo => PngIcon::ManageSpark,
        ManageTab::Commander | ManageTab::Display => PngIcon::ManageDisplay,
        ManageTab::Checkin => PngIcon::ManageCalendar,
        ManageTab::Run => PngIcon::ManageRefresh,
        ManageTab::Vault => PngIcon::ManageKey,
        ManageTab::Sync => PngIcon::ManageSync,
        ManageTab::About | ManageTab::Index => PngIcon::ManageInfo,
    };
    png_icon(icon, px(15.0, u))
}

pub(super) fn chevron(u: f32) -> Element<'static, Msg> {
    png_icon(PngIcon::ManageChevron, px(12.0, u))
}
