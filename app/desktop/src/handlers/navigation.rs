//! 导航退栈（6 层 Esc）、来源感知返回（ManageReturn）与离开设置时的草稿/明文收拢。

use iced::Task;

use crate::ui::manage::ManageTab;
use crate::window_form::WindowForm;
use crate::{DesktopApp, Msg};

/// 进入设置子页时的来源记忆：`←` 与 `Esc` 据此决定回到首页、原渠道详情还是设置索引。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ManageReturn {
    #[default]
    Index,
    Home,
    Detail(String),
}

impl DesktopApp {
    /// 切页、关设置、切形态或 Esc 退栈时统一收回各模块的明文、确认条与临时编辑表单。
    pub(super) fn conceal_manage_secrets_and_drafts(&mut self) {
        self.conceal_vault_secret();
        self.conceal_channel_key();
        self.channel_form.delete_confirm = None;
        self.channel_form.custom_delete_confirm = None;
        self.channel_form.ref_picker = None;
        self.channel_form.custom_box_open = false;
        self.vault_delete_pending = None;
        self.vault_clear_editor();
        self.run.clear_confirm = false;
        self.run.hotkey_recording = false;
        self.run.hotkey_reject_hint.clear();
        self.vault_models.detail = None;
        self.vault_models.pending_channel = None;
        self.gateway.conceal_secret();
        self.gateway.rotate_confirm = false;
        self.gateway.unpublish_confirm = None;
        self.gateway.clear_usage_confirm = false;
        self.gateway.model_menu = None;
        self.gateway.editing = None;
        self.gateway.publish_form_open = false;
        self.sync.code_hidden = true;
        self.sync.join_code.clear();
        self.sync.compare_code.clear();
        self.sync.compare_result.clear();
        self.sync.restore_code.clear();
        self.sync.restore_confirm = None;
        self.sync.disconnect_confirm = false;
        self.sync.forget_confirm = None;
        self.sync.rotate_confirm = false;
        self.sync.create_confirm = false;
    }

    /// 设置页头 `←` 或退栈到子页边界时执行来源感知返回。
    pub(super) fn back_from_manage(&mut self) -> Task<Msg> {
        if self.manage_tab == ManageTab::Index {
            self.conceal_manage_secrets_and_drafts();
            self.win.manage_open = false;
            self.manage_return = ManageReturn::Index;
            return Task::none();
        }
        match self.manage_return.clone() {
            ManageReturn::Detail(id) => {
                self.conceal_manage_secrets_and_drafts();
                self.win.manage_open = false;
                self.manage_return = ManageReturn::Index;
                self.open_detail(id)
            }
            ManageReturn::Home => {
                self.conceal_manage_secrets_and_drafts();
                self.win.manage_open = false;
                self.manage_return = ManageReturn::Index;
                Task::none()
            }
            ManageReturn::Index => {
                self.conceal_manage_secrets_and_drafts();
                self.manage_tab = ManageTab::Index;
                Task::none()
            }
        }
    }

    pub(super) fn open_manage_tab(&mut self, tab: ManageTab) -> Task<Msg> {
        let return_target = if !self.win.manage_open && tab == ManageTab::Checkin {
            ManageReturn::Home
        } else {
            ManageReturn::Index
        };
        self.detail_id = None;
        self.show_promo = false;
        self.show_update_card = false;
        let was_non_panel = self.win.form != WindowForm::Panel;
        if was_non_panel {
            self.win.switch_form(WindowForm::Panel, self.cfg.compact_enabled);
        }
        self.show_remote = false;
        self.win.manage_open = true;
        let sel = self.select_manage_tab(tab);
        self.manage_return = return_target;
        if self.win.docked.is_some() && !self.win.dock_open {
            Task::batch([self.update(Msg::DockExpand(self.dock_hover_gen)), sel])
        } else if was_non_panel {
            Task::batch([self.sync_window_size(), sel])
        } else {
            sel
        }
    }

    pub(super) fn select_manage_tab(&mut self, tab: ManageTab) -> Task<Msg> {
        self.conceal_manage_secrets_and_drafts();
        self.manage_tab = tab;
        self.manage_return = ManageReturn::Index;
        if tab == ManageTab::Index {
            self.load_sync_brief()
        } else if tab == ManageTab::Vault {
            Task::batch([
                self.update(Msg::LoadVault),
                self.load_cached_vault_models(),
                self.load_gateway(),
            ])
        } else if tab == ManageTab::Channels {
            Task::batch([self.update(Msg::LoadVault), self.load_key_meta()])
        } else if tab == ManageTab::Checkin {
            self.load_checkin_center()
        } else if tab == ManageTab::Gateway {
            Task::batch([self.update(Msg::LoadVault), self.load_gateway()])
        } else if tab == ManageTab::About {
            self.load_diag_info()
        } else if tab == ManageTab::Sync {
            self.sync.code_hidden = true;
            self.load_sync()
        } else if tab == ManageTab::Commander {
            self.commander_snap = self.commander.status();
            Task::none()
        } else {
            Task::none()
        }
    }

