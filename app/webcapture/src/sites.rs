//! 各登录模式的默认站点；父进程通常会显式传入同一份规则（源头在 `tokenscope_core::weblogin`）。

use crate::CaptureMode;

pub struct Site {
    pub login_url: &'static str,
    pub success_prefixes: &'static [&'static str],
    pub cookie_urls: &'static [&'static str],
    pub result_prefix: Option<&'static str>,
    pub auth_redirect_prefixes: &'static [&'static str],
}

const WB: Site = Site {
    login_url: "https://www.workbuddy.cn/login?platform=usercenter&state=0&redirect_uri=https%3A%2F%2Fwww.workbuddy.cn%2Fprofile%2Fplans-usage",
    success_prefixes: &[
        "https://www.workbuddy.cn/profile",
        "https://www.workbuddy.cn/console",
        "https://www.codebuddy.cn/profile",
        "https://www.codebuddy.cn/console",
    ],
    cookie_urls: &["https://www.workbuddy.cn/", "https://www.codebuddy.cn/"],
    result_prefix: None,
    auth_redirect_prefixes: &[],
};

const DOUBAO: Site = Site {
    login_url: "https://www.doubao.com/chat/",
    success_prefixes: &["https://www.doubao.com/chat"],
    cookie_urls: &["https://www.doubao.com/"],
    result_prefix: None,
    auth_redirect_prefixes: &[],
};

const QODER: Site = Site {
    login_url: "https://qoder.com/account/usage",
    success_prefixes: &["https://qoder.com/account/usage"],
    cookie_urls: &["https://qoder.com/"],
    result_prefix: None,
    auth_redirect_prefixes: &[],
};

const QODER_CN: Site = Site {
    login_url: "https://qoder.cn/account/usage",
    success_prefixes: &["https://qoder.cn/account/usage"],
    cookie_urls: &["https://qoder.cn/"],
    result_prefix: None,
    auth_redirect_prefixes: &[],
};

const GC: Site = Site {
    login_url: "https://console.cloud.google.com/billing/credits?hl=en",
    success_prefixes: &[],
    cookie_urls: &[],
    result_prefix: Some("https://grandettoken.invalid/google-cloud/"),
    auth_redirect_prefixes: &[
        "https://accounts.google.com/v3/signin/",
        "https://accounts.google.com/signin/",
        "https://accounts.google.com/AccountChooser",
        "https://accounts.google.com/InteractiveLogin",
    ],
};

pub fn site(mode: CaptureMode) -> &'static Site {
    match mode {
        CaptureMode::Workbuddy => &WB,
        CaptureMode::Doubao => &DOUBAO,
        CaptureMode::Qoder => &QODER,
        CaptureMode::QoderCn => &QODER_CN,
        CaptureMode::GoogleCloudLogin | CaptureMode::GoogleCloudRefresh => &GC,
    }
}
