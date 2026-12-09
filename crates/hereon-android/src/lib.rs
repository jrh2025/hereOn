//! `hereon-android`：讓智慧型手機不依賴任何電腦或雲端伺服器，直接於手機本機內嵌執行完整 Hereon 節點。
//!
//! 同時提供：
//! 1. **Android JNI 原生介面**：供 `app.hereon.mobile.HereonNative` 呼叫啟動與停止內嵌節點。
//! 2. **通用 C-ABI（`hereon_mobile_start` / `hereon_mobile_stop`）**：供未來 iOS Swift / XCFramework 共用。

use hereon_node::{NodeConfig, RunningNodeHandle, start_embedded_node};
use jni::EnvUnowned;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jint};
use std::ffi::CStr;
use std::os::raw::c_char;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use tokio::runtime::Runtime;
use tracing_subscriber::EnvFilter;

struct MobileRuntime {
    rt: Runtime,
    handle: Option<RunningNodeHandle>,
}

static MOBILE_RUNTIME: OnceLock<Mutex<Option<MobileRuntime>>> = OnceLock::new();
static LOG_INIT: OnceLock<()> = OnceLock::new();

fn slot() -> &'static Mutex<Option<MobileRuntime>> {
    MOBILE_RUNTIME.get_or_init(|| Mutex::new(None))
}

fn init_tracing() {
    LOG_INIT.get_or_init(|| {
        let filter = EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new("hereon_node=info,hereon_core=info,warn"));
        let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    });
}

/// 啟動手機本機內嵌 Hereon 節點，回傳實際監聽之本機迴路連接埠（失敗回傳 `-1`）。
pub fn start_mobile_node_internal(data_dir: PathBuf, direct_only: bool) -> i32 {
    init_tracing();

    let mut guard = match slot().lock() {
        Ok(g) => g,
        Err(_) => return -1,
    };

    if let Some(existing) = guard.as_ref() {
        if let Some(ref handle) = existing.handle {
            return handle.port as i32;
        }
    }

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(4)
        .build()
    {
        Ok(r) => r,
        Err(_) => return -1,
    };

    let cfg = NodeConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        data_dir,
        direct_only,
        mobile_defaults: true,
    };

    match rt.block_on(start_embedded_node(cfg)) {
        Ok(handle) => {
            let port = handle.port as i32;
            *guard = Some(MobileRuntime {
                rt,
                handle: Some(handle),
            });
            port
        }
        Err(err) => {
            tracing::error!("手機內嵌節點啟動失敗：{err}");
            -1
        }
    }
}

/// 優雅停止手機本機內嵌 Hereon 節點。
pub fn stop_mobile_node_internal() {
    if let Ok(mut guard) = slot().lock() {
        if let Some(mut runtime) = guard.take() {
            if let Some(handle) = runtime.handle.take() {
                runtime.rt.block_on(handle.shutdown());
            }
        }
    }
}

/// 通知內嵌節點手機網路切換或回到前景，立即重連所有離線好友。
pub fn notify_mobile_network_changed_internal() {
    if let Ok(guard) = slot().lock() {
        if let Some(ref runtime) = *guard {
            if let Some(ref handle) = runtime.handle {
                runtime.rt.block_on(handle.notify_network_changed());
            }
        }
    }
}

/// Android JNI 入口：`HereonNative.startNode(dataDir: String, directOnly: Boolean): Int`
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_hereon_mobile_HereonNative_startNode<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    data_dir: JString<'caller>,
    direct_only: jboolean,
) -> jint {
    let outcome = unowned_env.with_env(|env| -> Result<jint, jni::errors::Error> {
        let dir_str = data_dir.try_to_string(env)?;
        let port = start_mobile_node_internal(PathBuf::from(dir_str), direct_only);
        Ok(port as jint)
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// Android JNI 入口：`HereonNative.stopNode()`
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_hereon_mobile_HereonNative_stopNode<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) {
    let outcome = unowned_env.with_env(|_env| -> Result<(), jni::errors::Error> {
        stop_mobile_node_internal();
        Ok(())
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// Android JNI 入口：`HereonNative.notifyNetworkChanged()`
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_hereon_mobile_HereonNative_notifyNetworkChanged<'caller>(
    mut unowned_env: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) {
    let outcome = unowned_env.with_env(|_env| -> Result<(), jni::errors::Error> {
        notify_mobile_network_changed_internal();
        Ok(())
    });
    outcome.resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// 通用 C-ABI 啟動入口（供 iOS Swift / 其他行動端 FFI 綁定使用）。
///
/// # Safety
/// `data_dir` 必須指向有效的以 NUL 結尾之 UTF-8 C 字串。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hereon_mobile_start(
    data_dir: *const c_char,
    direct_only: bool,
) -> i32 {
    if data_dir.is_null() {
        return -1;
    }
    let Ok(cstr) = (unsafe { CStr::from_ptr(data_dir) }).to_str() else {
        return -1;
    };
    start_mobile_node_internal(PathBuf::from(cstr), direct_only)
}

/// 通用 C-ABI 關閉入口。
#[unsafe(no_mangle)]
pub extern "C" fn hereon_mobile_stop() {
    stop_mobile_node_internal();
}

/// 通用 C-ABI 網路變更通知入口。
#[unsafe(no_mangle)]
pub extern "C" fn hereon_mobile_network_changed() {
    notify_mobile_network_changed_internal();
}
