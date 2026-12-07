//! 手机同步页状态：OAuth 码、同步码遮罩、独立找回旧组区、更多选项、载荷预览与频道标签。

#[derive(Debug, Clone)]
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

impl Default for SyncUiState {
    fn default() -> Self {
        Self {
            oauth: None,
            oauth_busy: false,
            join_code: String::new(),
            preview: None,
            load_error: None,
            brief_gen: 0,
            qr_image: None,
            // 默认遮罩同步码与二维码，防止肩窥/截屏泄露主密钥（P2-0）。
            code_hidden: true,
            more_open: false,
            client_id_open: false,
            compare_code: String::new(),
            compare_result: String::new(),
            diag_output: String::new(),
            note: String::new(),
            busy: false,
            recovery_open: false,
            recovery_scanned: false,
            recovery: Vec::new(),
            restore_code: String::new(),
            restore_confirm: None,
            forget_confirm: None,
            rotate_confirm: false,
            interval: String::new(),
            client_id: String::new(),
            disconnect_confirm: false,
            labels: std::collections::HashMap::new(),
            create_confirm: false,
        }
    }
}
