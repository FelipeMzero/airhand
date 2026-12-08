// 全局状态：标签（主页 / 多屏总览 / 会话）、设置页、我的设备、本机（被控端）、服务器状态等。
// "我的设备"保存在 config.toml 里（见 actions.ts 的 saveDevices）；画面增强、本地光标、滚屏方式是这台电脑自己显示的偏好，
// 和对方无关，存在 WebView / 浏览器的 localStorage 里；其余只在控制台打开期间有效。
import { useCallback, useSyncExternalStore } from "react";
import type {
  AppInfo,
  Codec,
  ExternalEngineState,
  HostDirectoryEntry,
  HostState,
  Problem,
  QualitySettings,
  SavedDevice,
  ServerState,
  UpdateStatus,
} from "./api";
import { fmtCode } from "./devices";
import { ENHANCE_LEVELS, type EnhanceLevel } from "./enhance";
import { SCROLL_STYLES, type ScrollStyle } from "./scroll-style";
import { DEFAULT_PRESET, type PresetId } from "./presets";
import type { RemoteSession } from "./session";
import type { TerminalSession } from "./terminal";

/** 一个标签里的连接：桌面（画面）或者终端（见 terminal.ts） */
export type Session = RemoteSession | TerminalSession;

/** 桌面会话（多屏总览、弹出窗口、画面的设置只管它们） */
export const isDesktop = (s: Session): s is RemoteSession => s.kind === "desktop";

/** "home" = 主页（本机 + 连接 + 我的设备），"grid" = 多屏总览，"settings" = 设置，其余为会话 id */
export type View = "home" | "grid" | "settings" | string;

/** 设置页的各部分 */
export type SettingsSection = "general" | "host" | "server" | "updates" | "about";

/** 主页上"连接"里正在输入的内容（切到别的标签再回来时还在） */
export interface Draft {
  digits: string[];
  preset: PresetId;
  /** 配对码（对方要求配对时才显示这一栏，见 ConnectView） */
  pairing: string;
  /** 最近一次连的是终端（要配对码时按回车接着开终端） */
  terminal: boolean;
  busy: boolean;
  /** 保存类型而不是文字：切换语言后错误提示也跟着变 */
  error: Problem | null;
}

/** 本次关闭的会话（Ctrl+Shift+T 重新打开最近关闭的一个）。终端没有画质（settings 为 null） */
export interface Recent {
  code: string;
  name: string;
  settings: QualitySettings | null;
}

/**
 * 等用户确认的操作：关闭窗口会断开所有会话；更换控制码、忘掉配对过的设备、退出 Airhand 都收不回来
 */
export type Confirm =
  | null
  | { kind: "close"; sessions: number }
  | { kind: "newCode" }
  | { kind: "forgetPaired"; n: number }
  | { kind: "clearHistory" }
  | { kind: "quit" };

