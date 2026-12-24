//! Dopamine-S standalone self-renewal core (iOS 15.0 – 26.x).
//!
//! Exposed over a minimal C ABI (`ds_init`, `ds_call`, `ds_cancel`, `ds_free`)
//! so Dopamine's Objective-C/UIKit app can renew itself daily via LocalDevVPN
//! (Classic Lockdown on iOS 15–16 and RemotePairing on iOS 17–26).
//!
//! IMPORTANT (iOS GCD Stack Safety):
//! iOS background GCD queues have only a ~512 KiB stack, whereas async signing/TLS
//! state machines can exceed that if polled via `Runtime::block_on` directly on the
//! calling GCD thread. Therefore:
//! - Lightweight synchronous ops (`profile_status`) execute directly without async polling.
//! - All async ops run inside a dedicated OS thread with an explicit 4 MiB stack AND
//!   Tokio workers also use a 4 MiB stack.

pub mod bridge;
pub mod cancel;
pub mod host_device;
pub mod local_direct;
pub mod ops;
pub mod owner_setup;
pub mod self_refresh;
pub mod wg_loopback;

use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::OnceLock;

use bridge::{EventFn, PromptFn, Ui};
use serde_json::{json, Value};

const ASYNC_STACK_BYTES: usize = 4 * 1024 * 1024;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

fn runtime() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let _ = isideload::init();
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_stack_size(ASYNC_STACK_BYTES)
            .enable_all()
            .build()
            .expect("failed to build tokio runtime")
    })
}

fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
}

fn into_c_json(v: Value) -> *mut c_char {
    let text = v.to_string();
    CString::new(text)
        .unwrap_or_else(|_| CString::new(r#"{"ok":false,"error":"invalid utf-8 response"}"#).unwrap())
        .into_raw()
}

#[no_mangle]
pub extern "C" fn ds_init() {
    let _ = runtime();
}

#[no_mangle]
pub extern "C" fn ds_cancel(op_id: *const c_char) {
    let id = cstr_to_string(op_id);
    if !id.is_empty() {
        cancel::cancel_by_id(&id);
    }
}

#[no_mangle]
pub extern "C" fn ds_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

#[no_mangle]
pub extern "C" fn ds_call(
    op: *const c_char,
    json_req: *const c_char,
    event_cb: Option<EventFn>,
    prompt_cb: Option<PromptFn>,
    ctx: *mut c_void,
) -> *mut c_char {
    let op_name = cstr_to_string(op);
    let req_str = cstr_to_string(json_req);
    let req: Value = if req_str.trim().is_empty() {
        json!({})
    } else {
        match serde_json::from_str(&req_str) {
            Ok(v) => v,
            Err(e) => {
                return into_c_json(json!({
                    "ok": false,
                    "error": format!("Invalid JSON request: {e}"),
                    "error_code": "invalid_request",
                }));
            }
        }
    };

    // Fast synchronous path (zero async state machine on caller stack).
    if op_name == "profile_status" {
        return into_c_json(ops::profile_status_sync(&req));
    }
    if op_name == "validate_pairing" {
        return into_c_json(ops::validate_pairing_sync(&req));
    }
    if op_name == "wg_loopback_start" {
        return into_c_json(wg_loopback::start_default());
    }
    if op_name == "wg_loopback_stop" {
        return into_c_json(wg_loopback::stop_default());
    }
    if op_name == "wg_loopback_status" {
        return into_c_json(wg_loopback::status_default());
    }

    let ui = Ui::new(event_cb, prompt_cb, ctx);
    let handle = match std::thread::Builder::new()
        .name("ds-renew-exec".to_string())
        .stack_size(ASYNC_STACK_BYTES)
        .spawn(move || {
            let rt = runtime();
            rt.block_on(Box::pin(ops::dispatch(&op_name, &req, ui)))
        }) {
        Ok(h) => h,
        Err(e) => {
            return into_c_json(json!({
                "ok": false,
                "error": format!("Không khởi tạo được luồng gia hạn (4 MiB stack): {e}"),
                "error_code": "thread_spawn_failed",
            }));
        }
    };

    let res = match handle.join() {
        Ok(v) => v,
        Err(_) => json!({
            "ok": false,
            "error": "Luồng gia hạn gặp lỗi bất thường (panic).",
            "error_code": "worker_panicked",
        }),
    };
    into_c_json(res)
}
