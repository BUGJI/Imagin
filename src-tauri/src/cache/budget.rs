use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// 图片解码内存预算：以估算的解码峰值内存为单位发放许可。
///
/// 预算耗尽时调用方阻塞等待其它解码完成；单张图片估算超过总预算时，
/// 会等到没有其它解码占用预算后独占执行，避免超大图永远无法处理。
pub struct DecodeBudget {
    limit_bytes: u64,
    state: Mutex<BudgetState>,
    released: Condvar,
}

#[derive(Debug, Default)]
struct BudgetState {
    reserved_bytes: u64,
}

/// 已获得的解码内存许可，Drop 时自动归还预算并唤醒等待者。
pub struct DecodePermit<'a> {
    budget: &'a DecodeBudget,
    bytes: u64,
}

impl DecodeBudget {
    pub fn new(limit_bytes: u64) -> Self {
        Self {
            limit_bytes: limit_bytes.max(1),
            state: Mutex::new(BudgetState::default()),
            released: Condvar::new(),
        }
    }

    /// 申请 `bytes` 字节预算。`cancel` 置位时放弃等待并返回 None。
    pub fn reserve(&self, bytes: u64, cancel: Option<&AtomicBool>) -> Option<DecodePermit<'_>> {
        let bytes = bytes.max(1);
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
                return None;
            }
            if can_reserve(&state, self.limit_bytes, bytes) {
                state.reserved_bytes = state.reserved_bytes.saturating_add(bytes);
                return Some(DecodePermit {
                    budget: self,
                    bytes,
                });
            }
            match cancel {
                Some(_) => {
                    let (guard, _) = self
                        .released
                        .wait_timeout(state, Duration::from_millis(50))
                        .unwrap_or_else(|e| e.into_inner());
                    state = guard;
                }
                None => {
                    state = self.released.wait(state).unwrap_or_else(|e| e.into_inner());
                }
            }
        }
    }
}

fn can_reserve(state: &BudgetState, limit_bytes: u64, bytes: u64) -> bool {
    if state.reserved_bytes == 0 {
        return true;
    }
    state.reserved_bytes.saturating_add(bytes) <= limit_bytes
}

impl Drop for DecodePermit<'_> {
    fn drop(&mut self) {
        let mut state = self.budget.state.lock().unwrap_or_else(|e| e.into_inner());
        state.reserved_bytes = state.reserved_bytes.saturating_sub(self.bytes);
        drop(state);
        self.budget.released.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::thread;

    #[test]
    fn waits_until_budget_is_released() {
        let budget = DecodeBudget::new(100);
        let first = budget.reserve(60, None).unwrap();

        let (tx, rx) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(|| {
                tx.send(()).unwrap();
                let permit = budget.reserve(60, None).unwrap();
                drop(permit);
                tx.send(()).unwrap();
            });
            rx.recv().unwrap();
            // 60 + 60 > 100，第二个许可必须等待第一个释放
            assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());
            drop(first);
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
        });
    }

    #[test]
    fn oversized_request_runs_exclusively_once_budget_is_empty() {
        let budget = DecodeBudget::new(100);
        let first = budget.reserve(30, None).unwrap();

        let (tx, rx) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(|| {
                tx.send(()).unwrap();
                let permit = budget.reserve(500, None).unwrap();
                tx.send(()).unwrap();
                drop(permit);
            });
            rx.recv().unwrap();
            assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());
            drop(first);
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
        });
    }

    #[test]
    fn cancel_aborts_waiter_and_returns_budget() {
        let budget = DecodeBudget::new(100);
        let held = budget.reserve(100, None).unwrap();
        let cancel = AtomicBool::new(false);

        let (tx, rx) = mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(|| {
                let acquired = budget.reserve(50, Some(&cancel)).is_some();
                tx.send(acquired).unwrap();
            });
            thread::sleep(Duration::from_millis(30));
            cancel.store(true, Ordering::SeqCst);
            assert!(!rx.recv_timeout(Duration::from_secs(2)).unwrap());
        });

        drop(held);
        // 预算全部归还后可以重新申请
        assert!(budget.reserve(100, None).is_some());
    }
}