    /// 尝试收起当前设置子页内的确认条或浮出菜单；命中返回 `true`。
    fn dismiss_manage_inner_confirm(&mut self) -> bool {
        if self.channel_form.delete_confirm.take().is_some()
            || self.channel_form.custom_delete_confirm.take().is_some()
            || self.channel_form.ref_picker.take().is_some()
            || self.vault_delete_pending.take().is_some()
            || self.gateway.unpublish_confirm.take().is_some()
            || self.gateway.model_menu.take().is_some()
            || self.sync.restore_confirm.take().is_some()
            || self.sync.forget_confirm.take().is_some()
        {
            return true;
        }
        if self.gateway.rotate_confirm {
            self.gateway.rotate_confirm = false;
            return true;
        }
        if self.gateway.clear_usage_confirm {
            self.gateway.clear_usage_confirm = false;
            return true;
        }
        if self.sync.disconnect_confirm {
            self.sync.disconnect_confirm = false;
            return true;
        }
        if self.sync.rotate_confirm {
            self.sync.rotate_confirm = false;
            return true;
        }
        if self.sync.create_confirm {
            self.sync.create_confirm = false;
            return true;
        }
        if self.run.clear_confirm {
            self.run.clear_confirm = false;
            return true;
        }
        false
    }

    /// 尝试收起当前设置子页内的内联表单或模型详情；命中返回 `true`。
    fn dismiss_manage_inner_form(&mut self) -> bool {
        if self.manage_tab == ManageTab::Vault {
            if self.vault_models.detail.take().is_some() {
                return true;
            }
            if self.vault_form.form_open || self.vault_form.editing.is_some() {
                self.vault_clear_editor();
                return true;
            }
        }
        if self.manage_tab == ManageTab::Gateway
            && (self.gateway.editing.is_some() || self.gateway.publish_form_open)
        {
            self.gateway.editing = None;
            self.gateway.publish_form_open = false;
            return true;
        }
        if self.manage_tab == ManageTab::Channels && self.channel_form.custom_box_open {
            self.channel_form.custom_box_open = false;
            return true;
        }
        false
    }

    /// 6 层 Esc 逐层退栈（由内向外，一次只退一层）：
    /// 1) 快捷键录制；
    /// 2) 远程/优惠全页覆盖层（先退行内重命名）；
    /// 3) 更新提示卡；
    /// 4) 渠道详情弹层（先退订阅日编辑 / 套餐计划表单，含脏草稿二次确认）；
    /// 5) 设置子页（先退确认条/菜单 → 再退内联表单 → 再按 ManageReturn 返回）与设置索引；
    /// 6) 吸附收回与形态退回。
    pub(super) fn escape(&mut self) -> Task<Msg> {
        if self.run.hotkey_recording {
            self.run.hotkey_recording = false;
            return Task::none();
        }
        if self.show_remote {
            if self.remote.renaming.is_some() {
                self.remote.renaming = None;
            } else {
                self.show_remote = false;
            }
            return Task::none();
        }
        if self.show_promo {
            self.show_promo = false;
            return Task::none();
        }
        if self.show_update_card {
            self.show_update_card = false;
            return Task::none();
        }
        if self.detail_id.is_some() {
            if self.detail.sub_end_editing {
                self.detail.sub_end_editing = false;
                self.detail.sub_end_draft.clear();
                return Task::none();
            }
            if self.detail.plan_open {
                if self.guard_dirty_plan("有未保存的计划修改，再按一次 Esc 放弃或点击保存") {
                    return Task::none();
                }
                self.detail.plan_open = false;
                return Task::none();
            }
            self.detail_id = None;
            return Task::none();
        }
        if self.win.manage_open && self.manage_tab != ManageTab::Index {
            if self.dismiss_manage_inner_confirm() {
                return Task::none();
            }
            if self.dismiss_manage_inner_form() {
                return Task::none();
            }
            return self.back_from_manage();
        }
        if self.win.manage_open {
            self.conceal_manage_secrets_and_drafts();
            self.win.manage_open = false;
            self.manage_return = ManageReturn::Index;
            return Task::none();
        }
        if self.win.docked.is_some() && self.win.dock_open {
            self.win.dock_open = false;
            self.dock_collapse_pending = false;
            self.dock_collapse_gen += 1;
            return self.sync_window_size();
        }
        match self.win.form {
            WindowForm::Compact => self.update(Msg::SwitchForm(WindowForm::Panel)),
            WindowForm::Pill => self.update(Msg::SwitchForm(if self.cfg.compact_enabled {
                WindowForm::Compact
            } else {
                WindowForm::Panel
            })),
            WindowForm::Panel => self.update(Msg::SwitchForm(WindowForm::Pill)),
        }
    }
}
