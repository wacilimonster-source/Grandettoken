//! 手机同步页状态：OAuth 码、同步码遮罩、独立找回旧组区、更多选项、载荷预览与频道标签。

#[derive(Debug, Clone, Default)]
pub struct SyncUiState {
    pub oauth: Option<tokenscope_core::sync::device_flow::OAuthStart>,
    pub oauth_busy: bool,
    pub join_code: String,
    pub preview: Option<tokenscope_runtime::sync_flow::SyncPreview>,
    pub load_error: Option<String>,
    pub brief_gen: u64,
    /// 二维码像素（image 句柄），与同步码一起更新；SVG 在 Iced 里不按尺寸预留布局。
    pub qr_image: Option<iced::widget::image::Handle>,
    pub code_hidden: bool,
    pub more_open: bool,
    pub client_id_open: bool,
    pub compare_code: String,
    pub compare_result: String,
    pub diag_output: String,
    pub note: String,
    pub busy: bool,
    pub recovery_open: bool,
    pub recovery_scanned: bool,
    pub recovery: Vec<String>,
    pub restore_code: String,
    /// `(gist_id, code)`：二次确认待恢复目标。
    pub restore_confirm: Option<(Option<String>, Option<String>)>,
    pub forget_confirm: Option<String>,
    pub rotate_confirm: bool,
    pub interval: String,
    pub client_id: String,
    pub disconnect_confirm: bool,
    pub labels: std::collections::HashMap<String, String>,
    pub create_confirm: bool,
}
