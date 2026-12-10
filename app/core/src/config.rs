//! 应用设置。存 SQLite 的 settings 表,单条 JSON。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 申请制额度渠道的规则(4SAPI 这类:定期申请,把余额补到固定上限)。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClaimConfig {
    pub enabled: bool,
    /// 单次额度:申请后余额补到这个数,同时也是剩余百分比的分母
    /// (接口给的累计发放只增不减,拿它当分母会越算越低,没有决策价值)
    pub amount: f64,
    /// 两次申请之间至少间隔多少天(用户口径:超过 2 周可再申请)
    pub min_interval_days: i64,
    /// 手动修正的上次申请时间(unix 秒);None = 完全用自动检测
    pub manual_last_at: Option<i64>,
    /// 手动值写入的时刻。自动检测到比它更晚的一次跳升 = 又申请了一次,自动值接管
    pub manual_set_at: Option<i64>,
}

impl Default for ClaimConfig {    fn default() -> Self {
        Self {
            enabled: false,
            amount: 200.0,
            min_interval_days: 14,
            manual_last_at: None,
            manual_set_at: None,
        }
    }
}

impl ClaimConfig {
    /// 4SAPI 是典型的申请制渠道,默认开启;其他渠道默认关,需要时在设置里打开
    pub fn for_channel(id: &str) -> Self {
        Self {
            enabled: id == "4sapi",
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// 面板展开时的轮询间隔。查询余额不消耗 token,这四个接口都是账务接口,
    /// 所以可以放心高频轮询,唯一约束是对方的限流礼貌性。
    pub active_interval_sec: u64,
    /// 折叠 / 托盘态
    pub idle_interval_sec: u64,
    /// 连续失败后的退避间隔
    pub backoff_interval_sec: u64,
    /// 剩余百分比低于此值标黄
    pub warn_percent: f64,
    /// 低于此值标红
    pub crit_percent: f64,
    /// 胶囊停留秒数(设计附录 B:默认 12)。原写死 8 秒,做得可配。
    pub pill_dwell_sec: u64,
    /// 「用掉还是剩余」:百分比型的大数字看剩余(默认)还是已用。四处同源。
    pub show_used: bool,
    /// 非颜色模式:状态同时写成文字(正常 / 预警 / 告急 / 陈旧),
    /// 不靠颜色单独承重 —— 红绿色觉异常的用户只读数字是读不到"这是告警"的(D12)。
    pub text_tone: bool,
    /// 「余额底线」(元):充值型渠道低于它就算需要动作。
    ///
    /// 为什么必须有:没有分母的充值型渠道算不出比例,而"算不出"曾经被当成"健康"
    /// —— 于是"只剩 ¥0.03"长期显示绿点、排在还剩 ¥88 的渠道后面(产品设计 D02)。
    /// 有了底线,金额型永远能参与"最紧"的评选。默认 ¥10(`view::DEFAULT_MONEY_FLOOR`)。
    pub money_floor: f64,
    /// 超过多少秒没取到新数据就算「陈旧」(四种形态都要能看出这是旧快照)。
    /// 0 或负 = 用 `view::DEFAULT_STALE_SEC`。
    pub stale_after_sec: i64,
    /// 全局快捷键(显示/隐藏面板),Tauri accelerator 格式如 "Alt+KeyG";
    /// 空串 = 不注册。老配置缺字段时兜成空,不会抢占别人的热键。(显示/隐藏面板),Tauri accelerator 格式如 "Alt+KeyG";
    /// 空串 = 不注册。老配置缺字段时兜成空,不会抢占别人的热键。
    pub hotkey: String,
    pub autostart: bool,
    pub hibernate_webview_on_hide: bool,
    /// 置顶(全局开关)。折叠形态没有置顶按钮,所以置顶状态要能持久化;
    /// 面板的 📌 按钮与设置项共用这一个值,避免两处状态打架。
    pub always_on_top: bool,
    /// panel | compact | pill(贴边不是独立形态,是这三种形态之上的吸附态)
    pub form: String,
    /// 是否启用紧凑条(380×46)。**默认关**(2026-10-23 用户裁决):
    /// 关掉后顶栏不显示「紧凑」按钮、Ctrl+2 无效、Esc 只在面板与胶囊之间切换。
    /// 老配置缺字段时由 serde default 兜成 false,不写迁移脚本。
    pub compact_enabled: bool,
    /// percent | balance | dayUsage | urgency | custom
    ///
    /// `urgency`(五桶紧迫度)是新默认;老配置里的 `percent` 在
    /// `view::ViewInput::from_cfg` 那一层被当成 `urgency` 读 —— 不必改写用户文件。
    pub sort: String,
    /// 字号档位:md(标准) | lg(大) | xl(特大)。倍率映射在前端(FS_U),
    /// 这里只存档位本身 —— 老配置缺字段时 serde default 兜成 md,行为不变。
    pub font_scale: String,
    /// 主题:dark(深石墨) | light(暖雾白)。老配置缺字段兜成 dark;
    /// 非法值在 sanitize 里回退,不让一个手改的字符串把界面染成空白。
    pub theme: String,
    /// 面板布局:single(单列) | double(宽窗双列) | thumbnail(窄窗双列缩略)。
    /// 固定尺寸随字号倍率缩放。
    pub panel_layout: String,
    /// 胶囊形态固定显示哪些渠道(按顺序轮播);空 = 自动显示最紧张的一个
    pub pill_channels: Vec<String>,
    /// 被隐藏的渠道 id:主面板不显示、**不发请求**(App 型也不再读本机登录凭据),
    /// 快照历史保留,随时可恢复。serde default 保证老配置自动兼容。
    pub hidden_channels: Vec<String>,
    /// 用户**显式动过眼睛**的渠道 id。
    ///
    /// 只为一件事存在:让"没凭据就自动隐藏"这类自动行为在用户表态之后彻底让位。
    /// 自动隐藏是"你还没装,先别占一行";用户点了眼睛就是"我知道,我要看" ——
    /// 之后再自动藏起来就是跟人对着干。
    ///
    /// 与 `hidden_channels` 分开记:那是用户的**结论**,这是"用户是否表过态"。
    /// 混在一起会让"自动隐藏"和"用户隐藏"再也分不开,恢复逻辑必然出错。
    pub user_touched_channels: Vec<String>,
    /// 申请制额度规则:渠道 id -> 规则
    pub claim_channels: HashMap<String, ClaimConfig>,
    /// 「自定义排序」下的渠道顺序(渠道 id 数组);未列入的渠道附在末尾
    pub channel_order: Vec<String>,
    /// 拖到屏幕边缘自动吸附。**默认关** —— 挂件随手放在哪里都可能,自动吸附
    /// 会让人措手不及(往右上角一拖就变成一条竖条),所以做成显式开启。
    pub dock_enabled: bool,
    /// 是否自动检查更新。关掉后只能靠管理页里的「检查更新」按钮手动触发。
    pub auto_check_update: bool,
    /// 托盘图标直接画余额概览数(74 / 1.2k / 82,底色=状态色)。
    /// 默认开，关闭后显示品牌图标。
    pub tray_show_number: bool,
    /// 红色告急的状态点做 2s 一次的红晕呼吸 —— 全产品唯一允许的自我循环动画,
    /// 挂件 7×24 常开,循环即噪点,所以**默认关**,由设置里显式打开。
    pub alert_pulse: bool,
    /// 上次检查更新的 unix 秒。自动检查的节流依据(24 小时一次),
    /// 检查失败也写它 —— 不让网络故障变成重试风暴。
    pub last_check_at: Option<i64>,
    /// 用户在更新提示里选了「跳过此版本」的版本号。等于它就不提示。
    pub skipped_version: Option<String>,
    /// 主窗口左上角物理坐标。拖停后由前端回写、setup 时恢复并夹回屏幕 ——
    /// 之前每次开机/更新都落回系统级联位,配合 skipTaskbar 用户会"找不到挂件"
    /// (扫描报告 O-6)。None = 从没存过,按配置文件的默认摆放。
    pub win_x: Option<i32>,
    pub win_y: Option<i32>,
    /// 写进客户端的 4SAPI 入口(如 `https://4sapi.com/v1`)。None = 用挂件实测可用的域名。
    /// 用户手配的三个客户端里写的是三个不同域名(.org/.cn/.com),所以这里显式可配。
    pub model_base_url: Option<String>,
    /// 模型页价格口径用的分组。None = 站点 auto_groups 的首个(「一key官方中转全模型」)。
    /// 分组是**站点声明**的倍率,我们只负责照它折算,不替用户猜分组。
    pub model_group: Option<String>,
    /// 模型页是否显示全部类型。默认关 = 只显示能当编码/对话模型用的(排掉图像/视频/音频/向量)。
    pub model_show_all: bool,
    /// 每日签到(Trae / WorkBuddy / Qoder):渠道 id → 配置。
    ///
    /// **默认开**(2026-10-20 用户裁决):首次装上就直接每天自动领,不用先去点一次。
    /// 关掉后一个请求都不发(与 `hidden_channels` 同口径)。
    pub checkin: HashMap<String, crate::checkin::CheckinCfg>,
    /// 签到出问题时要不要提示。成功的静默,只有需要用户动手时才提示(裁决 6A)。
    /// 系统通知要额外引一个通知插件,当前没引;现在走"面板里常驻一条警告"
    /// (run_checkin 在 needs_user 时 emit `checkin-alert`),这个开关先管住那条提示。
    pub checkin_notify: bool,
    /// 跌破红线时发一条系统通知(裁决 3A)。**默认开**,但克制到只有一种触发:
    /// 跌破的那一刻响一次、一天最多一次、回弹后再跌破才再响 —— 与签到
    /// "成功静默、只在要你动手时说话"同一套哲学。
    pub notify_on_crit: bool,
    /// 提示音(签到结果 / 跌破红线两声)。**默认关**(裁决 8A):声音天然扰人,
    /// 由用户显式打开;打开后也只有这两个事件会响,没有音效商店。
    pub sound_on: bool,
    /// 自定义渠道(裁决 6A):用户自己接进来的取数地址 + 字段路径。
    /// 密钥不进这里 —— 它在 Windows 凭据管理器,账户名就是渠道 id。
    pub custom_channels: Vec<crate::custom::CustomChannel>,
    /// 单击胶囊弹出"抬升卡片"速览(今日 / 最紧 / 签到)。默认开 —— 这是
    /// "不展开面板看一眼"的最低成本方式;关掉后单击胶囊无动作(▲ 仍展开面板)。
    pub peek_on_click: bool,
    /// 「详细日志」:连**成功**的请求也落盘。**默认关**。
    ///
    /// 默认档只记失败与现场 —— 那覆盖了绝大多数问题,而且日志量可控。
    /// 排查"余额数字不对"这类必须看成功响应的问题时才打开。
    /// 打开后日志量大得多(挂件最坏情况一天上万次请求),所以默认关。
    pub diag_verbose: bool,
    /// MiniMax 令牌托管(2026-11-13 用户裁决):临近过期自动续期,并把轮换后的
    /// 新令牌对原子回写进 MiniMax Code 客户端的 auth.json(保留 generation)。
    /// **默认开** —— 关掉即只读模式:不刷新也不回写,令牌过期后渠道显示
    /// "需重新登录",要靠打开官方客户端续期。只读模式必须连刷新一起停
    /// (刷新消费了轮换却不回写,会把客户端的链作废),见 `crate::minimax`。
    pub minimax_writeback: bool,
    /// Desktop Commander 代理开关持久化(2026-12-10 用户裁决:**新装默认关**,
    /// 按用户最后一次显式启动/停止自动记住,下次启动保持当前开/关)。
    /// 高权限能力(可访问当前用户文件与终端);配置损坏回落默认值时不自启。
    pub commander_autostart: bool,
    /// 本地模型网关开关持久化(2026-12-10 用户裁决:**新装默认关**,
    /// 按用户最后一次显式启动/停止自动记住,下次启动保持当前开/关)。
    /// 配置损坏回落默认值时不自启。
    pub gateway_autostart: bool,
    /// 同步到手机：总开关。默认关；开启后按 `syncPublishIntervalSec` 发布。
    pub sync_enabled: bool,
    /// 同步到手机：是否附带 PC 端远程访问链接（ZCode / Antigravity）。默认关。
    #[serde(default)]
    pub sync_remote_links: bool,
    /// 中继类型。v1 只有 "gist"。
    pub sync_relay_kind: String,
    /// Gist ID（32 位十六进制）。None = 还没建组。
    pub sync_relay_id: Option<String>,
    /// 本机写入者 ID（`s_` + 32 hex）。复制安装目录后必须重新生成。
    pub sync_source: Option<String>,
    /// 密钥代数。新组从 0 开始；轮换时新建组，不做循环递增。
    pub sync_key_epoch: u8,
    /// 发布间隔（秒）。内容哈希不变时不写入。
    pub sync_publish_interval_sec: u64,
    /// 要发布的渠道 id；空 = 全部非隐藏渠道。
    pub sync_channels: Vec<String>,
    /// 自定义渠道 id → 统一同步平台标签。同标签跨机合并。
    pub sync_platform_labels: HashMap<String, String>,
    /// 最近一次成功上传的 unix 秒。
    pub sync_last_upload_at: Option<i64>,
    /// 最近一次发布失败的稳定错误码 + 简短说明（不含响应体/密钥）。
    pub sync_last_error: Option<String>,
    pub sync_last_error_at: Option<i64>,
    /// 限流退避截止（unix 秒）。到点前后台不再自动发布。
    pub sync_next_allowed_at: Option<i64>,
    /// 桌面 OAuth App 的公开 client_id。维护者注册后可编译进包，也可在配置里覆盖（开发用）。
    pub sync_oauth_client_id: Option<String>,
    /// 已连接 GitHub 账号的 login / id（非密钥，仅用于本机状态展示）。
    pub sync_github_login: Option<String>,
    pub sync_github_user_id: Option<i64>,
    /// Antigravity `agy` CLI 可选自定义路径（留空则自动探测 `%LOCALAPPDATA%\agy\bin\agy.exe` / `PATH`）。
    pub antigravity_cli_path: Option<String>,
    pub antigravity_account_names: HashMap<String, String>,
}

/// 签到渠道的出厂配置:**全部默认开**(2026-10-20 用户裁决)。
///
/// 表从 `checkin::CHECKINS` 现取,而不是在这里另抄一份渠道 id ——
/// 以后加渠道时"忘了默认开"这种漏配就不会发生。
///
/// 只在**新装**(库里没有 config 这一行)时生效:老用户已有的配置整份照读,
/// 不会被这里覆盖(所以升级不会把用户关掉的开关又打开)。
fn default_checkins() -> HashMap<String, crate::checkin::CheckinCfg> {
    crate::checkin::CHECKINS
        .iter()
        .map(|d| {
            (
                d.id.to_string(),
                crate::checkin::CheckinCfg {
                    enabled: true,
                    auto: true,
                    ..Default::default()
                },
            )
        })
        .collect()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            active_interval_sec: 60,
            idle_interval_sec: 300,
            backoff_interval_sec: 900,
            warn_percent: 40.0,
            crit_percent: 15.0,
            text_tone: false,
            pill_dwell_sec: 12,
            show_used: false,
            money_floor: crate::view::DEFAULT_MONEY_FLOOR,
            stale_after_sec: crate::view::DEFAULT_STALE_SEC,
            hotkey: String::new(),
            autostart: false,
            hibernate_webview_on_hide: true,
            always_on_top: true,
            form: "panel".into(),
            compact_enabled: false,
            sort: "custom".into(),
            font_scale: "lg".into(),
            theme: "dark".into(),
            panel_layout: "single".into(),
            pill_channels: Vec::new(),
            hidden_channels: Vec::new(),
            user_touched_channels: Vec::new(),
            claim_channels: HashMap::from([(
                "4sapi".to_string(),
                ClaimConfig::for_channel("4sapi"),
            )]),
            channel_order: Vec::new(),
            dock_enabled: false,
            auto_check_update: true,
            tray_show_number: true,
            alert_pulse: false,
            last_check_at: None,
            skipped_version: None,
            win_x: None,
            win_y: None,
            model_base_url: None,
            model_group: None,
            model_show_all: false,
            checkin: default_checkins(),
            checkin_notify: true,
            notify_on_crit: true,
            sound_on: false,
            custom_channels: Vec::new(),
            peek_on_click: true,
            diag_verbose: false,
            minimax_writeback: true,
            commander_autostart: false,
            gateway_autostart: false,
            sync_enabled: false,
            sync_remote_links: false,
            sync_relay_kind: "gist".into(),
            sync_relay_id: None,
            sync_source: None,
            sync_key_epoch: 0,
            sync_publish_interval_sec: 60,
            sync_channels: Vec::new(),
            sync_platform_labels: HashMap::new(),
            sync_last_upload_at: None,
            sync_last_error: None,
            sync_last_error_at: None,
            sync_next_allowed_at: None,
            sync_oauth_client_id: None,
            sync_github_login: None,
            sync_github_user_id: None,
            antigravity_cli_path: None,
            antigravity_account_names: HashMap::new(),
        }
    }
}

