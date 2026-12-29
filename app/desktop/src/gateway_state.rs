//! 本地网关页的状态：服务设置、脏草稿保护、上架表单、渠道探测结果、单客户端接入预览与台账。

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use tokenscope_core::gateway::http::GatewayDiagEntry;
use tokenscope_core::store::gateway::GatewayUsageSummary;
use tokenscope_runtime::gateway_svc::GatewayStatus;

#[derive(Debug, Clone)]
pub struct GatewayState {
    pub status: Option<GatewayStatus>,
    pub tab: u8,
    pub port: String,
    pub lan: bool,
    pub auth: bool,
    pub selected_lan_ip: String,
    pub dirty_network: bool,
    pub dirty_masking: bool,
    pub secret: String,
    pub secret_reveal_until: Option<Instant>,
    pub secret_reveal_gen: u64,
    pub busy: String,
    pub note: String,
    pub source: String,
    pub vault_id: String,
    pub vault_search: String,
    pub alias: String,
    pub base_url: String,
    pub wire: String,
    pub manual_models: String,
    // None 不限制；Some 空文本表示停用所有模型。
    pub model_whitelist: Option<String>,
    pub template: String,
    pub open_channels: HashSet<String>,
    pub publish_form_open: bool,
    pub publish_adv_open: bool,
    pub unpublish_confirm: Option<String>,
    pub probe_results: HashMap<String, (bool, String)>,
    pub model_menu: Option<(String, String)>,
    pub drawer_searches: HashMap<String, String>,
    /// 350ms 防抖待落盘的白名单队列：`channel_id -> allowed_models`。
    pub pending_whitelists: HashMap<String, Option<Vec<String>>>,
    pub whitelist_debounce_gen: u64,
    pub whitelist_debounce_pending: bool,
    pub whitelist_flush_gen: u64,
    pub whitelist_in_flight: bool,
    pub usage_expanded_row: Option<i64>,
    pub model_search: String,
    pub test_channel: String,
    pub test_model: String,
    pub test_prompt: String,
    pub stream: bool,
    pub include_reasoning: bool,
    pub reasoning_effort: String,
    pub test_result: String,
    pub test_thinking: String,
    pub test_content: String,
    pub diag_entries: Vec<GatewayDiagEntry>,
    pub usage_summary: Option<GatewayUsageSummary>,
    pub usage_error: Option<String>,
    pub clear_usage_confirm: bool,
    pub usage_days: i64,
    pub usage_only_errors: bool,
    pub custom_patterns: String,
    pub editing: Option<String>,
    pub no_key: bool,
    pub headers: String,
    pub system_proxy: bool,
    pub thinking: String,
    pub thought: String,
    pub safety: String,
    pub vertex_location: String,
    pub save_endpoint: bool,
    pub rotate_confirm: bool,
}

impl Default for GatewayState {
    fn default() -> Self {
        Self {
            status: None,
            tab: 0,
            port: "18771".into(),
            lan: false,
            auth: true,
            selected_lan_ip: String::new(),
            dirty_network: false,
            dirty_masking: false,
            secret: String::new(),
            secret_reveal_until: None,
            secret_reveal_gen: 0,
            busy: String::new(),
            note: String::new(),
            source: "openai_compat".into(),
            vault_id: String::new(),
            vault_search: String::new(),
            alias: String::new(),
            base_url: String::new(),
            wire: String::new(),
            manual_models: String::new(),
            model_whitelist: None,
            template: String::new(),
            open_channels: HashSet::new(),
            publish_form_open: false,
            publish_adv_open: false,
            unpublish_confirm: None,
            probe_results: HashMap::new(),
            model_menu: None,
            drawer_searches: HashMap::new(),
            pending_whitelists: HashMap::new(),
            whitelist_debounce_gen: 0,
            whitelist_debounce_pending: false,
            whitelist_flush_gen: 0,
            whitelist_in_flight: false,
            usage_expanded_row: None,
            model_search: String::new(),
            test_channel: String::new(),
            test_model: String::new(),
            test_prompt: String::new(),
            stream: true,
            include_reasoning: true,
            reasoning_effort: String::new(),
            test_result: String::new(),
            test_thinking: String::new(),
            test_content: String::new(),
            diag_entries: Vec::new(),
            usage_summary: None,
            usage_error: None,
            clear_usage_confirm: false,
            usage_days: 7,
            usage_only_errors: false,
            custom_patterns: String::new(),
            editing: None,
            no_key: false,
            headers: String::new(),
            system_proxy: true,
            thinking: "auto".into(),
            thought: "follow_client".into(),
            safety: "default".into(),
            vertex_location: String::new(),
            save_endpoint: false,
            rotate_confirm: false,
        }
    }
}

impl GatewayState {
    pub fn conceal_secret(&mut self) {
        self.secret.clear();
        self.secret_reveal_until = None;
        self.secret_reveal_gen += 1;
    }

