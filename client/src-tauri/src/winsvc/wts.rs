//! Windows Terminal Services (RDS) helpers for enumerating active user stations
//! and querying session metadata (station name, domain/user, session ID, local IPs).

use std::collections::BTreeSet;

use airhand_proto::signal::HostMeta;
use windows::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SERVER_HANDLE, WTS_INFO_CLASS, WTS_SESSION_INFOW, WTSActive, WTSDomainName,
    WTSEnumerateSessionsW, WTSFreeMemory, WTSGetActiveConsoleSessionId,
    WTSQuerySessionInformationW, WTSUserName, WTSWinStationName,
};
use windows::core::PWSTR;

pub const NO_SESSION: u32 = 0xFFFF_FFFF;

/// Active physical console session ID, or `None` if switching or session 0.
pub fn active_console_session() -> Option<u32> {
    let s = unsafe { WTSGetActiveConsoleSessionId() };
    (s != NO_SESSION && s != 0).then_some(s)
}

/// Whether `session_id` is currently the physical console session.
pub fn is_console_session(session_id: u32) -> bool {
    active_console_session() == Some(session_id)
}

/// All interactive sessions that should run an Airhand host agent:
/// the active console session (even on the sign-in screen) plus every active RDS/RDP session
/// (`WTSActive`), skipping Session 0 (services).
pub fn active_sessions() -> Vec<u32> {
    let mut set = BTreeSet::new();
    if let Some(console) = active_console_session() {
        set.insert(console);
    }
    unsafe {
        let mut ptr: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
        let mut count: u32 = 0;
        if WTSEnumerateSessionsW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            0,
            1,
            &mut ptr,
            &mut count,
        )
        .is_ok()
            && !ptr.is_null()
        {
            let slice = std::slice::from_raw_parts(ptr, count as usize);
            for info in slice {
                if info.SessionId != 0
                    && info.SessionId != NO_SESSION
                    && info.State == WTSActive
                {
                    set.insert(info.SessionId);
                }
            }
            WTSFreeMemory(ptr.cast());
        }
    }
    set.into_iter().collect()
}

fn query_wts_string(session_id: u32, class: WTS_INFO_CLASS) -> Option<String> {
    unsafe {
        let mut buf = PWSTR::null();
        let mut bytes: u32 = 0;
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            session_id,
            class,
            &mut buf,
            &mut bytes,
        )
        .ok()?;
        if buf.is_null() {
            return None;
        }
        let s = buf.to_string().ok();
        WTSFreeMemory(buf.0.cast());
        s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    }
}

/// Live metadata for `session_id`: local LAN IPs, WTS session ID, station name (`Console`,
/// `RDP-Tcp#1`, ...), and logged-in username (`DOMAIN\user` or `user`).
pub fn query_session_meta(session_id: u32) -> HostMeta {
    let station = query_wts_string(session_id, WTSWinStationName)
        .or_else(|| is_console_session(session_id).then(|| "Console".to_string()))
        .unwrap_or_default();
    let user = query_wts_string(session_id, WTSUserName);
    let domain = query_wts_string(session_id, WTSDomainName);
    let username = match (domain, user) {
        (Some(d), Some(u)) => {
            let local_host = crate::sysinfo::host_identity().0;
            if d.eq_ignore_ascii_case(&local_host) {
                u
            } else {
                format!("{d}\\{u}")
            }
        }
        (None, Some(u)) => u,
        _ => String::new(),
    };
    HostMeta {
        local_ips: airhand_link::direct::local_ips(),
        session_id: Some(session_id),
        station,
        username,
    }
}

/// Live metadata for the current process's Windows session.
pub fn current_session_meta() -> HostMeta {
    query_session_meta(super::ipc::my_session())
}
