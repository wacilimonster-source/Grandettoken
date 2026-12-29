//! 详情弹层的展开状态与消息（按需加载台账/到账/试打，避免轮询加压）。

use std::collections::HashSet;

use tokenscope_core::fetch::ProbeReport;
use tokenscope_core::grants::Grant;
use tokenscope_core::store::ChangeEntry;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum LoadState {
    #[default]
    Idle,
    Loading,
    Done,
    Failed(String),
}

impl LoadState {
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexTab {
    Advice,
    Plan,
    Basis,
}

impl CodexTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Advice => "建议",
            Self::Plan => "计划",
            Self::Basis => "依据",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlanDraft {
    pub start: String,
    pub end: String,
    pub rate: String,
    pub short_capacity: String,
    pub deadline: String,
    pub weekly_only: bool,
}

impl Default for PlanDraft {
    fn default() -> Self {
        Self {
            start: "09:00".into(),
            end: "19:00".into(),
            rate: String::new(),
            short_capacity: String::new(),
            deadline: String::new(),
            weekly_only: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct DetailState {
    pub ledger: Vec<ChangeEntry>,
    pub ledger_state: LoadState,
    pub ledger_all: bool,
    pub grants: Vec<Grant>,
    pub grants_state: LoadState,
    pub grants_all: bool,
    pub probe: Option<ProbeReport>,
    pub probing: bool,
    pub expiry_all: bool,
    pub codex_tab: CodexTab,
    /// 7 档消耗速度试算滑块；None = 用后端建议值。
    pub codex_speed: Option<usize>,
    pub need_kind: String,
    pub need_amount: Option<f64>,
    pub need_at: Option<i64>,
    /// 最近一次成功落盘的需求，写失败时回滚到它。
    pub need_saved: (String, Option<f64>, Option<i64>),
    pub sub_end_editing: bool,
    pub sub_end_draft: String,
    pub sub_end_clearing: bool,
    pub codex_advice_min: i64,
    pub plan_open: bool,
    pub plan_draft: PlanDraft,
    pub plan_saved: Option<PlanDraft>,
    pub plan_dirty: bool,
    pub plan_discard_armed: bool,
    pub plan_rev: u64,
    /// 已落盘的整套计划（含采样历史），保存时在这个基础上改。
    pub plan_settings: crate::ui::detail::quota_plan_data::PlanSettings,
    /// 保存前的整套计划，写盘失败时回滚。
    pub plan_prev_settings: Option<crate::ui::detail::quota_plan_data::PlanSettings>,
    pub gc_busy: bool,
    pub qoder_logging: bool,
    pub ag_open_groups: HashSet<String>,
    pub ag_models_open: bool,
    pub checkin_state: Option<tokenscope_runtime::checkin::CheckinState>,
}

impl DetailState {
    pub fn reset_for_channel(&mut self, channel_id: &str) {
        self.ledger.clear();
        self.ledger_state = LoadState::Idle;
        self.ledger_all = false;
        self.grants.clear();
        self.grants_state = LoadState::Idle;
        self.grants_all = false;
        self.probe = None;
        self.probing = false;
        self.expiry_all = false;
        self.codex_tab = CodexTab::Advice;
        self.codex_speed = None;
        self.need_kind = "patient".into();
        self.need_amount = None;
        self.need_at = None;
        self.need_saved = ("patient".into(), None, None);
        self.sub_end_editing = false;
        self.sub_end_draft.clear();
        self.sub_end_clearing = false;
        self.codex_advice_min = 0;
        self.plan_open = false;
        self.plan_dirty = false;
        self.plan_discard_armed = false;
        self.plan_rev = 0;
        self.qoder_logging = false;
        self.ag_open_groups.clear();
        self.ag_models_open = false;
        self.checkin_state = None;
        let _ = channel_id;
    }
}

impl Default for CodexTab {
    fn default() -> Self {
        Self::Advice
    }
}

#[derive(Debug, Clone)]
pub enum DetailMsg {
    LoadLedger(String),
    /// 带回发起时的渠道 id，迟到的结果不能写进已切换的详情。
    LedgerLoaded(String, Result<Vec<ChangeEntry>, String>),
    ToggleLedgerAll,
    LoadGrants(String),
    GrantsLoaded(String, Result<Vec<Grant>, String>),
    ToggleGrantsAll,
    ToggleExpiryAll,
    RunProbe(String),
    ProbeDone(String, Result<ProbeReport, String>),
    DismissProbe,
    SetCodexTab(CodexTab),
    SetCodexSpeed(Option<usize>),
    BeginSubEndEdit,
    SubEndDraft(String),
    SaveSubEnd(String),
    ClearSubEnd(String),
    CancelSubEndEdit,
    ProfileSaved(Result<(), String>),
    NeedSaved(Result<(), String>),
    SetCodexNeed(String),
    SetCodexAmount(f64),
    TogglePlanForm,
    PlanStart(String),
    PlanEnd(String),
    PlanRate(String),
    PlanShortCapacity(String),
    PlanDeadline(String),
    TogglePlanWeeklyOnly,
    SavePlan,
    GcLogin,
    GcLoginDone(Result<(), String>),
    GcDisconnect,
    GcBusyDone(Result<(), String>),
    PlanSaved(u64, PlanDraft, Result<(), String>),
    RevertPlan,
    ProfileLoaded(Result<tokenscope_core::codex_reset::Profile, String>),
    QoderLogin(String),
    QoderLoginDone(Result<(), String>),
    ToggleAgGroup(String),
    ToggleAgModels,
}
