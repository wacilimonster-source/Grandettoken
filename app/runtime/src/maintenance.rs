//! 同一原生进程里，写入其他客户端与更新/退出不可交错。

use std::{sync::Arc, time::Duration};

use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Idle,
    Writing,
    Draining,
    Exclusive,
    Exiting,
}

impl Phase {
    pub(crate) fn maintenance(self) -> bool {
        matches!(self, Self::Draining | Self::Exclusive | Self::Exiting)
    }
}

pub(crate) struct Gate(watch::Sender<Phase>);

impl Default for Gate {
    fn default() -> Self {
        Self(watch::channel(Phase::Idle).0)
    }
}

impl Gate {
    pub(crate) fn maintenance(&self) -> bool {
        self.0.borrow().maintenance()
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<Phase> {
        self.0.subscribe()
    }

    pub(crate) fn try_write(self: &Arc<Self>) -> Result<ClientWrite, String> {
        let mut previous = Phase::Idle;
        if self.0.send_if_modified(|phase| {
            previous = *phase;
            if *phase != Phase::Idle {
                return false;
            }
            *phase = Phase::Writing;
            true
        }) {
            Ok(ClientWrite(Arc::clone(self)))
        } else if previous == Phase::Writing {
            Err("已有另一处正在写入客户端配置，请稍后再试".into())
        } else {
            Err("挂件正在更新或退出，暂不能写入客户端配置".into())
        }
    }

    pub(crate) fn reserve(self: &Arc<Self>) -> Result<Reservation, String> {
        if self.0.send_if_modified(|phase| {
            *phase = match *phase {
                Phase::Idle => Phase::Exclusive,
                Phase::Writing => Phase::Draining,
                Phase::Draining | Phase::Exclusive | Phase::Exiting => return false,
            };
            true
        }) {
            Ok(Reservation(Arc::clone(self)))
        } else {
            Err("已有更新或退出正在进行".into())
        }
    }
}

pub(crate) struct ClientWrite(Arc<Gate>);

impl ClientWrite {
    pub(crate) async fn run_blocking<T: Send + 'static>(
        self,
        write: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, tokio::task::JoinError> {
        tokio::task::spawn_blocking(move || {
            // 取消异步等待不会停止写盘，许可必须由实际执行写入的线程持有。
            let _permit = self;
            write()
        })
        .await
    }
}

impl Drop for ClientWrite {
    fn drop(&mut self) {
        self.0 .0.send_if_modified(|phase| {
            *phase = match *phase {
                Phase::Writing => Phase::Idle,
                Phase::Draining => Phase::Exclusive,
                _ => return false,
            };
            true
        });
    }
}

pub(crate) struct Reservation(Arc<Gate>);

impl Reservation {
    pub(crate) async fn drain(self, timeout: Duration) -> Result<Exclusive, String> {
        let mut state = self.0.subscribe();
        let ready = tokio::time::timeout(timeout, async {
            state.wait_for(|p| *p == Phase::Exclusive).await.is_ok()
        })
        .await
        .unwrap_or(false);
        if ready {
            Ok(Exclusive(self))
        } else {
            Err("正在写入客户端配置，等待超时；本次更新或退出已取消，请稍后重试。".into())
        }
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.0 .0.send_if_modified(|phase| {
            *phase = match *phase {
                Phase::Draining => Phase::Writing,
                Phase::Exclusive => Phase::Idle,
                _ => return false,
            };
            true
        });
    }
}

pub(crate) struct Exclusive(Reservation);

impl Exclusive {
    pub(crate) fn commit_exit(self) {
        // Iced 排入退出指令后仍可能处理消息；直到进程真正退出都不再允许写入。
        self.0 .0 .0.send_replace(Phase::Exiting);
    }
}
