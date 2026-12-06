//! `--agent`：系统服务在控制台会话里以 SYSTEM 身份启动的被控端（见 [`super::service`]）。
//!
//! 和直接运行时进程内的被控端是同一套代码（[`HostService`]），区别只是没有托盘：
//! 状态和命令经命名管道交给各个托盘（[`super::ipc`]）。服务通过继承来的事件通知它退出；
//! 服务进程意外退出时它也退出。

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use tracing::{info, warn};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{
    CreateMutexW, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForMultipleObjects,
};
use windows::core::HSTRING;

use crate::host::{HostCode, HostService};
use crate::{config, status};

fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

pub fn run(args: &[String]) -> i32 {
    super::init_debug_logging();
    crate::enable_dpi_awareness();
    // 双显卡电脑上桌面复制要找对显卡：在用到 DXGI 之前
    crate::host::capture::ignore_gpu_preference();

    let session = arg(args, "--session")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or_else(super::ipc::my_session);
    let is_console = super::wts::is_console_session(session);

    // One host agent per Windows session (supports concurrent Windows Server RDS stations).
    let mutex_name = HSTRING::from(format!("Global\\Airhand.Host.S{session}"));
    let _single = unsafe {
        match CreateMutexW(None, true, &mutex_name) {
            Ok(h) if GetLastError() != ERROR_ALREADY_EXISTS => h,
            _ => {
                warn!(session, "another Airhand host is already running in this session");
                return 1;
            }
        }
    };

    // 服务给的退出事件、服务进程本身：任何一个有信号就退出
    let mut handles: Vec<HANDLE> = Vec::new();
    if let Some(h) = arg(args, "--stop-event").and_then(|v| v.parse::<usize>().ok()) {
        handles.push(HANDLE(h as *mut core::ffi::c_void));
    }
    if let Some(pid) = arg(args, "--parent").and_then(|v| v.parse::<u32>().ok()) {
        match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
            Ok(h) => handles.push(h),
            Err(e) => {
                warn!("the service process is gone ({e}), exiting");
                return 1;
            }
        }
    }

    info!(version = config::VERSION, session, is_console, "host started");
    // 安装版的配置文件由这里维护：不存在时按默认配置生成，运行中被删掉了也会重新生成（控制码、我的设备不丢）
    if let Err(e) = config::ensure_file() {
        warn!("can't create config.toml: {e:#}");
    }
    if is_console {
        config::keep_file();
    }
    let hub = status::new_hub();
    let code = if is_console {
        HostCode::default()
    } else {
        HostCode::for_station(format!("s{session}"))
    };
    let host = HostService::start(hub.clone(), code);
    let agent = super::ipc::Agent {
        cmds: host.commands(),
        autostart: Arc::new(watch::Sender::new(config::settings().autostart)),
        gate: host.gate().clone(),
    };
    tauri::async_runtime::spawn(super::ipc::serve(hub, agent));
    // 剪贴板里的文件交给托盘（见 super::clip）
    tauri::async_runtime::spawn(super::clip::serve());

    if handles.is_empty() {
        // 手动运行（调试）：一直运行到进程被结束
        loop {
            std::thread::park();
        }
    }
    unsafe {
        WaitForMultipleObjects(&handles, false, INFINITE);
    }
    info!("stopping the host");
    // 中止被控端：断开所有会话、关闭到服务器的连接（给 QUIC 一点时间把关闭帧发出去）
    drop(host);
    // 还有远程控制（连着的、断线了在等的）就当它结束了：先锁屏，再恢复本机的显示器（见 host::ending）
    crate::host::ending::shutdown();
    // 虚拟显示器恢复原样：停用它，防窥撤下的本机显示器放回去（服务最多等 5 秒，这里最多等 5 秒）
    // Apenas a sessão de console manipula o driver de monitor virtual / topologia física.
    if is_console {
        crate::host::virtual_display::shutdown();
    }
    std::thread::sleep(Duration::from_millis(300));
    for h in handles {
        unsafe {
            let _ = CloseHandle(h);
        }
    }
    0
}