impl Config {
    /// 唯一的读取入口。三条口径分开:库里没这行 = 新装,返回默认;    /// 有但解析失败 = 返回 Err,调用方沿用上次成功的配置 —— 绝不能
    /// unwrap_or_default 把隐藏渠道静默解除隐藏(扫描报告 P2-11);
    /// 读不出这一行(库损坏 / IO 错)= 同样返回 Err(P2-5,以前被 `.ok()` 折叠成"没这行")。
    ///
    /// 以前这里还有一个 `load()`(坏了就静默回落默认值)—— 全库零调用者,
    /// 但任何后来者顺手一用就把用户的隐藏清单与签到开关清零,故删除(P3-12)。
    pub fn try_load(store: &crate::store::Store) -> Result<Self, String> {
        match store.get_setting("config")? {
            None => Ok(Self::default()),
            Some(s) => {
                let mut c: Self =
                    serde_json::from_str(&s).map_err(|e| format!("配置解析失败: {e}"))?;
                c.sanitize();
                Ok(c)
            }
        }
    }

    /// 配置是库里的一行 JSON,可能被旧版本写过、也被人手工编辑过。把数值收进
    /// "还能正常工作"的区间:0 秒间隔会把轮询变成忙循环、warn < crit 会让状态色
    /// 永远一个样、NaN 的额度会让百分比分母塌掉(报告 P3-15)。
    /// 只夹取值,不改用户的意图(开了的开关不会因此被关掉)。
    pub fn sanitize(&mut self) {
        // MiniMax 托管开关随配置加载同步给凭据层(try_load 必经之路;旧配置缺字段
        // 时 serde default 补 true,与出厂口径一致)
        crate::minimax::set_writeback_enabled(self.minimax_writeback);
        self.active_interval_sec = self.active_interval_sec.clamp(15, 3600);
        self.idle_interval_sec = self.idle_interval_sec.clamp(30, 7200);
        self.backoff_interval_sec = self.backoff_interval_sec.clamp(60, 7200);
        self.warn_percent = self.warn_percent.clamp(1.0, 100.0);
        self.crit_percent = self.crit_percent.clamp(0.5, 100.0).min(self.warn_percent);
        for c in self.claim_channels.values_mut() {
            if !c.amount.is_finite() || c.amount <= 0.0 {
                c.amount = 200.0;
            }
            c.min_interval_days = c.min_interval_days.clamp(1, 365);
        }
        if !matches!(self.font_scale.as_str(), "md" | "lg" | "xl") {
            self.font_scale = "lg".into();
        }
        if self.theme != "light" {
            self.theme = "dark".into();
        }
        if !matches!(self.panel_layout.as_str(), "double" | "thumbnail") {
            self.panel_layout = "single".into();
        }
        if self.form != "compact" && self.form != "pill" {
            self.form = "panel".into();
        }
        if !matches!(self.sort.as_str(), "balance" | "dayUsage" | "percent" | "urgency" | "custom") {
            self.sort = "custom".into();
        }
        if self.sync_relay_kind != "gist" {
            self.sync_relay_kind = "gist".into();
        }
        self.sync_publish_interval_sec = self.sync_publish_interval_sec.clamp(30, 3600);
        if let Some(id) = &self.sync_relay_id {
            if !crate::sync::code::valid_gist_id(id) {
                self.sync_relay_id = None;
            }
        }
        if let Some(source) = &self.sync_source {
            if crate::sync::crypto::normalize_source(source).is_none() {
                self.sync_source = None;
            }
        }
        self.sync_channels.retain(|id| !id.trim().is_empty());
        self.sync_channels.sort();
        self.sync_channels.dedup();
        self.sync_platform_labels.retain(|k, v| {
            !k.trim().is_empty() && !v.trim().is_empty() && v.chars().count() <= 40
        });
        if let Some(e) = &self.sync_last_error {
            let clean: String = e
                .chars()
                .filter(|c| !c.is_control())
                .take(200)
                .collect();
            self.sync_last_error = if clean.trim().is_empty() {
                None
            } else {
                Some(clean)
            };
        }
        self.sync_oauth_client_id = clean_short(self.sync_oauth_client_id.take(), 64);
        self.sync_github_login = clean_short(self.sync_github_login.take(), 40);
        self.antigravity_cli_path = clean_short(self.antigravity_cli_path.take(), 260);
        self.antigravity_account_names.retain(|id, name| {
            *name = name.trim().chars().filter(|c| !c.is_control()).take(24).collect();
            crate::antigravity_accounts::account_id(id).is_some() && !name.is_empty()
        });
        if self.sync_github_user_id.map_or(false, |id| id <= 0) {
            self.sync_github_user_id = None;
        }
        if self.sync_next_allowed_at.map_or(false, |t| t <= 0) {
            self.sync_next_allowed_at = None;
        }
        // 升级后新增的签到渠道要补进表里(否则老用户永远看不到它的开关)。
        // **只补缺的,不动已有的**:用户显式关掉的渠道必须保持关着 ——
        // 整表覆盖会把它们又打开,那是"擅自改用户设置"。
        for d in crate::checkin::CHECKINS {
            self.checkin.entry(d.id.to_string()).or_insert_with(|| {
                crate::checkin::CheckinCfg {
                    enabled: true,
                    auto: true,
                    ..Default::default()
                }
            });
        }
    }

