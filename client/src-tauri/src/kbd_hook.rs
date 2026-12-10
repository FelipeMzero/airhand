//! Captura nativa de atalhos de teclado do Windows (`WH_KEYBOARD_LL`) com isolamento estrito à área remota.
//!
//! No Windows, atalhos do sistema (`Win+*`, `Alt+Tab`, `Alt+F4`, `Alt+Esc`, `Alt+Space`, `Ctrl+Esc`,
//! `Ctrl+Shift+Esc`, `PrintScreen`, `F1–F24`, teclas de mídia/navegador) e hotkeys globais de outros
//! programas (`RegisterHotKey`, troca de idioma `Ctrl+Shift`/`Alt+Shift`, atalhos do WebView2 `Ctrl+W/R/F/I`)
//! são processados antes do WebView2.
//!
//! Arquitetura sem latência de IPC:
//! * Enquanto existir uma sessão remota ativa (e "Capturar atalhos do Windows" estiver habilitado),
//!   o gancho `WH_KEYBOARD_LL` permanece instalado em thread dedicada (`GetMessageW`) — sem recriar
//!   thread nem reinstalar hook quando o mouse entra ou sai da tela.
//! * A cada tecla, a callback faz hit-test síncrono em < 5 µs no Win32:
//!   1. `GetForegroundWindow()` deve ser uma janela do `iRemote` (principal ou popout) com área remota registrada;
//!   2. `GetCursorPos()` + `WindowFromPoint()` confirma que nenhuma janela local está sobreposta sob o cursor;
//!   3. `ScreenToClient(fg)` confirma que o cursor está estritamente dentro do retângulo da área remota.
//! * Cursor DENTRO da área remota: todos os atalhos (`Win`, `AltLeft`, `Ctrl` não-AltGr, `F1–F24`,
//!   `PrintScreen`, `ContextMenu`, mídia) são bloqueados localmente (`LRESULT(1)`) e enviados
//!   exclusivamente ao computador remoto, preservando 100% digitação normal, `Shift` e `AltGr` ABNT2.
//! * Cursor FORA da área remota (toolbar, abas, barra de tarefas, outro monitor ou outro app):
//!   novas teclas passam imediatamente ao Windows local; `keyup` de modificadores previamente engolidos
//!   são silenciados (`SwallowSilent`) e `ReleaseAll` é emitido ao remoto para nunca deixar tecla presa
//!   nem ativar menu local com `Alt UP` / `Win UP` órfão.

use serde::{Deserialize, Serialize};

/// Retângulo da área remota em pixels físicos relativos à área cliente de uma janela do iRemote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewportRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl ViewportRect {
    pub fn contains(&self, px: i32, py: i32) -> bool {
        self.width > 0
            && self.height > 0
            && px >= self.x
            && py >= self.y
            && px < self.x.saturating_add(self.width)
            && py < self.y.saturating_add(self.height)
    }
}

/// Geometria de uma área remota enviada pelo frontend (janela principal `"main"` ou popout `"popout-..."`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteViewport {
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl RemoteViewport {
    pub fn rect(&self) -> ViewportRect {
        ViewportRect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Estado dos modificadores no instante em que uma tecla foi interceptada pelo gancho.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyMods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// Evento emitido pelo gancho nativo para o frontend da consola.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NativeKeyEvent {
    #[serde(rename_all = "camelCase")]
    Key {
        code: &'static str,
        down: bool,
        mods: KeyMods,
        #[serde(skip_serializing_if = "Option::is_none")]
        window_label: Option<String>,
    },
    /// `Ctrl + Alt + End` → dispara `Ctrl + Alt + Del` (`SendSAS`) no Windows remoto.
    #[serde(rename_all = "camelCase")]
    Sas {
        #[serde(skip_serializing_if = "Option::is_none")]
        window_label: Option<String>,
    },
    /// `Ctrl + Alt + Home` → pausa a captura de atalhos do Windows e solta todas as teclas remotas.
    EscapeGrab,
    /// `Ctrl + Alt + Shift + M` → alterna o modo jogo do mouse mesmo com `AltLeft`/`Ctrl` interceptados.
    #[serde(rename_all = "camelCase")]
    ToggleGame {
        #[serde(skip_serializing_if = "Option::is_none")]
        window_label: Option<String>,
    },
    /// Cursor saiu da área remota ou foco saiu do iRemote enquanto teclas estavam pressionadas: liberar tudo no remoto.
    ReleaseAll,
}

impl NativeKeyEvent {
    #[cfg(windows)]
    fn with_window_label(self, label: String) -> Self {
        match self {
            NativeKeyEvent::Key {
                code, down, mods, ..
            } => NativeKeyEvent::Key {
                code,
                down,
                mods,
                window_label: Some(label),
            },
            NativeKeyEvent::Sas { .. } => NativeKeyEvent::Sas {
                window_label: Some(label),
            },
            NativeKeyEvent::ToggleGame { .. } => NativeKeyEvent::ToggleGame {
                window_label: Some(label),
            },
            other => other,
        }
    }
}

/// Decisão do estado do gancho para uma mensagem de teclado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Decision {
    /// Deixa o Windows / WebView2 processar normalmente.
    Pass,
    /// Deixa o Windows processar normalmente, mas pede ao remoto para soltar teclas presas (saída da área remota / perda de foco).
    PassAndReleaseAll,
    /// Bloqueia localmente (`LRESULT(1)`) sem enviar evento ao remoto (ex.: keyup de atalho/modificador já consumido).
    SwallowSilent,
    /// Bloqueia localmente (`LRESULT(1)`) sem encaminhar a tecla, mas pede ao remoto para soltar todas as teclas presas.
    SwallowSilentAndReleaseAll,
    /// Bloqueia localmente (`LRESULT(1)`) e despacha o evento nativo ao frontend.
    Swallow(NativeKeyEvent),
}