    pub fn apply_status(&mut self, status: GatewayStatus) {
        if !self.dirty_network {
            self.port = status.settings.port.to_string();
            self.lan = status.settings.lan;
            self.auth = status.settings.auth || status.settings.lan;
        }
        if !self.dirty_masking {
            self.custom_patterns = status.settings.masking.custom_patterns.join("\n");
        }
        if !status.lan_ips.is_empty()
            && (self.selected_lan_ip.is_empty()
                || !status.lan_ips.iter().any(|ip| ip == &self.selected_lan_ip))
        {
            self.selected_lan_ip = status.lan_ips[0].clone();
        } else if status.lan_ips.is_empty() {
            self.selected_lan_ip.clear();
        }
        if self.source.is_empty() || self.source == "4sapi" {
            self.source = "openai_compat".into();
        }
        if self.test_channel.is_empty() {
            if let Some(first) = status.settings.channels.first() {
                self.test_channel = first.channel_id.clone();
                self.test_model = first
                    .models
                    .first()
                    .cloned()
                    .or_else(|| first.manual_models.first().cloned())
                    .unwrap_or_default();
            }
        }
        self.status = Some(status);
    }

    pub fn channel_models(&self) -> Vec<String> {
        let Some(status) = &self.status else {
            return Vec::new();
        };
        let Some(ch) = status
            .settings
            .channels
            .iter()
            .find(|c| c.channel_id == self.test_channel)
        else {
            return Vec::new();
        };
        ch.models
            .iter()
            .chain(ch.manual_models.iter())
            .cloned()
            .collect()
    }

    /// 返回渠道当前界面生效的白名单（优先显示待防抖落盘的乐观变更）。
    pub fn effective_allowed<'a>(
        &'a self,
        ch: &'a tokenscope_core::gateway::Published,
    ) -> Option<&'a [String]> {
        match self.pending_whitelists.get(&ch.channel_id) {
            Some(opt) => opt.as_deref(),
            None => ch.allowed_models.as_deref(),
        }
    }

    pub fn unified_models(&self) -> Vec<(String, String, String)> {
        let Some(status) = &self.status else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for ch in &status.settings.channels {
            let allow = self.effective_allowed(ch);
            let mut seen = HashSet::new();
            for m in ch.models.iter().chain(ch.manual_models.iter()) {
                if let Some(allow) = allow {
                    if !allow.iter().any(|a| a == m) {
                        continue;
                    }
                }
                if seen.insert(m.as_str()) {
                    out.push((ch.channel_id.clone(), ch.alias.clone(), m.clone()));
                }
            }
        }
        out
    }

    pub fn example_model(&self) -> String {
        self.unified_models()
            .first()
            .map(|(_, alias, m)| format!("{alias}/{m}"))
            .unwrap_or_else(|| "alias/model".into())
    }

    pub fn wire_of(&self) -> Option<tokenscope_core::gateway_proto::OpenAiWire> {
        match self.wire.trim() {
            "chat_completions" => Some(tokenscope_core::gateway_proto::OpenAiWire::ChatCompletions),
            "responses" => Some(tokenscope_core::gateway_proto::OpenAiWire::Responses),
            "vertex_native" => Some(tokenscope_core::gateway_proto::OpenAiWire::VertexNative),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayField {
    Source,
    Vault,
    VaultSearch,
    Alias,
    BaseUrl,
    Wire,
    ManualModels,
    ModelWhitelist,
    Template,
    TestChannel,
    TestModel,
    TestPrompt,
    ModelSearch,
    ReasoningEffort,
    CustomPatterns,
    NoKey,
    Headers,
    SystemProxy,
    Thinking,
    Thought,
    Safety,
    VertexLocation,
    SaveEndpoint,
}

impl GatewayState {
    pub fn set_field(&mut self, field: GatewayField, value: String) {
        match field {
            GatewayField::Source => self.source = value,
            GatewayField::Vault => self.vault_id = value,
            GatewayField::VaultSearch => self.vault_search = value,
            GatewayField::Alias => self.alias = value,
            GatewayField::BaseUrl => self.base_url = value,
            GatewayField::Wire => self.wire = value,
            GatewayField::ManualModels => self.manual_models = value,
            GatewayField::ModelWhitelist => self.model_whitelist = Some(value),
            GatewayField::Template => self.template = value,
            GatewayField::TestChannel => self.test_channel = value,
            GatewayField::TestModel => self.test_model = value,
            GatewayField::TestPrompt => self.test_prompt = value,
            GatewayField::ModelSearch => self.model_search = value,
            GatewayField::ReasoningEffort => self.reasoning_effort = value,
            GatewayField::CustomPatterns => {
                self.custom_patterns = value;
                self.dirty_masking = true;
            }
            GatewayField::NoKey => {
                self.no_key = value == "true";
                if self.no_key {
                    self.save_endpoint = false;
                }
            }
            GatewayField::Headers => self.headers = value,
            GatewayField::SystemProxy => self.system_proxy = value == "true",
            GatewayField::Thinking => self.thinking = value,
            GatewayField::Thought => self.thought = value,
            GatewayField::Safety => self.safety = value,
            GatewayField::VertexLocation => self.vertex_location = value,
            GatewayField::SaveEndpoint => self.save_endpoint = value == "true",
        }
    }
}
