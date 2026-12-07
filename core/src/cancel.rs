//! Cooperative cancellation and deadline budgets for in-app renewal operations.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::sync::Notify;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpError {
    pub code: &'static str,
    pub outcome: &'static str,
    pub message: String,
    pub retryable: bool,
}

impl OpError {
    pub fn new(
        code: &'static str,
        outcome: &'static str,
        message: impl Into<String>,
        retryable: bool,
    ) -> Self {
        Self {
            code,
            outcome,
            message: message.into(),
            retryable,
        }
    }

    pub fn cancelled(msg: impl Into<String>) -> Self {
        Self::new("cancelled", "cancelled", msg, false)
    }

    pub fn deadline(msg: impl Into<String>) -> Self {
        Self::new("deadline_exceeded", "interrupted", msg, true)
    }

    pub fn pairing_invalid(msg: impl Into<String>) -> Self {
        Self::new("pairing_invalid", "needs_user_action", msg, false)
    }

    pub fn needs_user_action(msg: impl Into<String>) -> Self {
        Self::new("needs_user_action", "needs_user_action", msg, false)
    }

    pub fn network(msg: impl Into<String>) -> Self {
        Self::new("network_unreachable", "failed", msg, true)
    }

    pub fn invalid_package(msg: impl Into<String>) -> Self {
        Self::new("invalid_package", "failed", msg, false)
    }

    pub fn install_failed(msg: impl Into<String>) -> Self {
        Self::new("install_failed", "failed", msg, false)
    }

    pub fn classify(message: impl Into<String>) -> Self {
        let msg = message.into();
        let lower = msg.to_lowercase();
        if lower.contains("từ chối file ghép nối")
            || lower.contains("không đọc được file ghép nối")
            || lower.contains("rejected the pairing")
            || lower.contains("pairing")
        {
            return Self::pairing_invalid(msg);
        }
        if lower.contains("-22406")
            || lower.contains("password")
            || lower.contains("mật khẩu")
            || lower.contains("2fa")
            || lower.contains("two-factor")
            || lower.contains("locked")
            || lower.contains("revoke")
            || lower.contains("thu hồi")
            || lower.contains("maximum number of certificates")
            || lower.contains("không thuộc team")
        {
            return Self::needs_user_action(msg);
        }
        if lower.contains("10.7.0.1")
            || lower.contains("localdevvpn")
            || lower.contains("timed out")
            || lower.contains("hết thời gian")
            || lower.contains("anisette")
        {
            return Self::network(msg);
        }
        Self::new("operation_failed", "failed", msg, false)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "ok": false,
            "error": self.message,
            "error_code": self.code,
            "outcome": self.outcome,
            "retryable": self.retryable,
        })
    }
}

pub struct OpContext {
    cancelled: AtomicBool,
    notify: Notify,
    deadline: Option<Instant>,
}

impl OpContext {
    pub fn new(budget: Option<Duration>) -> Arc<Self> {
        Arc::new(Self {
            cancelled: AtomicBool::new(false),
            notify: Notify::new(),
            deadline: budget.map(|d| Instant::now() + d),
        })
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn check_safe_point(&self, min_remaining: Duration) -> Result<(), OpError> {
        if self.is_cancelled() {
            return Err(OpError::cancelled("Đã hủy thao tác gia hạn."));
        }
        if let Some(dl) = self.deadline {
            let now = Instant::now();
            if now >= dl || dl.saturating_duration_since(now) < min_remaining {
                return Err(OpError::deadline(
                    "Hết thời gian cho phép khi gia hạn. Hãy mở ứng dụng và thử lại.",
                ));
            }
        }
        Ok(())
    }

    pub async fn run_bounded<T, F>(&self, fut: F) -> Result<T, OpError>
    where
        F: Future<Output = Result<T, OpError>>,
    {
        if self.is_cancelled() {
            return Err(OpError::cancelled("Đã hủy thao tác gia hạn."));
        }
        if let Some(dl) = self.deadline {
            let now = Instant::now();
            if now >= dl {
                return Err(OpError::deadline(
                    "Hết thời gian cho phép khi gia hạn.",
                ));
            }
            let remaining = dl.saturating_duration_since(now);
            tokio::select! {
                res = fut => res,
                _ = self.notify.notified() => Err(OpError::cancelled("Đã hủy thao tác gia hạn.")),
                _ = tokio::time::sleep(remaining) => Err(OpError::deadline("Hết thời gian cho phép khi gia hạn.")),
            }
        } else {
            tokio::select! {
                res = fut => res,
                _ = self.notify.notified() => Err(OpError::cancelled("Đã hủy thao tác gia hạn.")),
            }
        }
    }
}

static ACTIVE_OPS: OnceLock<Mutex<HashMap<String, Arc<OpContext>>>> = OnceLock::new();

fn registry() -> &'static Mutex<HashMap<String, Arc<OpContext>>> {
    ACTIVE_OPS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub struct OpRegistrationGuard {
    op_id: Option<String>,
}

impl OpRegistrationGuard {
    pub fn register(op_id: &str, ctx: &Arc<OpContext>) -> Self {
        if op_id.trim().is_empty() {
            return Self { op_id: None };
        }
        if let Ok(mut map) = registry().lock() {
            map.insert(op_id.to_string(), Arc::clone(ctx));
        }
        Self {
            op_id: Some(op_id.to_string()),
        }
    }
}

impl Drop for OpRegistrationGuard {
    fn drop(&mut self) {
        if let Some(id) = self.op_id.take() {
            if let Ok(mut map) = registry().lock() {
                map.remove(&id);
            }
        }
    }
}

pub fn cancel_by_id(op_id: &str) {
    if let Ok(map) = registry().lock() {
        if let Some(ctx) = map.get(op_id) {
            ctx.cancel();
        }
    }
}