// Constantes Win32 VK_* (mantidas aqui para compilar testes unitários em qualquer plataforma).
const VK_CANCEL: u32 = 0x03;
const VK_PAUSE: u32 = 0x13;
const VK_ESCAPE: u32 = 0x1B;
const VK_END: u32 = 0x23;
const VK_HOME: u32 = 0x24;
const VK_SNAPSHOT: u32 = 0x2C;
const VK_M: u32 = 0x4D;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;
const VK_APPS: u32 = 0x5D;
const VK_F1: u32 = 0x70;
const VK_F24: u32 = 0x87;
const VK_NUMLOCK: u32 = 0x90;
const VK_SCROLL: u32 = 0x91;
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;
const VK_BROWSER_BACK: u32 = 0xA6;
const VK_LAUNCH_APP2: u32 = 0xB7;

/// Converte `(vkCode, scanCode, extended)` do Windows (`KBDLLHOOKSTRUCT`) no código W3C
/// `KeyboardEvent.code` correspondente (1:1 com `host::input::keymap`).
pub fn scan_to_code(vk: u32, scan: u32, extended: bool) -> Option<&'static str> {
    match vk {
        VK_LWIN => return Some("MetaLeft"),
        VK_RWIN => return Some("MetaRight"),
        VK_APPS => return Some("ContextMenu"),
        VK_SNAPSHOT => return Some("PrintScreen"),
        VK_PAUSE => return Some("Pause"),
        VK_CANCEL => return Some("Cancel"),
        VK_NUMLOCK => return Some("NumLock"),
        VK_SCROLL => return Some("ScrollLock"),
        VK_LSHIFT => return Some("ShiftLeft"),
        VK_RSHIFT => return Some("ShiftRight"),
        VK_LCONTROL => return Some("ControlLeft"),
        VK_RCONTROL => return Some("ControlRight"),
        VK_LMENU => return Some("AltLeft"),
        VK_RMENU => return Some("AltRight"),
        0xA6 => return Some("BrowserBack"),
        0xA7 => return Some("BrowserForward"),
        0xA8 => return Some("BrowserRefresh"),
        0xA9 => return Some("BrowserStop"),
        0xAA => return Some("BrowserSearch"),
        0xAB => return Some("BrowserFavorites"),
        0xAC => return Some("BrowserHome"),
        0xAD => return Some("AudioVolumeMute"),
        0xAE => return Some("AudioVolumeDown"),
        0xAF => return Some("AudioVolumeUp"),
        0xB0 => return Some("MediaTrackNext"),
        0xB1 => return Some("MediaTrackPrevious"),
        0xB2 => return Some("MediaStop"),
        0xB3 => return Some("MediaPlayPause"),
        0xB4 => return Some("LaunchMail"),
        0xB5 => return Some("MediaSelect"),
        0xB6 => return Some("LaunchApp1"),
        0xB7 => return Some("LaunchApp2"),
        _ => {}
    }

    let sc = scan & 0xFF;
    let code = if extended {
        match sc {
            0x10 => "MediaTrackPrevious",
            0x19 => "MediaTrackNext",
            0x1C => "NumpadEnter",
            0x1D => "ControlRight",
            0x20 => "AudioVolumeMute",
            0x21 => "LaunchApp2",
            0x22 => "MediaPlayPause",
            0x24 => "MediaStop",
            0x2E => "AudioVolumeDown",
            0x30 => "AudioVolumeUp",
            0x32 => "BrowserHome",
            0x35 => "NumpadDivide",
            0x37 => "PrintScreen",
            0x38 => "AltRight",
            0x45 => "NumLock",
            0x46 => "Cancel",
            0x47 => "Home",
            0x48 => "ArrowUp",
            0x49 => "PageUp",
            0x4B => "ArrowLeft",
            0x4D => "ArrowRight",
            0x4F => "End",
            0x50 => "ArrowDown",
            0x51 => "PageDown",
            0x52 => "Insert",
            0x53 => "Delete",
            0x5B => "MetaLeft",
            0x5C => "MetaRight",
            0x5D => "ContextMenu",
            0x5E => "Power",
            0x5F => "Sleep",
            0x63 => "WakeUp",
            0x65 => "BrowserSearch",
            0x66 => "BrowserFavorites",
            0x67 => "BrowserRefresh",
            0x68 => "BrowserStop",
            0x69 => "BrowserForward",
            0x6A => "BrowserBack",
            0x6B => "LaunchApp1",
            0x6C => "LaunchMail",
            0x6D => "MediaSelect",
            _ => return None,
        }
    } else {
        match sc {
            0x01 => "Escape",
            0x02 => "Digit1",
            0x03 => "Digit2",
            0x04 => "Digit3",
            0x05 => "Digit4",
            0x06 => "Digit5",
            0x07 => "Digit6",
            0x08 => "Digit7",
            0x09 => "Digit8",
            0x0A => "Digit9",
            0x0B => "Digit0",
            0x0C => "Minus",
            0x0D => "Equal",
            0x0E => "Backspace",
            0x0F => "Tab",
            0x10 => "KeyQ",
            0x11 => "KeyW",
            0x12 => "KeyE",
            0x13 => "KeyR",
            0x14 => "KeyT",
            0x15 => "KeyY",
            0x16 => "KeyU",
            0x17 => "KeyI",
            0x18 => "KeyO",
            0x19 => "KeyP",
            0x1A => "BracketLeft",
            0x1B => "BracketRight",
            0x1C => "Enter",
            0x1D => "ControlLeft",
            0x1E => "KeyA",
            0x1F => "KeyS",
            0x20 => "KeyD",
            0x21 => "KeyF",
            0x22 => "KeyG",
            0x23 => "KeyH",
            0x24 => "KeyJ",
            0x25 => "KeyK",
            0x26 => "KeyL",
            0x27 => "Semicolon",
            0x28 => "Quote",
            0x29 => "Backquote",
            0x2A => "ShiftLeft",
            0x2B => "Backslash",
            0x2C => "KeyZ",
            0x2D => "KeyX",
            0x2E => "KeyC",
            0x2F => "KeyV",
            0x30 => "KeyB",
            0x31 => "KeyN",
            0x32 => "KeyM",
            0x33 => "Comma",
            0x34 => "Period",
            0x35 => "Slash",
            0x36 => "ShiftRight",
            0x37 => "NumpadMultiply",
            0x38 => "AltLeft",
            0x39 => "Space",
            0x3A => "CapsLock",
            0x3B => "F1",
            0x3C => "F2",
            0x3D => "F3",
            0x3E => "F4",
            0x3F => "F5",
            0x40 => "F6",
            0x41 => "F7",
            0x42 => "F8",
            0x43 => "F9",
            0x44 => "F10",
            0x46 => "ScrollLock",
            0x47 => "Numpad7",
            0x48 => "Numpad8",
            0x49 => "Numpad9",
            0x4A => "NumpadSubtract",
            0x4B => "Numpad4",
            0x4C => "Numpad5",
            0x4D => "Numpad6",
            0x4E => "NumpadAdd",
            0x4F => "Numpad1",
            0x50 => "Numpad2",
            0x51 => "Numpad3",
            0x52 => "Numpad0",
            0x53 => "NumpadDecimal",
            0x56 => "IntlBackslash",
            0x57 => "F11",
            0x58 => "F12",
            0x59 => "NumpadEqual",
            0x64 => "F13",
            0x65 => "F14",
            0x66 => "F15",
            0x67 => "F16",
            0x68 => "F17",
            0x69 => "F18",
            0x6A => "F19",
            0x6B => "F20",
            0x6C => "F21",
            0x6D => "F22",
            0x6E => "F23",
            0x70 => "KanaMode",
            0x73 => "IntlRo",
            0x76 => "F24",
            0x79 => "Convert",
            0x7B => "NonConvert",
            0x7D => "IntlYen",
            0x7E => "NumpadComma",
            0xF1 => "Lang2",
            0xF2 => "Lang1",
            _ => return None,
        }
    };
    Some(code)
}