    pub fn save(&self, store: &crate::store::Store) -> Result<(), String> {
        let json = serde_json::to_string(self).map_err(|e| e.to_string())?;
        store.set_setting("config", &json)
    }
}

fn clean_short(value: Option<String>, max: usize) -> Option<String> {
    value
        .map(|s| {
            s.trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(max)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{ClaimConfig, Config};

    /// 老库里的 settings JSON 没有 pillChannels 字段,必须能按默认值加载
    /// (容器上的 serde default 保证前向兼容),否则升级后配置整体读不出来。
    #[test]
    fn old_config_without_pill_channels_still_loads() {
        let old = r#"{"activeIntervalSec":60,"idleIntervalSec":300,"backoffIntervalSec":900,
            "warnPercent":40.0,"critPercent":15.0,"notify":true,"autostart":false,
            "collapseOnBlur":false,"form":"compact","sort":"percent"}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert!(c.pill_channels.is_empty());
        assert!(c.hibernate_webview_on_hide);
        assert_eq!(c.form, "compact");
        // 老配置没有 fontScale:默认「大」,不能报错也不能变空串
        assert_eq!(c.font_scale, "lg");
        // 老配置没有 hiddenChannels:默认全部显示
        assert!(c.hidden_channels.is_empty());
        // 老配置没有 alertPulse:呼吸动画默认关
        assert!(!c.alert_pulse);
        // 老配置没有 theme:默认深石墨,不能变成空串
        assert_eq!(c.theme, "dark");
        // 老配置没有 panelLayout:默认单行窗
        assert_eq!(c.panel_layout, "single");
    }

    #[test]
    fn theme_is_sanitized_and_light_roundtrips() {
        let mut c = Config::default();
        c.theme = "light".into();
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.theme, "light");

        let mut bad = Config::default();
        bad.theme = "midnight".into();
        bad.sanitize();
        assert_eq!(bad.theme, "dark", "非法主题必须回退,不能让界面没有令牌");

        let mut layout = Config::default();
        layout.panel_layout = "double".into();
        layout.sanitize();
        assert_eq!(layout.panel_layout, "double");
        layout.panel_layout = "thumbnail".into();
        layout.sanitize();
        let back: Config = serde_json::from_str(&serde_json::to_string(&layout).unwrap()).unwrap();
        assert_eq!(back.panel_layout, "thumbnail");
        layout.panel_layout = "triple".into();
        layout.sanitize();
        assert_eq!(layout.panel_layout, "single");
    }

    #[test]
    fn hidden_channels_roundtrip() {
        let mut c = Config::default();
        c.hidden_channels = vec!["trae".into(), "workbuddy".into()];
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.hidden_channels, vec!["trae".to_string(), "workbuddy".to_string()]);
    }

    #[test]
    fn pill_channels_roundtrip() {
        let c = Config {
            pill_channels: vec!["hapi".into(), "deepseek".into()],
            ..Config::default()
        };
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.pill_channels, vec!["hapi".to_string(), "deepseek".to_string()]);
    }

    /// 老配置里没有 claimChannels,加载后必须拿到"4SAPI 默认开启申请制"。
    #[test]
    fn missing_claim_channels_defaults_to_four_s_api_enabled() {        let old = r#"{"activeIntervalSec":60,"form":"panel","sort":"percent"}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        let s = c.claim_channels.get("4sapi").expect("4sapi 应有默认规则");
        assert!(s.enabled);
        assert_eq!(s.amount, 200.0);
        assert_eq!(s.min_interval_days, 14);
        // 其他渠道默认不开
        assert!(!c.claim_channels.contains_key("hapi"));
    }

    #[test]
    fn claim_channels_roundtrip() {        let mut c = Config::default();
        c.claim_channels.insert(
            "hapi".into(),
            ClaimConfig {
                enabled: true,
                amount: 100.0,
                min_interval_days: 7,
                manual_last_at: Some(1_700_000_000),
                manual_set_at: Some(1_700_000_100),
            },
        );
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        let h = back.claim_channels.get("hapi").unwrap();
        assert!(h.enabled);
        assert_eq!(h.amount, 100.0);
        assert_eq!(h.min_interval_days, 7);
        assert_eq!(h.manual_last_at, Some(1_700_000_000));
    }

    /// 签到相关字段。
    ///
    /// 两种情形分开(2026-10-20 裁决"默认开"之后):
    ///   - **库里没有 config 这一行**(新装)/ **老配置里没有 checkin 键** → 出厂默认:全开
    ///     (容器上的 `serde(default)` 会调 `Config::default()`,所以这两条走的是同一个分支);
    ///   - **已有 checkin 表** → 逐渠道保留用户的选择,缺的渠道由 `sanitize` 补上。
    #[test]
    fn checkin_defaults_and_roundtrip() {
        // 老配置里没有 checkin 键 → 走出厂默认(全开)。这是"默认开"裁决的直接后果:
        // 升级后签到会开始发请求。关掉的方法是在设置里显式关。
        let old = r#"{"activeIntervalSec":60,"form":"panel","sort":"percent"}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert_eq!(c.checkin.len(), crate::checkin::CHECKINS.len(), "缺键 → 全开");
        assert!(c.checkin.values().all(|e| e.enabled && e.auto));
        assert!(c.checkin_notify);

        // 新装(Config::default):四个渠道全开,且 auto 也开
        let fresh = Config::default();
        for id in ["trae", "workbuddy", "qoder", "qoder-cn"] {
            let e = fresh.checkin.get(id).unwrap_or_else(|| panic!("{id} 应默认在表里"));
            assert!(e.enabled, "{id} 应默认开启");
            assert!(e.auto, "{id} 应默认自动签");
            // 其余字段是后端进度,新装时必须是空的
            assert!(e.last_day.is_none());
            assert!(e.last_code.is_none());
            assert_eq!(e.attempts, 0);
        }
        // 表里不该有 CHECKINS 之外的渠道(现取而不是另抄一份)
        assert_eq!(fresh.checkin.len(), crate::checkin::CHECKINS.len());

        let mut c2 = Config::default();
        c2.checkin.insert(
            "trae".into(),
            crate::checkin::CheckinCfg {
                enabled: true,
                auto: true,
                last_day: Some("2026-10-13".into()),
                last_code: Some("already".into()),
                attempts: 2,
                last_credits: Some(100.0),
                ..Default::default()
            },
        );
        let back: Config = serde_json::from_str(&serde_json::to_string(&c2).unwrap()).unwrap();
        let t = back.checkin.get("trae").expect("trae 的签到配置要能往返");
        assert!(t.enabled && t.auto);
        assert_eq!(t.last_day.as_deref(), Some("2026-10-13"));
        assert_eq!(t.last_credits, Some(100.0));
    }

    /// **已有签到表的老用户**:用户显式关掉的渠道必须保持关着,
    /// 而表里**没有**的渠道(升级后新增的 Qoder)要按"默认开"补上。
    ///
    /// 这条是本次升级最容易出错的地方:不补 → 老用户永远看不到 Qoder 的签到开关;
    /// 补成关 → 与"默认开"裁决不符;整表覆盖 → 把用户关掉的又打开。
    #[test]
    fn existing_checkin_map_keeps_user_choices_and_backfills_new_channels() {
        // 一个老用户的库:只认识 trae(且他关掉了)与 workbuddy(开着)
        let stored = r#"{"activeIntervalSec":60,"form":"panel","sort":"percent",
            "checkin":{"trae":{"enabled":false,"auto":true,"attempts":0},
                       "workbuddy":{"enabled":true,"auto":true,"attempts":0}}}"#;
        let mut c: Config = serde_json::from_str(stored).unwrap();
        c.sanitize();

        // 用户的选择被保留
        assert!(!c.checkin.get("trae").unwrap().enabled, "用户关掉的不许擅自打开");
        assert!(c.checkin.get("workbuddy").unwrap().enabled);
        // 新渠道按默认开补上(否则老用户永远没有 Qoder 的签到)
        for id in ["qoder", "qoder-cn"] {
            let e = c.checkin.get(id).unwrap_or_else(|| panic!("{id} 应被补进表里"));
            assert!(e.enabled && e.auto, "{id} 补进来时默认开");
            assert!(e.last_day.is_none(), "{id} 是全新的,不该带进度");
        }
    }

    /// 模型相关的新字段:老配置缺字段要能兜默认(入口跟随实测、分组跟随站点、
    /// 默认不显示全部类型、Trae 选中项开关默认关),学到的前缀要能往返。
    #[test]
    fn model_fields_default_and_roundtrip() {
        let old = r#"{"activeIntervalSec":60,"form":"panel","sort":"percent","selectionPrefix":{"workbuddy":"custom-local:"},"traeAutoSelect":true}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert!(c.model_base_url.is_none());
        assert!(c.model_group.is_none());
        assert!(!c.model_show_all);

        let mut c2 = Config::default();
        c2.model_base_url = Some("https://4sapi.cn/v1".into());
        c2.model_group = Some("国产全模型".into());
        let back: Config = serde_json::from_str(&serde_json::to_string(&c2).unwrap()).unwrap();
        assert_eq!(back.model_base_url.as_deref(), Some("https://4sapi.cn/v1"));
        assert_eq!(back.model_group.as_deref(), Some("国产全模型"));
    }

    /// 紧凑条开关:老配置缺字段必须兜成关(默认关是 2026-10-23 的裁决),
    /// 新配置要按 camelCase 往返 —— 前端 `CFG.compactEnabled` 靠它对齐。
    #[test]
    fn compact_enabled_defaults_off_and_roundtrips() {
        let old = r#"{"form":"compact","sort":"percent"}"#;
        let c: Config = serde_json::from_str(old).unwrap();
        assert!(!c.compact_enabled, "老配置没有这个字段时必须是关");
        assert_eq!(c.form, "compact", "旧 form 原样保留,由前端收口到面板");

        let mut c2 = Config::default();
        c2.compact_enabled = true;
        let json = serde_json::to_string(&c2).unwrap();
        assert!(
            json.contains("\"compactEnabled\":true"),
            "camelCase 才和前端 CFG 对得上"
        );
        let back: Config = serde_json::from_str(&json).unwrap();
        assert!(back.compact_enabled);
    }

    #[test]
    fn antigravity_cli_path_defaults_none_trims_and_roundtrips() {
        let legacy: Config = serde_json::from_str(r#"{"form":"panel"}"#).unwrap();
        assert!(legacy.antigravity_cli_path.is_none());

        let mut cfg = Config::default();
        cfg.antigravity_cli_path = Some("   ".into());
        cfg.sanitize();
        assert!(cfg.antigravity_cli_path.is_none());

        cfg.antigravity_cli_path = Some(r" C:\tools\agy.exe ".into());
        cfg.sanitize();
        assert_eq!(cfg.antigravity_cli_path.as_deref(), Some(r"C:\tools\agy.exe"));
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains("\"antigravityCliPath\""));
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.antigravity_cli_path.as_deref(), Some(r"C:\tools\agy.exe"));
    }

    #[test]
    fn service_autostart_defaults_off_and_roundtrips() {
        let fresh = Config::default();
        assert!(!fresh.commander_autostart, "新装默认关闭 Gemini 本机代理");
        assert!(!fresh.gateway_autostart, "新装默认关闭本地模型网关");

        let legacy: Config = serde_json::from_str(r#"{"form":"panel"}"#).unwrap();
        assert!(!legacy.commander_autostart);
        assert!(!legacy.gateway_autostart);

        let mut on = Config::default();
        on.commander_autostart = true;
        on.gateway_autostart = true;
        let json = serde_json::to_string(&on).unwrap();
        assert!(json.contains("\"commanderAutostart\":true"));
        assert!(json.contains("\"gatewayAutostart\":true"));
        let back: Config = serde_json::from_str(&json).unwrap();
        assert!(back.commander_autostart);
        assert!(back.gateway_autostart);
    }
}
