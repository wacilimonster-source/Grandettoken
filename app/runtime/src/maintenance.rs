//! 同一原生进程里，写入其他客户端与更新/退出不可交错。

use std::{sync::Arc, time::Duration};

use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Idle,
    Exclusive,
    Exiting,
}

impl Phase {
    pub(crate) fn maintenance(self) -> bool {
        matches!(self, Self::Exclusive | Self::Exiting)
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

    pub(crate) fn reserve(self: &Arc<Self>) -> Result<Reservation, String> {
        if self.0.send_if_modified(|phase| {
            if *phase != Phase::Idle {
                return false;
            }
            *phase = Phase::Exclusive;
            true
        }) {
            Ok(Reservation(Arc::clone(self)))
        } else {
            Err("已有更新或退出正在进行".into())
        }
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
            Err("更新或退出等待超时，请稍后重试。".into())
        }
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.0 .0.send_if_modified(|phase| {
            if *phase != Phase::Exclusive {
                return false;
            }
            *phase = Phase::Idle;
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
