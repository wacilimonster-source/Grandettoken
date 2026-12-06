//! 客户端注入现场（配置状态、写入记录、外部改写漂移）的读取与回填。
//!
//! 读取要抓进程快照并解析各客户端配置文件，统一放到阻塞线程池：界面线程只接收结果，
//! 切到网关/模型页或写完配置时不会卡住。读取期间保留上一次结果，首次读取显示「正在读取」。

use std::sync::Arc;

use iced::Task;
use tokenscope_core::inject::{ClientState, InjectRecord};
use tokenscope_runtime::AppRuntime;

use crate::{DesktopApp, Msg};

#[derive(Debug, Clone, Default)]
pub struct InjectContext {
    pub states: Vec<ClientState>,
    pub log: Vec<InjectRecord>,
    pub drift: Vec<(String, String, String)>,
}

impl InjectContext {
    fn read(rt: &AppRuntime) -> Self {
        Self {
            states: rt.inject_states(),
            log: rt.inject_log(),
            drift: tokenscope_core::inject::drift_all(),
        }
    }
}

impl DesktopApp {
    pub fn load_inject_context(&mut self) -> Task<Msg> {
        self.inject_loading = true;
        self.inject_gen += 1;
        let gen = self.inject_gen;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || InjectContext::read(&rt))
                    .await
                    .map(Box::new)
                    .map_err(|e| format!("读取客户端状态失败：{e}"))
            },
            move |result| Msg::InjectContextLoaded(gen, result),
        )
    }

    pub fn inject_context_loaded(&mut self, gen: u64, result: Result<Box<InjectContext>, String>) {
        if gen != self.inject_gen {
            return;
        }
        self.inject_loading = false;
        match result {
            Ok(ctx) => {
                let InjectContext { states, log, drift } = *ctx;
                self.inject_states = states;
                self.inject_log = log;
                self.gateway.drift = drift;
            }
            Err(error) => self.toast(error, true),
        }
    }
}