interface State {
  /** 顺序就是标签的顺序（桌面和终端都在里面） */
  sessions: Session[];
  view: View;
  /** 从哪里打开的设置（关掉设置时回去） */
  settingsFrom: View;
  settingsSection: SettingsSection;
  /** 主页上的连接 */
  draft: Draft;
  /** 每次要求把键盘放到主页的控制码输入框时加一（Ctrl+T、点 +） */
  homeFocus: number;
  recent: Recent[];
  /** 我的设备：连接过的电脑，最近连过的在前面 */
  devices: SavedDevice[];
  /** 我的设备能不能保存（桌面版：config.toml）；网页版只在本页面的内存里 */
  devicesSaved: boolean;
  confirm: Confirm;
  server: ServerState;
  /**
   * 最近一次连不上服务器的原因。断开后会自动重试（状态在 disconnected 和 connecting 之间来回），
   * 重试期间也保留它，界面就不会一会儿显示错误、一会儿又消失；连上后清除
   */
  serverProblem: Problem | null;
  /**
   * 刚在控制台里换了服务器设置：和控制端服务的连接会断开一下、马上重连（见 src-tauri/src/console.rs），
   * 这期间不算离线。连上服务器、出了别的问题（新服务器连不上等）、或者过了一会儿就不再是
   */
  switchingServer: boolean;
  app: AppInfo | null;
  /** 本机的被控端（桌面版）；网页版、还没读到时为 null */
  host: HostState | null;
  /** 自动更新（桌面版）；网页版、还没读到时为 null */
  update: UpdateStatus | null;
  /** Modo ativo na tela inicial híbrida: interno (AD / LAN) ou externo (P2P sem servidor) */
  homeMode: "local" | "external";
  /** Estado do motor externo RustDesk embarcado (usado no modo Híbrido e no iRemote Externo) */
  externalEngine: ExternalEngineState | null;
  decoders: Codec[];
  immersive: boolean;
  /** 画面增强（所有会话通用，见 enhance.ts） */
  enhance: EnhanceLevel;
  /**
   * 对方把光标画进了画面里时（拖动、缩放窗口等）也显示本机的光标：跟手，只是和画面里的那个一起有两个。
   * 关掉时只看画面里的。所有会话通用，默认打开（见 session.ts 的 applyCursor）
   */
  localCursor: boolean;
  /** 原始大小显示、画面比窗口大时画面怎么跟着指针移动（所有会话通用，见 scroll-style.ts） */
  scrollStyle: ScrollStyle;
  /** Captura nativa de atalhos de sistema do Windows (Win, Alt+Tab, Alt+F4, Ctrl+Shift+Esc, PrintScreen...) */
  captureSystemKeys: boolean;
  /** Pausa temporária da captura nativa acionada por Ctrl+Alt+Home (retoma ao clicar na tela remota) */
  grabPaused: boolean;
  /** Senha de acesso não supervisionado mantida na sessão ou salva de forma criptografada (DPAPI no desktop) */
  unattendedPassword: string;
  /** Lembrar senha de acesso não supervisionado neste computador para sempre acessar */
  rememberUnattended: boolean;
  /** Verdadeiro somente quando a senha foi pré-carregada do armazenamento salvo na inicialização */
  unattendedPreloaded: boolean;
  /** Códigos de dispositivos fixados/favoritos (exibidos primeiro em Meus dispositivos) */
  favorites: string[];
  /** Histórico recente de IPs / hostnames pesquisados ou conectados */
  searchHistory: string[];
  /** Cache local do último diretório AD consultado (para resiliência em oscilações de rede) */
  cachedDirectory: { entries: HostDirectoryEntry[]; savedAt: number } | null;
}

const MAX_RECENT = 8;
const MAX_SEARCH_HISTORY = 15;
const ENHANCE_KEY = "airhand.enhance";
const LOCAL_CURSOR_KEY = "airhand.localCursor";
const SCROLL_STYLE_KEY = "airhand.scrollStyle";
const LEGACY_UNATTENDED_PW_KEY = "airhand.unattendedPassword";
const UNATTENDED_REM_KEY = "iremote.rememberUnattended";
const LEGACY_UNATTENDED_REM_KEY = "airhand.rememberUnattended";
const FAVORITES_KEY = "iremote.favorites";
const SEARCH_HISTORY_KEY = "iremote.searchHistory";
const DIR_CACHE_KEY = "iremote.directoryCache";
const HOME_MODE_KEY = "iremote.homeMode";
const CAPTURE_KEYS_KEY = "iremote.captureSystemKeys";

function loadCaptureSystemKeys(): boolean {
  try {
    return globalThis.localStorage?.getItem(CAPTURE_KEYS_KEY) !== "0";
  } catch {
    return true;
  }
}

function loadHomeMode(): "local" | "external" {
  try {
    return globalThis.localStorage?.getItem(HOME_MODE_KEY) === "external" ? "external" : "local";
  } catch {
    return "local";
  }
}

/** Hook opcional (desktop DPAPI) para salvar/apagar senha criptografada sem escrever em localStorage */
let securePasswordSaver: ((password: string | null) => void) | null = null;

