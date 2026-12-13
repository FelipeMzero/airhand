use std::mem::size_of;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, DEFAULT_GUI_FONT, GetStockObject, HBRUSH,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, ES_CENTER, ES_READONLY,
    GetCursorPos, GetMessageW, HMENU, IDI_APPLICATION, LoadCursorW, LoadIconW, MF_STRING, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOW, SendMessageW,
    SetForegroundWindow, SetWindowTextW, ShowWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_RBUTTONUP, WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU, WS_VISIBLE,
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_REFRESH_UI: u32 = WM_APP + 2;

const ID_BTN_NEW_CODE: usize = 101;
const ID_BTN_KICK: usize = 102;
const ID_BTN_HIDE: usize = 103;
const ID_TRAY_OPEN: usize = 201;
const ID_TRAY_KICK: usize = 202;
const ID_TRAY_EXIT: usize = 203;

#[derive(Clone, Default)]
pub struct UiSnapshot {
    pub host_id: String,
    pub pairing_code: String,
    pub pairing_locked: bool,
    pub status: String,
    pub peer: Option<String>,
    pub server: String,
}

#[derive(Clone, Copy)]
pub enum UiAction {
    NewCode,
    KickAll,
}

static SNAPSHOT: Mutex<UiSnapshot> = Mutex::new(UiSnapshot {
    host_id: String::new(),
    pairing_code: String::new(),
    pairing_locked: false,
    status: String::new(),
    peer: None,
    server: String::new(),
});

static MAIN_HWND: Mutex<isize> = Mutex::new(0);
static ACTION_TX: OnceLock<tokio::sync::mpsc::UnboundedSender<UiAction>> = OnceLock::new();

struct Controls {
    id_edit: isize,
    pair_edit: isize,
    status_label: isize,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn TrackPopupMenu(
        hmenu: HMENU,
        uflags: u32,
        x: i32,
        y: i32,
        nreserved: i32,
        hwnd: HWND,
        prcrect: *const std::ffi::c_void,
    ) -> i32;
}

static CONTROLS: Mutex<Option<Controls>> = Mutex::new(None);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn set_action_sender(tx: tokio::sync::mpsc::UnboundedSender<UiAction>) {
    let _ = ACTION_TX.set(tx);
}

pub fn update_snapshot(f: impl FnOnce(&mut UiSnapshot)) {
    {
        let mut g = SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut g);
    }
    let hwnd = *MAIN_HWND.lock().unwrap_or_else(|e| e.into_inner());
    if hwnd != 0 {
        unsafe {
            PostMessageW(hwnd as HWND, WM_REFRESH_UI, 0, 0);
        }
    }
}

fn apply_snapshot(hwnd: HWND) {
    let snap = SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let ctrl = CONTROLS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(c) = &*ctrl else {
        return;
    };
    let id_text = if snap.host_id.is_empty() {
        "Conectando...".to_string()
    } else {
        snap.host_id.clone()
    };
    let pair_text = if snap.pairing_locked {
        format!("{} (bloqueado)", snap.pairing_code)
    } else if snap.pairing_code.is_empty() {
        "------".to_string()
    } else {
        snap.pairing_code.clone()
    };
    let status_text = if let Some(p) = &snap.peer {
        format!("Em sessao remota: {p}\r\nServidor: {}", snap.server)
    } else if snap.status.is_empty() {
        format!("Iniciando...\r\nServidor: {}", snap.server)
    } else {
        format!("{}\r\nServidor: {}", snap.status, snap.server)
    };
    unsafe {
        SetWindowTextW(c.id_edit as HWND, wide(&id_text).as_ptr());
        SetWindowTextW(c.pair_edit as HWND, wide(&pair_text).as_ptr());
        SetWindowTextW(c.status_label as HWND, wide(&status_text).as_ptr());
        let _ = hwnd;
    }
}

fn add_tray_icon(hwnd: HWND) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
        let tip = wide("iRemote XP (Modo Legado)");
        let mut tip_buf = [0u16; 128];
        let len = tip.len().min(tip_buf.len());
        tip_buf[..len].copy_from_slice(&tip[..len]);
        nid.szTip = tip_buf;
        Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn remove_tray_icon(hwnd: HWND) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

