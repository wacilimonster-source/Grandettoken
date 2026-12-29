//! 更新分派（自动按主题拆分的第 2 段；每段只接自己认识的 Msg，其余原样退回）。

use iced::Task;

use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_part2(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            // ── 窗口缩放比：位图图标按它换算物理像素 ──
            Msg::RefreshScaleFactor => iced::window::get_latest()
                .and_then(iced::window::get_scale_factor)
                .map(Msg::ScaleFactor),
            Msg::ScaleFactor(scale_factor) => {
                // 渲染器只会双线性过滤，位图必须先按物理像素重采样，否则缩小出锯齿。
                crate::icons::set_scale_factor(scale_factor);
                Task::none()
            }
            // ── 设置项 ──
            Msg::SetFontScale(scale) => {
                // 只在 save_cfg 的闭包里改配置：否则 prev 快照被污染，写盘失败回滚不回旧字号。
                let task = self.save_cfg(move |c| c.font_scale = scale);
                Task::batch([task, self.sync_window_size()])
            }
            Msg::ToggleAutostart => {
                let on = !self.cfg.autostart;
                // 注册表先写成功再改配置：写失败时开关保持原样，不会出现「界面已开、
                // 实际没生效」。注册表写入很快，用独立线程同步拿结果。
                if let Err(e) = apply_autostart(on) {
                    self.toast(format!("设置开机自启失败：{e}"), true);
                    return Ok(Task::none());
                }
                let expected_gen = self.cfg_gen + 1;
                self.save_cfg(move |c| c.autostart = on).then(move |msg| {
                    let saved = matches!(&msg, Msg::CfgSaved { result: Ok(()), .. });
                    let failed_here = matches!(
                        &msg,
                        Msg::CfgSaved { result: Err(_), gen, .. } if *gen == expected_gen
                    );
                    if saved {
                        Task::batch([
                            Task::done(msg),
                            Task::done(Msg::ShowToast {
                                message: format!("开机自启已{}", if on { "开启" } else { "关闭" }),
                                is_error: false,
                            }),
                        ])
                    } else if failed_here {
                        // 配置落盘失败：把注册表恢复到旧状态，避免与实际启动项不一致。
                        Task::batch([
                            Task::done(msg),
                            Task::perform(
                                async move { crate::autostart::apply(!on).await },
                                |res| match res {
                                    Ok(()) => Msg::Noop,
                                    Err(e) => Msg::ShowToast {
                                        message: format!("开机自启回滚失败：{e}"),
                                        is_error: true,
                                    },
                                },
                            ),
                        ])
                    } else {
                        Task::done(msg)
                    }
                })
            }
            Msg::AgNameDraft(id, value) => {
                let capped: String = value.chars().take(24).collect();
                self.ag_names.insert(id, capped);
                Task::none()
            }
            Msg::AgSaveName(id) => {
                let name: String = self
                    .ag_names
                    .get(&id)
                    .map(|s| s.trim().chars().take(24).collect())
                    .unwrap_or_default();
                let key = id.clone();
                self.save_cfg_local(move |c| {
                    if name.is_empty() {
                        c.antigravity_account_names.remove(&key);
                    } else {
                        c.antigravity_account_names.insert(key.clone(), name);
                    }
                })
            }
            Msg::AgPathDraft(value) => {
                self.ag_path = value;
                Task::none()
            }
            Msg::AgSavePath => {
                let raw = self.ag_path.trim().to_string();
                let path = if raw.is_empty() { None } else { Some(raw) };
                self.save_cfg_and_refresh(move |c| c.antigravity_cli_path = path)
            }
            Msg::AgClearPath => {
                self.ag_path.clear();
                self.save_cfg_and_refresh(|c| c.antigravity_cli_path = None)
            }
            Msg::ToggleCommanderGuide => {
                self.run.commander_guide_open = !self.run.commander_guide_open;
                Task::none()
            }
            Msg::SetHotkey(hk) => self.set_hotkey(hk),
            Msg::HotkeySaved(result) => {
                self.hotkey_saved(result);
                Task::none()
            }
            Msg::ClearHotkey => self.set_hotkey(String::new()),
            Msg::HotkeyRecordToggle => {
                if !self.run.hotkey_pending {
                    self.run.hotkey_recording = !self.run.hotkey_recording;
                    self.run.hotkey_reject_hint.clear();
                }
                Task::none()
            }
            Msg::HotkeyRecordCancel => {
                self.run.hotkey_recording = false;
                self.run.hotkey_reject_hint.clear();
                Task::none()
            }
            Msg::HotkeyRecorded(accel) => {
                if !self.run.hotkey_recording {
                    return Ok(Task::none());
                }
                self.run.hotkey_recording = false;
                self.run.hotkey_reject_hint.clear();
                self.update(Msg::SetHotkey(accel))
            }

            // ── 渠道 ──
            Msg::ToggleChannelHidden(id) => {
                let auto = self
                    .snapshot
                    .channels
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.auto_hidden && c.hidden)
                    .unwrap_or(false);
                let mut hidden = self.cfg.hidden_channels.clone();
                let mut touched = self.cfg.user_touched_channels.clone();
                if !touched.iter().any(|x| x == &id) {
                    touched.push(id.clone());
                }
                if auto || hidden.iter().any(|x| x == &id) {
                    // 自动隐藏的渠道点眼睛是「仍然显示」，不能写进用户主动隐藏名单。
                    hidden.retain(|x| x != &id);
                } else {
                    hidden.push(id);
                }
                self.save_cfg_and_refresh(move |c| {
                    c.hidden_channels = hidden;
                    c.user_touched_channels = touched;
                })
            }
            Msg::ToggleChannelCard(id) => {
                self.toggle_channel_card(id);
                Task::none()
            }
            Msg::ToggleCustomBox => {
                self.channel_form.custom_box_open = !self.channel_form.custom_box_open;
                Task::none()
            }
            Msg::ChannelProbe(id) => self.probe_channel_inline(id),
            Msg::ChannelProbeDone(id, res) => {
                self.channel_form.probing.remove(&id);
                self.channel_form.probes.insert(id, res);
                Task::none()
            }
            Msg::ChannelWebSwitch(id) => self.channel_web_switch(id),
            Msg::ChannelWebLoginDone(id, res) => {
                self.channel_web_login_done(id, res);
                Task::none()
            }
            Msg::ToggleClaimEnabled(id) => self.toggle_claim_enabled(id),
            Msg::ClaimAmountDraft(id, v) => {
                self.channel_form.claim_amount.insert(id, v);
                Task::none()
            }
            Msg::ClaimDaysDraft(id, v) => {
                self.channel_form.claim_days.insert(id, v);
                Task::none()
            }
            Msg::ClaimDateDraft(id, v) => {
                self.channel_form.claim_date.insert(id, v);
                Task::none()
            }
            Msg::SaveClaimConfig(id) => self.save_claim_config(id),
            Msg::ClaimMarkToday(id) => self.claim_mark_today(id),
            Msg::ClaimSetDate(id) => self.claim_set_date(id),
            Msg::ClaimClearManual(id) => self.claim_clear_manual(id),
            Msg::ToggleChannelGrants(id) => self.toggle_channel_grants(id),
            Msg::ChannelGrantsLoaded(id, res) => {
                self.channel_grants_loaded(id, res);
                Task::none()
            }
            Msg::RestoreAllChannels => self.restore_all_channels(),
            Msg::MoveChannel(id, delta) => self.move_channel(id, delta),
            Msg::LoadKeyMeta => self.load_key_meta(),
            Msg::KeyMetaLoaded(hints, links) => {
                self.channel_form.key_hints = hints;
                self.channel_form.key_links = links;
                Task::none()
            }
            Msg::RevealChannelKey(id) => {
                if self.channel_form.revealed.as_ref().map(|(x, _)| x) == Some(&id) {
                    self.conceal_channel_key();
                    return Ok(Task::none());
                }
                self.reveal_channel_key(id)
            }
            Msg::ChannelKeyRevealed(gen, res) => {
                self.reveal_channel_done(gen, res);
                Task::none()
            }
            Msg::HideChannelKey(gen) => {
                if gen == self.channel_form.reveal_gen {
                    self.conceal_channel_key();
                }
                Task::none()
            }
            Msg::CopyChannelKey(id) => self.copy_channel_key(id),
            Msg::SetChannelKeyRef { channel, vault } => self.set_key_ref(channel, vault),
            Msg::ClearChannelKeyRef(id) => self.clear_key_ref(id),
            Msg::ToggleChannelRefPicker(id) => {
                self.channel_form.ref_picker = if self.channel_form.ref_picker.as_deref() == Some(id.as_str()) {
                    None
                } else {
                    Some(id)
                };
                Task::none()
            }
            Msg::ChannelWebLogin(id) => self.channel_web_login(id),
            Msg::DeleteChannelKeyConfirm(id) => {
                self.channel_form.delete_confirm = None;
                self.update(Msg::DeleteChannelKey(id))
            }
            Msg::CancelDeleteChannelKey => {
                self.channel_form.delete_confirm = None;
                Task::none()
            }
            Msg::EditChannelKey(opt) => {
                self.channel_form.editing_key_id = opt;
                Task::none()
            }
            Msg::ChannelKeyDraft(id, v) => {
                self.channel_form.key_drafts.insert(id, v);
                Task::none()
            }
            Msg::SaveChannelKey(id) => self.save_channel_key(id),
            Msg::ChannelKeySaved(id, res) => self.channel_key_saved(id, res),
            Msg::DeleteChannelKey(id) => self.delete_channel_key(id),
            Msg::CustomName(v) => {
                self.channel_form.custom_name = v;
                if self.channel_form.custom_saving_rev.is_some() {
                    self.invalidate_custom_test();
                }
                Task::none()
            }
            Msg::CustomShort(v) => {
                self.channel_form.custom_short = v;
                if self.channel_form.custom_saving_rev.is_some() {
                    self.invalidate_custom_test();
                }
                Task::none()
            }
            Msg::CustomColor(v) => {
                self.channel_form.custom_color = v;
                if self.channel_form.custom_saving_rev.is_some() {
                    self.invalidate_custom_test();
                }
                Task::none()
            }
            Msg::CustomUrl(v) => {
                self.channel_form.custom_url = v;
                self.invalidate_custom_test();
                Task::none()
            }
            Msg::CustomMethod(v) => {
                self.channel_form.custom_method = v;
                self.invalidate_custom_test();
                Task::none()
            }
            Msg::CustomBody(v) => {
                self.channel_form.custom_body = v;
                self.invalidate_custom_test();
                Task::none()
            }
            Msg::CustomPath(v) => {
                self.channel_form.custom_path = v;
                self.invalidate_custom_test();
                Task::none()
            }
            Msg::CustomScale(v) => {
                self.channel_form.custom_scale = v;
                self.invalidate_custom_test();
                Task::none()
            }
            Msg::CustomUnit(v) => {
                self.channel_form.custom_unit = v;
                self.invalidate_custom_test();
                Task::none()
            }
            Msg::CustomProbeUrl(v) => {
                self.channel_form.custom_probe_url = v;
                self.invalidate_custom_test();
                Task::none()
            }

            // ── 签到 ──
            Msg::ToggleCheckinEnabled(id) => {
                let mut entry = self.cfg.checkin.get(&id).cloned().unwrap_or_default();
                entry.enabled = !entry.enabled;
                let val = entry.enabled;
                self.save_cfg_and_refresh(move |c| {
                    c.checkin.entry(id).or_default().enabled = val;
                })
            }
            Msg::ToggleCheckinAuto(id) => {
                let mut entry = self.cfg.checkin.get(&id).cloned().unwrap_or_default();
                entry.auto = !entry.auto;
                let val = entry.auto;
                self.save_cfg(move |c| {
                    c.checkin.entry(id).or_default().auto = val;
                })
            }
            Msg::SetCheckinFilter(id) => {
                self.checkin_filter = id;
                self.run.ck_hist_limit = 20;
                Task::none()
            }
            Msg::SetCheckinActFilter(v) => {
                self.run.ck_act_filter = v;
                Task::none()
            }
            Msg::ToggleCheckinSection(sec) => {
                self.toggle_checkin_section(sec);
                Task::none()
            }
            Msg::CheckinLogin(id) => self.checkin_login(id),
            Msg::LoadCheckinCenter => self.load_checkin_center(),
            Msg::CheckinCenterLoaded(res) => {
                self.handle_checkin_loaded(res);
                Task::none()
            }
            Msg::CheckinNow(id) => self.sign_checkin(id),
            Msg::CheckinAll => self.sign_all_checkins(),
            Msg::CheckinDone(res) => {
                self.checkin_busy = None;
                self.cfg.checkin = self.runtime.get_config().checkin;
                match res {
                    Ok(m) => {
                        self.checkin_note = m.clone();
                        self.toast(m, false);
                    }
                    Err(e) => {
                        self.checkin_note = e.clone();
                        self.toast(e, true);
                    }
                }
                Task::batch([self.update(Msg::LoadCheckinCenter), self.update(Msg::RefreshNow)])
            }
            other => return Err(other),
        })
    }
}

/// 注册表写入必须先于配置生效；用独立线程跑短生命周期运行时同步取结果，
/// 写入很快，失败时调用方可以保持 `cfg.autostart` 不变。
fn apply_autostart(on: bool) -> Result<(), String> {
    std::thread::Builder::new()
        .name("gt-autostart".into())
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("初始化开机自启任务失败：{e}"))?
                .block_on(crate::autostart::apply(on))
        })
        .map_err(|e| format!("启动开机自启任务失败：{e}"))?
        .join()
        .map_err(|_| "开机自启任务异常退出".to_string())?
}