/// Máquina de estados pura (O(1), sem alocação) usada dentro da callback `WH_KEYBOARD_LL`.
pub(crate) struct HookState {
    win_l: bool,
    win_r: bool,
    alt_l: bool,
    ctrl_l: bool,
    ctrl_r: bool,
    shift_l: bool,
    shift_r: bool,
    /// Teclas cujo keydown foi bloqueado localmente e enviado ao remoto (keyup deve ir ao remoto ou ser silenciado).
    swallowed: [bool; 256],
    /// Teclas cujo keydown disparou ação especial (SAS/EscapeGrab/ToggleGame) e cujo keyup deve ser silenciado.
    silent_up: [bool; 256],
    swallowed_count: usize,
    /// Verdadeiro quando o remoto recebeu pelo menos um keydown engolido que ainda precisa ser solto se o foco/cursor sair.
    remote_needs_release: bool,
}

impl HookState {
    pub const fn new() -> Self {
        Self {
            win_l: false,
            win_r: false,
            alt_l: false,
            ctrl_l: false,
            ctrl_r: false,
            shift_l: false,
            shift_r: false,
            swallowed: [false; 256],
            silent_up: [false; 256],
            swallowed_count: 0,
            remote_needs_release: false,
        }
    }

    pub fn reset(&mut self) -> bool {
        let had = self.remote_needs_release
            || self.swallowed_count > 0
            || self.win_l
            || self.win_r
            || self.alt_l
            || self.ctrl_l
            || self.ctrl_r;
        *self = Self::new();
        had
    }

    #[cfg(windows)]
    pub fn sync_passive_mods(&mut self, shift_l: bool, shift_r: bool) {
        self.shift_l = shift_l;
        self.shift_r = shift_r;
    }

    fn mods(&self) -> KeyMods {
        KeyMods {
            ctrl: self.ctrl_l || self.ctrl_r,
            alt: self.alt_l,
            shift: self.shift_l || self.shift_r,
            meta: self.win_l || self.win_r,
        }
    }

    fn mark_swallowed(&mut self, idx: usize) {
        if !self.swallowed[idx] {
            self.swallowed[idx] = true;
            self.swallowed_count += 1;
        }
        self.remote_needs_release = true;
    }

    fn clear_swallowed(&mut self, idx: usize) -> bool {
        if self.swallowed[idx] {
            self.swallowed[idx] = false;
            self.swallowed_count = self.swallowed_count.saturating_sub(1);
            if self.swallowed_count == 0 {
                self.remote_needs_release = false;
            }
            true
        } else {
            false
        }
    }

    fn take_remote_release(&mut self) -> bool {
        let had = self.remote_needs_release;
        self.remote_needs_release = false;
        had
    }

    /// Converte todas as teclas atualmente engolidas em `silent_up` (usado no `Ctrl+Alt+Home` para não vazar keyup órfão).
    fn silence_all_swallowed(&mut self) {
        for i in 0..256 {
            if self.swallowed[i] {
                self.swallowed[i] = false;
                self.silent_up[i] = true;
            }
        }
        self.swallowed_count = 0;
        self.remote_needs_release = false;
        self.win_l = false;
        self.win_r = false;
        self.alt_l = false;
        self.ctrl_l = false;
        self.ctrl_r = false;
    }