unsafe fn create_ctrl(
    parent: HWND,
    class: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
) -> HWND {
    let c = wide(class);
    let t = wide(text);
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            c.as_ptr(),
            t.as_ptr(),
            style,
            x,
            y,
            w,
            h,
            parent,
            id as HMENU,
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        )
    };
    let font = unsafe { GetStockObject(DEFAULT_GUI_FONT as i32) };
    unsafe {
        SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
    }
    hwnd
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            unsafe {
                create_ctrl(
                    hwnd,
                    "STATIC",
                    "Codigo de Acesso (ID):",
                    WS_CHILD | WS_VISIBLE,
                    0,
                    16,
                    16,
                    320,
                    18,
                    0,
                );
                let id_edit = create_ctrl(
                    hwnd,
                    "EDIT",
                    "Conectando...",
                    WS_CHILD | WS_VISIBLE | ES_READONLY as u32 | ES_CENTER as u32,
                    0x0000_0200, // WS_EX_CLIENTEDGE
                    16,
                    36,
                    320,
                    26,
                    10,
                );
                create_ctrl(
                    hwnd,
                    "STATIC",
                    "Codigo de Pareamento (Senha):",
                    WS_CHILD | WS_VISIBLE,
                    0,
                    16,
                    72,
                    320,
                    18,
                    0,
                );
                let pair_edit = create_ctrl(
                    hwnd,
                    "EDIT",
                    "------",
                    WS_CHILD | WS_VISIBLE | ES_READONLY as u32 | ES_CENTER as u32,
                    0x0000_0200,
                    16,
                    92,
                    200,
                    26,
                    11,
                );
                create_ctrl(
                    hwnd,
                    "BUTTON",
                    "Novo Codigo",
                    WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
                    0,
                    224,
                    92,
                    112,
                    26,
                    ID_BTN_NEW_CODE,
                );
                let status_label = create_ctrl(
                    hwnd,
                    "STATIC",
                    "Iniciando...",
                    WS_CHILD | WS_VISIBLE,
                    0,
                    16,
                    130,
                    320,
                    38,
                    12,
                );
                create_ctrl(
                    hwnd,
                    "BUTTON",
                    "Desconectar Todos",
                    WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
                    0,
                    16,
                    178,
                    154,
                    28,
                    ID_BTN_KICK,
                );
                create_ctrl(
                    hwnd,
                    "BUTTON",
                    "Minimizar p/ Bandeja",
                    WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
                    0,
                    182,
                    178,
                    154,
                    28,
                    ID_BTN_HIDE,
                );
                let _ = (BS_AUTOCHECKBOX, BM_SETCHECK);
                *CONTROLS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Controls {
                    id_edit: id_edit as isize,
                    pair_edit: pair_edit as isize,
                    status_label: status_label as isize,
                });
                add_tray_icon(hwnd);
                apply_snapshot(hwnd);
            }
            0
        }
        WM_REFRESH_UI => {
            apply_snapshot(hwnd);
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            match id {
                ID_BTN_NEW_CODE => {
                    if let Some(tx) = ACTION_TX.get() {
                        let _ = tx.send(UiAction::NewCode);
                    }
                }
                ID_BTN_KICK | ID_TRAY_KICK => {
                    if let Some(tx) = ACTION_TX.get() {
                        let _ = tx.send(UiAction::KickAll);
                    }
                }
                ID_BTN_HIDE => unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                },
                ID_TRAY_OPEN => unsafe {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                },
                ID_TRAY_EXIT => unsafe {
                    DestroyWindow(hwnd);
                },
                _ => {}
            }
            0
        }
        WM_TRAY => {
            let ev = lparam as u32;
            if ev == WM_LBUTTONDBLCLK {
                unsafe {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                }
            } else if ev == WM_RBUTTONUP {
                unsafe {
                    let menu = CreatePopupMenu();
                    AppendMenuW(menu, MF_STRING, ID_TRAY_OPEN, wide("Abrir iRemote XP").as_ptr());
                    AppendMenuW(
                        menu,
                        MF_STRING,
                        ID_TRAY_KICK,
                        wide("Desconectar todos").as_ptr(),
                    );
                    AppendMenuW(menu, MF_STRING, ID_TRAY_EXIT, wide("Sair").as_ptr());
                    let mut pt = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut pt);
                    SetForegroundWindow(hwnd);
                    TrackPopupMenu(
                        menu,
                        TPM_LEFTALIGN | TPM_BOTTOMALIGN,
                        pt.x,
                        pt.y,
                        0,
                        hwnd,
                        std::ptr::null(),
                    );
                    DestroyMenu(menu);
                }
            }
            0
        }
        WM_CLOSE => {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
            0
        }
        WM_DESTROY => {
            remove_tray_icon(hwnd);
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub fn run_event_loop() {
    unsafe {
        let hinstance = GetModuleHandleW(std::ptr::null());
        let cls_name = wide("iRemoteXpMainClass");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: LoadIconW(std::ptr::null_mut(), IDI_APPLICATION),
            hCursor: LoadCursorW(std::ptr::null_mut(), 32512 as *const u16),
            hbrBackground: (COLOR_BTNFACE + 1) as HBRUSH,
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_name.as_ptr(),
        };
        RegisterClassW(&wc);

        let title = wide("iRemote XP — Acesso Remoto Legado");
        let hwnd = CreateWindowExW(
            0,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
            200,
            200,
            364,
            258,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        *MAIN_HWND.lock().unwrap_or_else(|e| e.into_inner()) = hwnd as isize;
        ShowWindow(hwnd, SW_SHOW);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