function loadFavorites(): string[] {
  try {
    const raw = globalThis.localStorage?.getItem(FAVORITES_KEY);
    if (!raw) return [];
    const arr = JSON.parse(raw);
    return Array.isArray(arr) ? arr.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

function loadSearchHistory(): string[] {
  try {
    const raw = globalThis.localStorage?.getItem(SEARCH_HISTORY_KEY);
    if (!raw) return [];
    const arr = JSON.parse(raw);
    return Array.isArray(arr)
      ? arr.filter((x): x is string => typeof x === "string" && x.trim().length > 0).slice(0, MAX_SEARCH_HISTORY)
      : [];
  } catch {
    return [];
  }
}

function loadCachedDirectory(): { entries: HostDirectoryEntry[]; savedAt: number } | null {
  try {
    const raw = globalThis.sessionStorage?.getItem(DIR_CACHE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as { entries?: unknown; savedAt?: unknown };
    if (Array.isArray(parsed.entries) && typeof parsed.savedAt === "number") {
      return { entries: parsed.entries as HostDirectoryEntry[], savedAt: parsed.savedAt };
    }
    return null;
  } catch {
    return null;
  }
}

function loadRememberUnattended(): boolean {
  try {
    return (
      globalThis.localStorage?.getItem(UNATTENDED_REM_KEY) === "1" ||
      globalThis.localStorage?.getItem(LEGACY_UNATTENDED_REM_KEY) === "1"
    );
  } catch {
    return false;
  }
}

function loadWebSessionPassword(): string {
  // Nunca manter senha em texto puro no localStorage; no navegador só ler sessionStorage se o usuário pediu.
  try {
    const legacy = globalThis.localStorage?.getItem(LEGACY_UNATTENDED_PW_KEY);
    if (legacy) {
      globalThis.localStorage?.removeItem(LEGACY_UNATTENDED_PW_KEY);
      if (loadRememberUnattended()) {
        globalThis.sessionStorage?.setItem(LEGACY_UNATTENDED_PW_KEY, legacy);
        return legacy;
      }
    }
    if (loadRememberUnattended()) {
      return globalThis.sessionStorage?.getItem(LEGACY_UNATTENDED_PW_KEY) ?? "";
    }
    return "";
  } catch {
    return "";
  }
}

function persistUnattended(password: string, remember: boolean) {
  try {
    // Sempre limpar qualquer senha antiga em texto puro no localStorage
    globalThis.localStorage?.removeItem(LEGACY_UNATTENDED_PW_KEY);
    globalThis.localStorage?.removeItem(LEGACY_UNATTENDED_REM_KEY);
    if (remember) {
      globalThis.localStorage?.setItem(UNATTENDED_REM_KEY, "1");
    } else {
      globalThis.localStorage?.removeItem(UNATTENDED_REM_KEY);
    }
    if (securePasswordSaver) {
      globalThis.sessionStorage?.removeItem(LEGACY_UNATTENDED_PW_KEY);
      securePasswordSaver(remember && password.trim() ? password : null);
    } else if (remember && password.trim()) {
      globalThis.sessionStorage?.setItem(LEGACY_UNATTENDED_PW_KEY, password);
    } else {
      globalThis.sessionStorage?.removeItem(LEGACY_UNATTENDED_PW_KEY);
    }
  } catch {
    // storage pode não estar disponível
  }
}

/** 上次选的画面增强（读不到就是关） */
export function loadEnhance(): EnhanceLevel {
  try {
    const v = globalThis.localStorage?.getItem(ENHANCE_KEY);
    return ENHANCE_LEVELS.find((l) => l === v) ?? "off";
  } catch {
    return "off";
  }
}

/** 本地光标的设置（读不到就是打开） */
export function loadLocalCursor(): boolean {
  try {
    return globalThis.localStorage?.getItem(LOCAL_CURSOR_KEY) !== "0";
  } catch {
    return true;
  }
}

/** 滚屏方式的设置（读不到就是自动滚动） */
export function loadScrollStyle(): ScrollStyle {
  try {
    const v = globalThis.localStorage?.getItem(SCROLL_STYLE_KEY);
    return SCROLL_STYLES.find((m) => m === v) ?? "auto";
  } catch {
    return "auto";
  }
}

/** 记下这台电脑的显示偏好 */
function saveLocal(key: string, value: string) {
  try {
    globalThis.localStorage?.setItem(key, value);
  } catch {
    // 存不了（例如浏览器禁用了存储）：只在这次有效
  }
}

export const emptyDraft = (): Draft => ({
  digits: Array(6).fill(""),
  preset: DEFAULT_PRESET,
  pairing: "",
  terminal: false,
  busy: false,
  error: null,
});

const initialWebPw = loadWebSessionPassword();
let state: State = {
  sessions: [],
  view: "home",
  settingsFrom: "home",
  settingsSection: "general",
  draft: emptyDraft(),
  homeFocus: 0,
  recent: [],
  devices: [],
  devicesSaved: false,
  confirm: null,
  server: { state: "connecting" },
  serverProblem: null,
  switchingServer: false,
  app: null,
  host: null,
  update: null,
  homeMode: loadHomeMode(),
  externalEngine: null,
  decoders: ["h264"],
  immersive: false,
  enhance: loadEnhance(),
  localCursor: loadLocalCursor(),
  scrollStyle: loadScrollStyle(),
  captureSystemKeys: loadCaptureSystemKeys(),
  grabPaused: false,
  unattendedPassword: initialWebPw,
  rememberUnattended: loadRememberUnattended(),
  unattendedPreloaded: initialWebPw.trim().length > 0,
  favorites: loadFavorites(),
  searchHistory: loadSearchHistory(),
  cachedDirectory: loadCachedDirectory(),
};

const listeners = new Set<() => void>();

/** 换了服务器设置之后最多这么久不算离线（见 switchingServer） */
const SWITCHING_MS = 15_000;
let switchingTimer: ReturnType<typeof setTimeout> | undefined;

function set(patch: Partial<State>) {
  state = { ...state, ...patch };
  syncVisibility();
  for (const l of listeners) l();
}

/** 只有正在显示的会话保持全帧率；只有当前查看的会话（不含多屏总览）播放声音 */
function syncVisibility() {
  for (const s of state.sessions) {
    s.setVisible(state.view === "grid" || state.view === s.id);
    s.setForeground(state.view === s.id);
  }
}

/** 多屏总览标签：两台以上（桌面会话，终端不在总览里）才有意义；正在看的时候不消失 */
export const showGrid = (st: State) => {
  const n = st.sessions.filter(isDesktop).length;
  return n >= 2 || (st.view === "grid" && n > 0);
};

/**
 * 给用户看的服务器状态：连不上之后在重试的，连上之前都算离线（不在「离线」和「连接中」之间来回跳）；
 * 只有第一次连接（还没出过问题）时是连接中
 */
export type ServerStatus = "connected" | "connecting" | "offline";
export const serverStatus = (st: State): ServerStatus =>
  st.server.state === "connected" ? "connected" : st.serverProblem ? "offline" : "connecting";

/** 标签栏从左到右的顺序（设置不是标签） */
export function tabOrder(st: State = state): View[] {
  return ["home", ...(showGrid(st) ? ["grid"] : []), ...st.sessions.map((s) => s.id)];
}

/** 有几个控制端正在控制本机（标题栏、主页上提示） */
export const controlledBy = (st: State) =>
  st.host?.available && st.host.runtime === "running" ? st.host.controllers.length : 0;

export const store = {
  get: () => state,
  subscribe: (fn: () => void) => {
    listeners.add(fn);
    return () => listeners.delete(fn);
  },
  setServer: (server: ServerState) => {
    const was = state.server.state;
    // 换服务器时和控制端服务断开的那一下不算问题；连上了、或者新服务器有问题，就照常显示
    const lost = server.state === "disconnected" && server.reason.kind === "consoleLost";
    const switchingServer = state.switchingServer && (server.state === "connecting" || lost);
    const serverProblem =
      server.state === "disconnected"
        ? switchingServer
          ? null
          : server.reason
        : server.state === "connected"
          ? null
          : state.serverProblem;
    set({ server, serverProblem, switchingServer });
    if (server.state === "connected" && was !== "connected") for (const s of state.sessions) s.serverConnected();
  },
  /** 刚在控制台里换了服务器设置：之前的问题是旧服务器的，不算了；重连期间不算离线（见 switchingServer） */
  serverSwitched: () => {
    clearTimeout(switchingTimer);
    switchingTimer = setTimeout(() => {
      if (state.switchingServer) set({ switchingServer: false });
    }, SWITCHING_MS);
    set({ switchingServer: true, serverProblem: null });
  },
  /** 在等的被控端重新上线了（见 RemoteSession.hostOnline） */
  hostOnline: (code: number) => {
    for (const s of state.sessions) s.hostOnline(code);
  },
  setApp: (app: AppInfo) =>
    set({
      app,
      homeMode: app.edition === "external" ? "external" : state.homeMode,
    }),
  setHomeMode: (homeMode: "local" | "external") => {
    saveLocal(HOME_MODE_KEY, homeMode);
    set({ homeMode, view: state.view === "settings" ? "home" : state.view });
  },
  setSecurePasswordSaver: (saver: ((password: string | null) => void) | null) => {
    securePasswordSaver = saver;
  },
  hydrateUnattendedPassword: (password: string) => {
    if (!password.trim() || state.unattendedPassword.trim().length > 0) return;
    set({
      unattendedPassword: password,
      rememberUnattended: true,
      unattendedPreloaded: true,
    });
  },
  setUnattendedPassword: (unattendedPassword: string, remember?: boolean) => {
    const rem = remember ?? state.rememberUnattended;
    persistUnattended(unattendedPassword, rem);
    set({ unattendedPassword, rememberUnattended: rem });
  },
  setRememberUnattended: (rememberUnattended: boolean) => {
    persistUnattended(state.unattendedPassword, rememberUnattended);
    set({ rememberUnattended });
  },
  clearUnattendedPassword: () => {
    persistUnattended("", false);
    set({ unattendedPassword: "", rememberUnattended: false, unattendedPreloaded: false });
  },
  toggleFavorite: (code: string) => {
    const has = state.favorites.includes(code);
    const favorites = has ? state.favorites.filter((c) => c !== code) : [code, ...state.favorites];
    try {
      globalThis.localStorage?.setItem(FAVORITES_KEY, JSON.stringify(favorites));
    } catch {
      // storage indisponível
    }
    set({ favorites });
  },
  removeFavorite: (code: string) => {
    if (!state.favorites.includes(code)) return;
    const favorites = state.favorites.filter((c) => c !== code);
    try {
      globalThis.localStorage?.setItem(FAVORITES_KEY, JSON.stringify(favorites));
    } catch {
      // storage indisponível
    }
    set({ favorites });
  },
  setHost: (host: HostState) => set({ host }),
  setUpdate: (update: UpdateStatus) => set({ update }),
  setExternalEngine: (externalEngine: ExternalEngineState | null) => set({ externalEngine }),
  setDecoders: (decoders: Codec[]) => set({ decoders }),
  setView: (view: View) => {
    if (view === "settings") return store.openSettings();
    const isSession = state.sessions.some((s) => s.id === view);
    set({ view: isSession || view === "grid" ? view : "home", immersive: isSession ? state.immersive : false });
  },
  setImmersive: (immersive: boolean) => set({ immersive }),
  /** 画面增强：记下来，所有会话马上按它重画 */
  setEnhance: (enhance: EnhanceLevel) => {
    if (enhance === state.enhance) return;
    saveLocal(ENHANCE_KEY, enhance);
    set({ enhance });
    for (const s of state.sessions.filter(isDesktop)) s.refreshLayout();
  },
  /** 画面里有光标时显不显示本机的光标：记下来，所有会话马上换指针 */
  setLocalCursor: (localCursor: boolean) => {
    if (localCursor === state.localCursor) return;
    saveLocal(LOCAL_CURSOR_KEY, localCursor ? "1" : "0");
    set({ localCursor });
    for (const s of state.sessions.filter(isDesktop)) s.refreshCursor();
  },
  /** 滚屏方式：记下来，下一次移动指针时生效 */
  setScrollStyle: (scrollStyle: ScrollStyle) => {
    if (scrollStyle === state.scrollStyle) return;
    saveLocal(SCROLL_STYLE_KEY, scrollStyle);
    set({ scrollStyle });
  },
  setCaptureSystemKeys: (captureSystemKeys: boolean) => {
    saveLocal(CAPTURE_KEYS_KEY, captureSystemKeys ? "1" : "0");
    set({ captureSystemKeys, grabPaused: false });
  },
  setGrabPaused: (grabPaused: boolean) => {
    if (grabPaused === state.grabPaused) return;
    set({ grabPaused });
  },

  // ── 标签 ──

  /** 回到主页，键盘放到控制码的输入框里（Ctrl+T、标签栏的 +） */
  goHome: () => set({ view: "home", immersive: false, homeFocus: state.homeFocus + 1 }),
  patchDraft: (patch: Partial<Draft>) => set({ draft: { ...state.draft, ...patch } }),
  /** 打开设置（`section`：直接到那一部分）。再打开一次是关掉 */
  openSettings: (section?: SettingsSection) => {
    if (state.view === "settings" && !section) return store.closeSettings();
    set({
      view: "settings",
      settingsFrom: state.view === "settings" ? state.settingsFrom : state.view,
      settingsSection: section ?? state.settingsSection,
      immersive: false,
    });
  },
  setSettingsSection: (settingsSection: SettingsSection) => set({ settingsSection }),
  /** 关掉设置：回到打开它之前的地方（那个会话已经关了的话回主页） */
  closeSettings: () => {
    if (state.view !== "settings") return;
    const back = state.settingsFrom;
    const ok = back === "grid" ? showGrid(state) : state.sessions.some((s) => s.id === back);
    set({ view: ok ? back : "home" });
  },
  /** 连上了：切到这个会话的标签，主页上的连接清空（画质的选择留着） */
  add: (s: Session) =>
    set({
      sessions: [...state.sessions, s],
      view: s.id,
      draft: { ...emptyDraft(), preset: state.draft.preset },
      recent: state.recent.filter((r) => r.code !== s.code || (r.settings === null) !== (s.kind === "terminal")),
    }),
  /** 关闭会话标签（断开连接）。和浏览器一样，关掉当前标签后显示右边的，没有就显示左边的 */
  remove: (id: string) => {
    const idx = state.sessions.findIndex((s) => s.id === id);
    if (idx < 0) return;
    const s = state.sessions[idx];
    s.dispose();
    const sessions = state.sessions.filter((x) => x.id !== id);
    const settings = isDesktop(s) ? s.settings : null;
    const recent = [
      { code: s.code, name: s.hostName, settings },
      ...state.recent.filter((r) => r.code !== s.code || (r.settings === null) !== (settings === null)),
    ].slice(0, MAX_RECENT);
    let { view } = state;
    if (view === id || (view === "grid" && !sessions.some(isDesktop))) {
      view = sessions[idx]?.id ?? sessions[idx - 1]?.id ?? "home";
    }
    set({ sessions, view, recent, immersive: view === state.view ? state.immersive : false });
  },
  /** 拖动标签：把会话移到第 `to` 个（只在会话之间排序） */
  move: (id: string, to: number) => {
    const from = state.sessions.findIndex((s) => s.id === id);
    if (from < 0 || from === to || to < 0 || to >= state.sessions.length) return;
    const sessions = [...state.sessions];
    const [s] = sessions.splice(from, 1);
    sessions.splice(to, 0, s);
    set({ sessions });
  },
  /** 切到相邻的标签（循环） */
  cycle: (delta: number) => {
    const tabs = tabOrder();
    const i = tabs.indexOf(state.view);
    store.setView(tabs[(i + delta + tabs.length) % tabs.length]);
  },
  /** Ctrl+1…8 切到第 n 个标签，Ctrl+9 切到最后一个（和浏览器一样） */
  selectTab: (n: number) => {
    const tabs = tabOrder();
    const v = n >= 9 ? tabs[tabs.length - 1] : tabs[n - 1];
    if (v) store.setView(v);
  },
  setDevices: (devices: SavedDevice[], saved = state.devicesSaved) => set({ devices, devicesSaved: saved }),

  addSearchHistory: (query: string) => {
    const q = query.trim();
    if (!q) return;
    const next = [q, ...state.searchHistory.filter((x) => x.toLowerCase() !== q.toLowerCase())].slice(
      0,
      MAX_SEARCH_HISTORY,
    );
    saveLocal(SEARCH_HISTORY_KEY, JSON.stringify(next));
    set({ searchHistory: next });
  },

  setCachedDirectory: (entries: HostDirectoryEntry[]) => {
    const payload = { entries, savedAt: Date.now() };
    try {
      globalThis.sessionStorage?.setItem(DIR_CACHE_KEY, JSON.stringify(payload));
    } catch {
      // sessionStorage indisponível
    }
    set({ cachedDirectory: payload });
  },

  clearHistoryState: () => {
    try {
      globalThis.localStorage?.removeItem(FAVORITES_KEY);
      globalThis.localStorage?.removeItem(SEARCH_HISTORY_KEY);
      globalThis.sessionStorage?.removeItem(DIR_CACHE_KEY);
    } catch {
      // storage indisponível
    }
    set({
      devices: [],
      recent: [],
      favorites: [],
      searchHistory: [],
      cachedDirectory: null,
    });
  },

  setConfirm: (confirm: Confirm) => set({ confirm }),
};

export function useStore<T>(select: (s: State) => T): T {
  return useSyncExternalStore(store.subscribe, () => select(state));
}

/** 会话显示的名字：在我的设备里起过名字就用它，否则用对方的设备名，都没有就是控制码 */
export function useSessionTitle(s: Session): string {
  const alias = useStore((st) => st.devices.find((d) => d.code === s.code)?.alias ?? null);
  return alias || s.hostName || fmtCode(s.code);
}

/** 订阅单个会话的变化 */
export function useSession(s: Session | undefined): number {
  const sub = useCallback(
    (fn: () => void) => {
      if (!s) return () => {};
      const off = s.subscribe(fn);
      return () => void off();
    },
    [s],
  );
  const get = useCallback(() => (s ? s.getVersion() : 0), [s]);
  return useSyncExternalStore(sub, get);
}