    /// Decide o que fazer com um evento de teclado bruto do Windows.
    ///
    /// `in_remote_area` deve ser verdadeiro apenas quando a janela em primeiro plano é do `iRemote`,
    /// o cursor está estritamente dentro do retângulo da área remota e nenhuma outra janela cobre esse ponto.
    pub fn process(
        &mut self,
        vk: u32,
        scan: u32,
        extended: bool,
        down: bool,
        in_remote_area: bool,
    ) -> Decision {
        // AltGr no teclado brasileiro ABNT2 gera um VK_LCONTROL sintético com scanCode 0x21D antes do VK_RMENU.
        // Nunca interceptar AltGr nem tratar o 0x21D como Ctrl esquerdo real.
        let is_altgr_ctrl = vk == VK_LCONTROL && (scan & 0x200) != 0;
        if is_altgr_ctrl || vk == VK_RMENU {
            return Decision::Pass;
        }

        let idx = (vk & 0xFF) as usize;

        if !in_remote_area {
            // Limpa modificadores interceptados ao operar fora da área remota.
            self.win_l = false;
            self.win_r = false;
            self.alt_l = false;
            self.ctrl_l = false;
            self.ctrl_r = false;
            if !down {
                match vk {
                    VK_LSHIFT => self.shift_l = false,
                    VK_RSHIFT => self.shift_r = false,
                    _ => {}
                }
                // Se o keydown foi engolido enquanto o cursor estava na área remota, silencia o keyup
                // para evitar que Alt UP / Win UP / Ctrl UP órfão ative menus ou atalhos no Windows local.
                if self.silent_up[idx] {
                    self.silent_up[idx] = false;
                    return if self.take_remote_release() {
                        Decision::SwallowSilentAndReleaseAll
                    } else {
                        Decision::SwallowSilent
                    };
                }
                // Só consome remote_needs_release se a tecla realmente foi engolida. clear_swallowed()
                // zera a flag quando swallowed_count chega a 0, então take_remote_release() precisa
                // vir antes; se a tecla não foi engolida, a flag fica para o PassAndReleaseAll abaixo.
                if self.swallowed[idx] {
                    let needs_release = self.take_remote_release();
                    self.clear_swallowed(idx);
                    return if needs_release {
                        Decision::SwallowSilentAndReleaseAll
                    } else {
                        Decision::SwallowSilent
                    };
                }
            } else {
                match vk {
                    VK_LSHIFT => self.shift_l = true,
                    VK_RSHIFT => self.shift_r = true,
                    _ => {}
                }
            }
            if self.take_remote_release() {
                return Decision::PassAndReleaseAll;
            }
            return Decision::Pass;
        }

        // ── Cursor DENTRO da área remota com janela do iRemote em primeiro plano ──

        if !down {
            match vk {
                VK_LWIN => self.win_l = false,
                VK_RWIN => self.win_r = false,
                VK_LMENU => self.alt_l = false,
                VK_LCONTROL => self.ctrl_l = false,
                VK_RCONTROL => self.ctrl_r = false,
                VK_LSHIFT => self.shift_l = false,
                VK_RSHIFT => self.shift_r = false,
                _ => {}
            }
            if self.silent_up[idx] {
                self.silent_up[idx] = false;
                return Decision::SwallowSilent;
            }
            if self.clear_swallowed(idx) {
                if let Some(code) = scan_to_code(vk, scan, extended) {
                    return Decision::Swallow(NativeKeyEvent::Key {
                        code,
                        down: false,
                        mods: self.mods(),
                        window_label: None,
                    });
                }
                return Decision::SwallowSilent;
            }
            return Decision::Pass;
        }

        // KEYDOWN dentro da área remota: rastreio passivo de Shift (digitação normal com maiúsculas/acentos continua no WebView2).
        match vk {
            VK_LSHIFT => self.shift_l = true,
            VK_RSHIFT => self.shift_r = true,
            _ => {}
        }

        let ctrl = self.ctrl_l || self.ctrl_r;
        let shift = self.shift_l || self.shift_r;
        let win = self.win_l || self.win_r;

        // 1. Ctrl + AltLeft + Home → pausa captura de atalhos e libera foco local (padrão RDP / mstsc).
        if ctrl && self.alt_l && vk == VK_HOME {
            self.silence_all_swallowed();
            self.silent_up[idx] = true;
            return Decision::Swallow(NativeKeyEvent::EscapeGrab);
        }

        // 2. Ctrl + AltLeft + End → envia Ctrl + Alt + Del (SendSAS) ao Windows remoto (padrão RDP / mstsc).
        if ctrl && self.alt_l && vk == VK_END {
            self.silent_up[idx] = true;
            return Decision::Swallow(NativeKeyEvent::Sas { window_label: None });
        }

        // 3. Ctrl + AltLeft + Shift + M → alterna modo jogo do mouse mesmo com Ctrl/AltLeft interceptados.
        if ctrl && self.alt_l && shift && vk == VK_M {
            self.silent_up[idx] = true;
            return Decision::Swallow(NativeKeyEvent::ToggleGame { window_label: None });
        }

        // 4. Isolamento total de atalhos dentro da área remota:
        //    Win+*, AltLeft+*, Ctrl+* (exceto AltGr), F1-F24, PrintScreen, ContextMenu, Pause, ScrollLock, Browser/Media.
        let is_win_key = vk == VK_LWIN || vk == VK_RWIN;
        let is_alt_left = vk == VK_LMENU;
        let is_ctrl_key = vk == VK_LCONTROL || vk == VK_RCONTROL;
        let is_fn_key = (VK_F1..=VK_F24).contains(&vk);
        let is_special_os_key = matches!(
            vk,
            VK_SNAPSHOT | VK_APPS | VK_SCROLL | VK_PAUSE | VK_CANCEL
        ) || (VK_BROWSER_BACK..=VK_LAUNCH_APP2).contains(&vk);

        let should_intercept = is_win_key
            || is_alt_left
            || is_ctrl_key
            || win
            || self.alt_l
            || ctrl
            || is_fn_key
            || is_special_os_key;
        if !should_intercept {
            return Decision::Pass;
        }

        match vk {
            VK_LWIN => self.win_l = true,
            VK_RWIN => self.win_r = true,
            VK_LMENU => self.alt_l = true,
            VK_LCONTROL => self.ctrl_l = true,
            VK_RCONTROL => self.ctrl_r = true,
            _ => {}
        }

        let Some(code) = scan_to_code(vk, scan, extended) else {
            return Decision::Pass;
        };
        self.mark_swallowed(idx);
        Decision::Swallow(NativeKeyEvent::Key {
            code,
            down: true,
            mods: self.mods(),
            window_label: None,
        })
    }
}

// ───────────────────────────── Implementação Win32 (WH_KEYBOARD_LL) ─────────────────────────────

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::{LazyLock, Mutex, mpsc};
    use std::thread::JoinHandle;

    use tauri::{AppHandle, Emitter, Manager};
    use tracing::{info, warn};
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GA_ROOT, GA_ROOTOWNER, GetAncestor, GetCursorPos,
        GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION, HHOOK,
        KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, MSG, PM_NOREMOVE, PeekMessageW,
        PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN,
        WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WindowFromPoint,
    };

    use super::{Decision, HookState, NativeKeyEvent, RemoteViewport, ViewportRect};

    #[derive(Debug, Clone)]
    struct RegisteredViewport {
        hwnd: isize,
        label: String,
        rect: ViewportRect,
    }

    struct HookRuntime {
        stop: std::sync::Arc<AtomicBool>,
        thread_id: std::sync::Arc<AtomicU32>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for HookRuntime {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            let id = self.thread_id.load(Ordering::Acquire);
            if id != 0 {
                let _ = unsafe { PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    static RUNTIME: LazyLock<Mutex<Option<HookRuntime>>> = LazyLock::new(|| Mutex::new(None));
    static EVENT_TX: LazyLock<Mutex<Option<mpsc::Sender<NativeKeyEvent>>>> =
        LazyLock::new(|| Mutex::new(None));
    static STATE: LazyLock<Mutex<HookState>> = LazyLock::new(|| Mutex::new(HookState::new()));
    static VIEWPORTS: LazyLock<Mutex<Vec<RegisteredViewport>>> =
        LazyLock::new(|| Mutex::new(Vec::new()));
    static OUR_PID: LazyLock<u32> = LazyLock::new(|| unsafe { GetCurrentProcessId() });

    fn hwnd_belongs_to_us(hwnd: HWND) -> bool {
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        pid == *OUR_PID
    }

    /// Hit-test síncrono em Win32 (< 5 µs): verifica se a janela em primeiro plano pertence ao `iRemote`,
    /// possui uma área remota ativa registrada, o cursor está dentro desse retângulo e nenhuma outra
    /// janela local está sobreposta sobre esse ponto.
    fn active_viewport_label() -> Option<String> {
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return None;
        }
        let fg_root = {
            let r = unsafe { GetAncestor(fg, GA_ROOTOWNER) };
            if r.0.is_null() { fg } else { r }
        };
        if !hwnd_belongs_to_us(fg) && !hwnd_belongs_to_us(fg_root) {
            return None;
        }

        let matched: Option<(HWND, String, ViewportRect)> = {
            let Ok(vps) = VIEWPORTS.try_lock() else {
                return None;
            };
            if vps.is_empty() {
                // Fallback de compatibilidade caso `set_enabled(true)` legado seja chamado sem viewports.
                return Some(crate::CONSOLE.to_string());
            }
            vps.iter()
                .find(|v| v.hwnd == fg.0 as isize || v.hwnd == fg_root.0 as isize)
                .map(|v| (HWND(v.hwnd as *mut _), v.label.clone(), v.rect))
        };

        let (win_hwnd, label, rect) = matched?;
        let mut screen_pt = POINT::default();
        if unsafe { GetCursorPos(&mut screen_pt) }.is_err() {
            return None;
        }

        // Verifica oclusão: se outra janela local (ex.: diálogo/notificação) estiver acima sob o cursor, não captura.
        let hit = unsafe { WindowFromPoint(screen_pt) };
        if !hit.0.is_null() {
            let hit_root = unsafe { GetAncestor(hit, GA_ROOT) };
            let hit_owner = unsafe { GetAncestor(hit, GA_ROOTOWNER) };
            if hit != win_hwnd && hit_root != win_hwnd && hit_owner != win_hwnd {
                return None;
            }
        }

        let mut client_pt = screen_pt;
        if !unsafe { ScreenToClient(win_hwnd, &mut client_pt) }.as_bool() {
            return None;
        }
        if rect.contains(client_pt.x, client_pt.y) {
            Some(label)
        } else {
            None
        }
    }

    fn send_event(ev: NativeKeyEvent) {
        if let Ok(guard) = EVENT_TX.try_lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.send(ev);
        }
    }

    unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            // Nunca intercepta eventos injetados (evita loop ao controlar localhost / acessibilidade).
            if !k.flags.contains(LLKHF_INJECTED) {
                let msg = wparam.0 as u32;
                let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
                let up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
                if down || up {
                    let extended = k.flags.contains(LLKHF_EXTENDED);
                    let active_label = active_viewport_label();
                    let in_remote_area = active_label.is_some();
                    let decision = if let Ok(mut st) = STATE.try_lock() {
                        st.process(k.vkCode, k.scanCode, extended, down, in_remote_area)
                    } else {
                        Decision::Pass
                    };
                    match decision {
                        Decision::Pass => {}
                        Decision::PassAndReleaseAll => send_event(NativeKeyEvent::ReleaseAll),
                        Decision::SwallowSilent => return LRESULT(1),
                        Decision::SwallowSilentAndReleaseAll => {
                            send_event(NativeKeyEvent::ReleaseAll);
                            return LRESULT(1);
                        }
                        Decision::Swallow(ev) => {
                            let ev = match active_label {
                                Some(label) => ev.with_window_label(label),
                                None => ev,
                            };
                            send_event(ev);
                            return LRESULT(1);
                        }
                    }
                }
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    fn resolve_viewports(app: &AppHandle, viewports: &[RemoteViewport]) -> Vec<RegisteredViewport> {
        let mut out = Vec::with_capacity(viewports.len());
        for vp in viewports {
            let rect = vp.rect();
            if rect.width <= 0 || rect.height <= 0 {
                continue;
            }
            if let Some(win) = app.get_webview_window(&vp.label)
                && let Ok(hwnd) = win.hwnd()
            {
                out.push(RegisteredViewport {
                    hwnd: hwnd.0 as isize,
                    label: vp.label.clone(),
                    rect,
                });
            }
        }
        out
    }

    /// Atualiza o estado do gancho e os retângulos das áreas remotas (janela principal + popouts).
    /// Se o gancho já estiver instalado, atualiza apenas os retângulos em memória sem recriar a thread.
    pub fn set_grab_state(app: &AppHandle, enabled: bool, viewports: Vec<RemoteViewport>) {
        let resolved = if enabled {
            resolve_viewports(app, &viewports)
        } else {
            Vec::new()
        };
        let active = enabled && !resolved.is_empty();
        if let Ok(mut vps) = VIEWPORTS.lock() {
            *vps = resolved;
        }
        set_enabled_internal(app, active);
    }

    pub fn set_enabled(app: &AppHandle, enabled: bool) {
        if !enabled
            && let Ok(mut vps) = VIEWPORTS.lock()
        {
            vps.clear();
        }
        set_enabled_internal(app, enabled);
    }

    pub fn remove_window(label: &str) {
        if let Ok(mut vps) = VIEWPORTS.lock() {
            vps.retain(|v| v.label != label);
        }
    }

    fn set_enabled_internal(app: &AppHandle, enabled: bool) {
        let mut rt = RUNTIME.lock().unwrap();
        if !enabled {
            if rt.take().is_some() {
                let had_swallowed = STATE.lock().map(|mut st| st.reset()).unwrap_or(false);
                if had_swallowed {
                    let _ = app.emit_to(crate::CONSOLE, "native-key", &NativeKeyEvent::ReleaseAll);
                }
                *EVENT_TX.lock().unwrap() = None;
                info!("Windows system keyboard shortcut grab disabled");
            }
            return;
        }
        if rt.is_some() {
            return;
        }

        if let Ok(mut st) = STATE.lock() {
            st.reset();
            let is_down = |vk: u32| (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0;
            st.sync_passive_mods(is_down(super::VK_LSHIFT), is_down(super::VK_RSHIFT));
        }
        let (tx, rx) = mpsc::channel::<NativeKeyEvent>();
        *EVENT_TX.lock().unwrap() = Some(tx);

        // Thread dedicada para despachar eventos para o frontend sem nunca bloquear a callback do gancho.
        let app_handle = app.clone();
        let _ = std::thread::Builder::new()
            .name("airhand-kbd-dispatch".into())
            .spawn(move || {
                while let Ok(ev) = rx.recv() {
                    let _ = app_handle.emit_to(crate::CONSOLE, "native-key", &ev);
                }
            });

        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let thread_id = std::sync::Arc::new(AtomicU32::new(0));
        let (s, tid) = (stop.clone(), thread_id.clone());
        let thread = std::thread::Builder::new()
            .name("airhand-kbd-grab".into())
            .spawn(move || {
                // Inicializa a fila de mensagens antes de publicar tid e instalar o hook.
                let mut msg = MSG::default();
                let _ = unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE) };
                tid.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
                if s.load(Ordering::Acquire) {
                    return;
                }
                let module = unsafe { GetModuleHandleW(None) }
                    .ok()
                    .map(|m| HINSTANCE(m.0));
                let hook: HHOOK = match unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), module, 0)
                } {
                    Ok(h) => h,
                    Err(e) => {
                        warn!("failed to install Windows keyboard hook: {e}");
                        return;
                    }
                };
                info!("Windows system keyboard shortcut grab enabled");
                while !s.load(Ordering::Acquire) {
                    let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                    if ret.0 <= 0 {
                        break;
                    }
                    unsafe { DispatchMessageW(&msg) };
                }
                let _ = unsafe { UnhookWindowsHookEx(hook) };
            })
            .map_err(|e| warn!("failed to spawn keyboard hook thread: {e}"))
            .ok();

        *rt = Some(HookRuntime {
            stop,
            thread_id,
            thread,
        });
    }

    pub fn shutdown() {
        let mut rt = RUNTIME.lock().unwrap();
        rt.take();
        if let Ok(mut vps) = VIEWPORTS.lock() {
            vps.clear();
        }
        if let Ok(mut st) = STATE.lock() {
            st.reset();
        }
        *EVENT_TX.lock().unwrap() = None;
    }
}

#[cfg(not(windows))]
mod imp {
    use tauri::AppHandle;

    use super::RemoteViewport;

    pub fn set_grab_state(_app: &AppHandle, _enabled: bool, _viewports: Vec<RemoteViewport>) {}
    pub fn set_enabled(_app: &AppHandle, _enabled: bool) {}
    pub fn remove_window(_label: &str) {}
    pub fn shutdown() {}
}

pub fn set_grab_state(app: &tauri::AppHandle, enabled: bool, viewports: Vec<RemoteViewport>) {
    imp::set_grab_state(app, enabled, viewports);
}

pub fn set_enabled(app: &tauri::AppHandle, enabled: bool) {
    imp::set_enabled(app, enabled);
}

pub fn remove_window(label: &str) {
    imp::remove_window(label);
}

pub fn shutdown() {
    imp::shutdown();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_rect_hit_test_handles_positive_and_negative_coords() {
        let r = ViewportRect {
            x: 100,
            y: 50,
            width: 800,
            height: 600,
        };
        assert!(r.contains(100, 50));
        assert!(r.contains(899, 649));
        assert!(!r.contains(99, 50));
        assert!(!r.contains(100, 49));
        assert!(!r.contains(900, 50));
        assert!(!r.contains(100, 650));

        let empty = ViewportRect {
            x: 0,
            y: 0,
            width: 0,
            height: 100,
        };
        assert!(!empty.contains(0, 0));

        let neg = ViewportRect {
            x: -1920,
            y: -100,
            width: 1920,
            height: 1080,
        };
        assert!(neg.contains(-1, 0));
        assert!(!neg.contains(0, 0));
    }

    #[test]
    fn maps_windows_and_abnt2_scancodes() {
        assert_eq!(scan_to_code(VK_LWIN, 0x5B, true), Some("MetaLeft"));
        assert_eq!(scan_to_code(VK_RWIN, 0x5C, true), Some("MetaRight"));
        assert_eq!(scan_to_code(VK_SNAPSHOT, 0x37, true), Some("PrintScreen"));
        assert_eq!(scan_to_code(VK_APPS, 0x5D, true), Some("ContextMenu"));
        assert_eq!(scan_to_code(0x52, 0x13, false), Some("KeyR"));
        assert_eq!(scan_to_code(0x4C, 0x26, false), Some("KeyL"));
        assert_eq!(scan_to_code(0x09, 0x0F, false), Some("Tab"));
        assert_eq!(scan_to_code(0x73, 0x3E, false), Some("F4"));
        assert_eq!(scan_to_code(0x74, 0x3F, false), Some("F5"));
        assert_eq!(scan_to_code(0x7B, 0x58, false), Some("F12"));
        // ABNT2 PT-BR keys
        assert_eq!(scan_to_code(0xE2, 0x56, false), Some("IntlBackslash"));
        assert_eq!(scan_to_code(0xC1, 0x73, false), Some("IntlRo"));
        assert_eq!(scan_to_code(0xC2, 0x7E, false), Some("NumpadComma"));
    }

    #[test]
    fn intercepts_win_chords_and_releases_cleanly() {
        let mut st = HookState::new();
        // Win + L
        assert_eq!(
            st.process(VK_LWIN, 0x5B, true, true, true),
            Decision::Swallow(NativeKeyEvent::Key {
                code: "MetaLeft",
                down: true,
                mods: KeyMods {
                    meta: true,
                    ..Default::default()
                },
                window_label: None,
            })
        );
        assert_eq!(
            st.process(0x4C, 0x26, false, true, true),
            Decision::Swallow(NativeKeyEvent::Key {
                code: "KeyL",
                down: true,
                mods: KeyMods {
                    meta: true,
                    ..Default::default()
                },
                window_label: None,
            })
        );
        assert_eq!(
            st.process(0x4C, 0x26, false, false, true),
            Decision::Swallow(NativeKeyEvent::Key {
                code: "KeyL",
                down: false,
                mods: KeyMods {
                    meta: true,
                    ..Default::default()
                },
                window_label: None,
            })
        );
        assert_eq!(
            st.process(VK_LWIN, 0x5B, true, false, true),
            Decision::Swallow(NativeKeyEvent::Key {
                code: "MetaLeft",
                down: false,
                mods: KeyMods::default(),
                window_label: None,
            })
        );
    }

    #[test]
    fn intercepts_alt_tab_ctrl_chords_and_function_keys_only_inside_remote_area() {
        let mut st = HookState::new();
        // Fora da área remota: tudo passa diretamente para o Windows local.
        assert_eq!(st.process(VK_LMENU, 0x38, false, true, false), Decision::Pass);
        assert_eq!(st.process(0x09, 0x0F, false, true, false), Decision::Pass);
        assert_eq!(st.process(0x09, 0x0F, false, false, false), Decision::Pass);
        assert_eq!(st.process(VK_LMENU, 0x38, false, false, false), Decision::Pass);
        assert_eq!(st.process(VK_LWIN, 0x5B, true, true, false), Decision::Pass);
        assert_eq!(st.process(VK_LWIN, 0x5B, true, false, false), Decision::Pass);
        assert_eq!(st.process(VK_LCONTROL, 0x1D, false, true, false), Decision::Pass);
        assert_eq!(st.process(0x57, 0x11, false, true, false), Decision::Pass); // Ctrl+W fora
        assert_eq!(st.process(0x57, 0x11, false, false, false), Decision::Pass);
        assert_eq!(st.process(VK_LCONTROL, 0x1D, false, false, false), Decision::Pass);
        assert_eq!(st.process(0x74, 0x3F, false, true, false), Decision::Pass); // F5 fora

        // Dentro da área remota: Alt+Tab bloqueado localmente e enviado só ao remoto.
        assert!(matches!(
            st.process(VK_LMENU, 0x38, false, true, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "AltLeft", down: true, .. })
        ));
        assert!(matches!(
            st.process(0x09, 0x0F, false, true, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "Tab", down: true, .. })
        ));
        assert!(matches!(
            st.process(0x09, 0x0F, false, false, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "Tab", down: false, .. })
        ));
        assert!(matches!(
            st.process(VK_LMENU, 0x38, false, false, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "AltLeft", down: false, .. })
        ));

        // Dentro da área remota: Ctrl+W, Ctrl+Shift+Esc, F5 e F12 bloqueados localmente.
        assert!(matches!(
            st.process(VK_LCONTROL, 0x1D, false, true, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "ControlLeft", down: true, .. })
        ));
        assert_eq!(st.process(VK_LSHIFT, 0x2A, false, true, true), Decision::Swallow(NativeKeyEvent::Key {
            code: "ShiftLeft",
            down: true,
            mods: KeyMods { ctrl: true, shift: true, ..Default::default() },
            window_label: None,
        }));
        assert_eq!(
            st.process(VK_ESCAPE, 0x01, false, true, true),
            Decision::Swallow(NativeKeyEvent::Key {
                code: "Escape",
                down: true,
                mods: KeyMods {
                    ctrl: true,
                    shift: true,
                    ..Default::default()
                },
                window_label: None,
            })
        );
        assert!(matches!(
            st.process(VK_ESCAPE, 0x01, false, false, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "Escape", down: false, .. })
        ));
        assert!(matches!(
            st.process(VK_LSHIFT, 0x2A, false, false, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "ShiftLeft", down: false, .. })
        ));
        assert!(matches!(
            st.process(VK_LCONTROL, 0x1D, false, false, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "ControlLeft", down: false, .. })
        ));
        assert!(matches!(
            st.process(0x74, 0x3F, false, true, true), // F5
            Decision::Swallow(NativeKeyEvent::Key { code: "F5", down: true, .. })
        ));
        assert!(matches!(
            st.process(0x74, 0x3F, false, false, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "F5", down: false, .. })
        ));
        assert!(matches!(
            st.process(0x7B, 0x58, false, true, true), // F12
            Decision::Swallow(NativeKeyEvent::Key { code: "F12", down: true, .. })
        ));
        assert!(matches!(
            st.process(0x7B, 0x58, false, false, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "F12", down: false, .. })
        ));
    }

    #[test]
    fn preserves_abnt2_altgr_and_normal_typing() {
        let mut st = HookState::new();
        // Digitação normal e Shift puro passam normalmente para o WebView2
        assert_eq!(st.process(VK_LSHIFT, 0x2A, false, true, true), Decision::Pass);
        assert_eq!(st.process(0x41, 0x1E, false, true, true), Decision::Pass); // Shift+A
        assert_eq!(st.process(0x41, 0x1E, false, false, true), Decision::Pass);
        assert_eq!(st.process(VK_LSHIFT, 0x2A, false, false, true), Decision::Pass);

        // AltGr sintético (LControl scan 0x21D + RMenu) sempre passa intacto
        assert_eq!(st.process(VK_LCONTROL, 0x21D, false, true, true), Decision::Pass);
        assert_eq!(st.process(VK_RMENU, 0x38, true, true, true), Decision::Pass);
        assert_eq!(st.process(0x57, 0x11, false, true, true), Decision::Pass); // AltGr+W = ?
        assert_eq!(st.process(0x57, 0x11, false, false, true), Decision::Pass);
        assert_eq!(st.process(VK_RMENU, 0x38, true, false, true), Decision::Pass);
        assert_eq!(st.process(VK_LCONTROL, 0x21D, false, false, true), Decision::Pass);
    }

    #[test]
    fn leaving_remote_area_while_holding_modifier_never_leaks_orphan_keyup() {
        let mut st = HookState::new();
        // Segura AltLeft dentro da área remota
        assert!(matches!(
            st.process(VK_LMENU, 0x38, false, true, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "AltLeft", down: true, .. })
        ));
        // Move o mouse para FORA da área remota e solta AltLeft:
        // NÃO pode vazar Alt UP ao Windows local (deve silenciar e mandar ReleaseAll ao remoto).
        assert_eq!(
            st.process(VK_LMENU, 0x38, false, false, false),
            Decision::SwallowSilentAndReleaseAll
        );
        // Próximo Alt+Tab fora da área remota funciona normalmente no Windows local!
        assert_eq!(st.process(VK_LMENU, 0x38, false, true, false), Decision::Pass);
        assert_eq!(st.process(0x09, 0x0F, false, true, false), Decision::Pass);
        assert_eq!(st.process(0x09, 0x0F, false, false, false), Decision::Pass);
        assert_eq!(st.process(VK_LMENU, 0x38, false, false, false), Decision::Pass);

        // Segura Win dentro da área remota, move mouse para fora, aperta outra tecla (passa + ReleaseAll) e depois solta Win (silenciado)
        assert!(matches!(
            st.process(VK_LWIN, 0x5B, true, true, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "MetaLeft", down: true, .. })
        ));
        assert_eq!(
            st.process(0x41, 0x1E, false, true, false),
            Decision::PassAndReleaseAll
        );
        assert_eq!(
            st.process(VK_LWIN, 0x5B, true, false, false),
            Decision::SwallowSilent
        );
    }

    #[test]
    fn releasing_non_swallowed_key_outside_remote_area_still_sends_release_all() {
        let mut st = HookState::new();
        // Segura AltLeft dentro da área remota (keydown engolido → remote_needs_release = true)
        assert!(matches!(
            st.process(VK_LMENU, 0x38, false, true, true),
            Decision::Swallow(NativeKeyEvent::Key { code: "AltLeft", down: true, .. })
        ));
        // Solta uma tecla que NÃO foi engolida (Shift) já fora da área remota:
        // a flag de release não pode ser consumida à toa; o remoto ainda precisa receber ReleaseAll.
        assert_eq!(
            st.process(VK_LSHIFT, 0x2A, false, false, false),
            Decision::PassAndReleaseAll
        );
    }

    #[test]
    fn handles_rdp_sas_escape_grab_and_silences_modifiers() {
        let mut st = HookState::new();
        // Ctrl + Alt + End => SAS
        st.process(VK_LCONTROL, 0x1D, false, true, true);
        st.process(VK_LMENU, 0x38, false, true, true);
        assert_eq!(
            st.process(VK_END, 0x4F, true, true, true),
            Decision::Swallow(NativeKeyEvent::Sas { window_label: None })
        );
        assert_eq!(st.process(VK_END, 0x4F, true, false, true), Decision::SwallowSilent);

        // Ctrl + Alt + Home => EscapeGrab (e keyup de AltLeft e CtrlLeft não vazam para o Windows local)
        assert_eq!(
            st.process(VK_HOME, 0x47, true, true, true),
            Decision::Swallow(NativeKeyEvent::EscapeGrab)
        );
        assert_eq!(st.process(VK_HOME, 0x47, true, false, true), Decision::SwallowSilent);
        assert_eq!(st.process(VK_LMENU, 0x38, false, false, true), Decision::SwallowSilent);
        assert_eq!(st.process(VK_LCONTROL, 0x1D, false, false, true), Decision::SwallowSilent);
    }
}
