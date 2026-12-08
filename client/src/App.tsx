import { lazy, Suspense, useEffect, useRef } from "react";
import { ConfirmDialog } from "./components/ConfirmDialog";
import { ConsentDialog } from "./components/ConsentDialog";
import { GridView } from "./components/GridView";
import { HomeView } from "./components/HomeView";
import { Popouts } from "./components/PopoutView";
import { SessionView } from "./components/SessionView";
import { SettingsView } from "./components/SettingsView";
import { TitleBar } from "./components/TitleBar";
import { WebUnsupported, webUnsupported } from "./components/WebUnsupported";
import { allowClose, applyFullscreen, closeTab, loadDevices, reopenLast } from "./lib/actions";
import { api } from "./lib/api";
import { supportedDecoders } from "./lib/codec";
import { setLang, useLang } from "./lib/i18n";
import { markPlatform } from "./lib/platform";
import { isDesktop, store, useStore } from "./lib/store";

markPlatform();

/** 远程终端的标签页（和 xterm.js 一起用到时才加载，见 lib/actions.ts 的 openTerminal） */
const TerminalView = lazy(() => import("./components/TerminalView").then((m) => ({ default: m.TerminalView })));

export function App() {
  // 语言切换时整个界面重新渲染
  useLang();
  // 网页版：不是安全页面（HTTPS / localhost）或浏览器太旧，没有视频解码可用
  const unsupported = webUnsupported();
  return unsupported ? <WebUnsupported reason={unsupported} /> : <Main />;
}

function isEditableTarget(el: EventTarget | null): boolean {
  if (!(el instanceof Element)) return false;
  const tag = el.tagName?.toUpperCase();
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  return (el as HTMLElement).isContentEditable === true;
}

/** Verifica se a tela de projeção remota está ativa e pronta para receber atalhos nativos (estilo AnyDesk). */
function activeProjectionSession() {
  const st = store.get();
  if (st.confirm || st.view === "home" || st.view === "settings" || st.view === "grid") return null;
  if (document.querySelector("dialog[open], .popover")) return null;
  const active = st.sessions.find((s) => s.id === st.view);
  if (!active || !isDesktop(active) || active.state !== "live") return null;
  return active;
}

/** Sessão alvo para eventos do gancho nativo WH_KEYBOARD_LL (janela principal ou monitor popout aberto). */
function nativeHookTargetSession() {
  const direct = activeProjectionSession();
  if (direct) return direct;
  const st = store.get();
  if (st.confirm) return null;
  return st.sessions.filter(isDesktop).find((s) => s.state === "live" && s.hasOpenPopouts) ?? null;
}

/**
 * 标签页的快捷键（桌面版；网页版里浏览器自己要用这些键）。
 * 正在看一台连着的电脑时一律不处理：所有快捷键（Ctrl+C/V/X/A/Z/F/R/W/T/P、F5、Alt+Tab 等）直接归远端（类似 AnyDesk）。
 */
function shortcut(e: KeyboardEvent): boolean {
  if (api.kind !== "desktop" || !e.ctrlKey || e.altKey || e.metaKey) return false;
  const st = store.get();
  const active = st.sessions.find((s) => s.id === st.view);
  const remoteActive =
    active?.state === "live" &&
    (isDesktop(active)
      ? !document.querySelector("dialog[open], .popover") && !isEditableTarget(document.activeElement)
      : active.element.contains(document.activeElement));
  if (st.confirm || remoteActive) return false;
  const key = e.key.toLowerCase();
  if (e.key === "Tab" || e.key === "PageDown" || e.key === "PageUp") {
    store.cycle(e.shiftKey || e.key === "PageUp" ? -1 : 1);
  } else if (key === "t") {
    if (e.shiftKey) reopenLast();
    else store.goHome();
  } else if (key === "w" && !e.shiftKey) {
    closeTab(st.view);
  } else if (e.key === "," && !e.shiftKey) {
    store.openSettings();
  } else if (/^Digit[1-9]$/.test(e.code) && !e.shiftKey) {
    store.selectTab(Number(e.code.slice(5)));
  } else {
    return false;
  }
  return true;
}

function Main() {
  const view = useStore((s) => s.view);
  const sessions = useStore((s) => s.sessions);
  const immersive = useStore((s) => s.immersive);

  useEffect(() => {
    const unLang = api.onLangChanged(setLang);
    const refreshAppInfo = () =>
      void api.appInfo().then((info) => {
        store.setApp(info);
        setLang(info.lang);
      }).catch(() => {});
    void api.appInfo().then((info) => {
      store.setApp(info);
      setLang(info.lang);
      if (api.externalEngineStatus) {
        void api.externalEngineStatus().then(store.setExternalEngine).catch(() => {});
      }
    });
    const applyServerStatus = (next: Parameters<typeof store.setServer>[0]) => {
      const prevState = store.get().server.state;
      store.setServer(next);
      // Ao conectar no servidor (LAN ou fallback playit.gg), atualiza appInfo para refletir
      // unattendedEnabled e ldapEnabled reais anunciados no ServerHello.
      if (next.state === "connected" && (prevState !== "connected" || store.get().app?.unattendedEnabled === false)) {
        refreshAppInfo();
      }
    };
    void api.serverStatus().then(applyServerStatus);
    // 本机的被控端（桌面版）：主页上的控制码、谁在控制本机，设置里本机的选项
    const unHost = api.host?.onChanged(store.setHost);
    void api.host?.state().then(store.setHost);
    // 自动更新（桌面版）：设置里显示，找到新版本时齿轮上有个小点
    const unUpdate = api.updates?.onChanged(store.setUpdate);
    void api.updates?.status().then(store.setUpdate);
    void loadDevices();
    if (api.saveSavedUnattendedPassword) {
      const savePw = api.saveSavedUnattendedPassword.bind(api);
      store.setSecurePasswordSaver((pw) => void savePw(pw).catch(() => {}));
      // Migra eventual senha antiga do sessionStorage para o armazenamento DPAPI criptografado
      const migrated = store.get().unattendedPassword;
      if (migrated && store.get().rememberUnattended) {
        void savePw(migrated).catch(() => {});
      }
    }
    void api.loadSavedUnattendedPassword?.().then((pw) => {
      if (pw) store.hydrateUnattendedPassword(pw);
    }).catch(() => {});
    void supportedDecoders().then(store.setDecoders);
    const unStatus = api.onServerStatus(applyServerStatus);
    const unOnline = api.onHostOnline(store.hostOnline);
    // 关闭窗口（标题栏的关闭按钮、任务栏、Alt+F4、macOS 的红灯）：有会话时先确认
    const unClose = api.frame?.onCloseRequested(allowClose);
    const onKeyDown = (e: KeyboardEvent) => {
      // Na tela de projeção ativa (sem modal/popover/input), encaminha TODOS os atalhos nativamente ao remoto (Ctrl+C/V/X/A/Z/R/F/P/W/T, F5, Alt+Tab, Win...)
      const proj = activeProjectionSession();
      if (proj && !isEditableTarget(e.target) && !isEditableTarget(document.activeElement)) {
        if (e.target !== proj.screen && !proj.screen.contains(e.target as Node | null)) {
          if (proj.handleWindowKey(e, true)) return;
        }
        return;
      }
      // Fora da projeção: bloqueia atalhos do WebView (F5, Ctrl+R/P/F/G/J/U) e processa atalhos de abas
      if (e.key === "F5" || ((e.ctrlKey || e.metaKey) && ["r", "p", "f", "g", "j", "u"].includes(e.key.toLowerCase()))) {
        e.preventDefault();
      } else if (shortcut(e)) {
        e.preventDefault();
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      const proj = activeProjectionSession();
      if (proj && !isEditableTarget(e.target) && !isEditableTarget(document.activeElement)) {
        if (e.target !== proj.screen && !proj.screen.contains(e.target as Node | null)) {
          proj.handleWindowKey(e, false);
        }
      }
    };
    const onWindowFocus = () => {
      const proj = activeProjectionSession();
      if (proj && !isEditableTarget(document.activeElement)) {
        proj.focus();
      }
      syncGrab();
    };
    const onWindowBlur = () => {
      const target = nativeHookTargetSession();
      if (target && !target.hasOpenPopouts) {
        target.releaseAllKeys();
      }
      syncGrab();
    };
    // Sincroniza o gancho nativo de atalhos do Windows (WH_KEYBOARD_LL) com o estado real da projeção:
    // ativo sempre que uma sessão remota estiver em foco (mesmo se o mouse sair momentaneamente do canvas),
    // garantindo que Alt+Tab, Win+*, Alt+F4 e Ctrl+Shift+Esc vão sempre para o PC remoto.
    // Ao clicar em outra janela local, barra de tarefas ou pressionar Ctrl+Alt+Home, volta ao Windows local.
    let lastGrab = false;
    const syncGrab = () => {
      if (!api.setKeyboardGrab) return;
      const st = store.get();
      const target = nativeHookTargetSession();
      const editable = isEditableTarget(document.activeElement);
      const want = Boolean(
        st.captureSystemKeys &&
          !st.grabPaused &&
          target &&
          !editable &&
          (document.hasFocus() || target.hasOpenPopouts),
      );
      if (want === lastGrab) return;
      lastGrab = want;
      void api.setKeyboardGrab(want).catch(() => {});
    };
    const sessionUnsubs = new Map<string, () => void>();
    const trackSessions = () => {
      const activeIds = new Set<string>();
      for (const s of store.get().sessions) {
        if (!isDesktop(s)) continue;
        activeIds.add(s.id);
        if (!sessionUnsubs.has(s.id)) {
          sessionUnsubs.set(s.id, s.subscribe(syncGrab));
        }
      }
      for (const [id, unsub] of sessionUnsubs) {
        if (!activeIds.has(id)) {
          unsub();
          sessionUnsubs.delete(id);
        }
      }
    };
    const unStoreGrab = store.subscribe(() => {
      trackSessions();
      syncGrab();
    });
    trackSessions();
    const mutObs = new MutationObserver(syncGrab);
    mutObs.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ["open", "class"] });
    const unNativeKey = api.onNativeKey?.((ev) => {
      const target = nativeHookTargetSession();
      switch (ev.kind) {
        case "key":
          target?.handleNativeKey(ev.code, ev.down, ev.mods);
          break;
        case "sas":
          target?.sendCtrlAltDel();
          break;
        case "escapeGrab":
          store.setGrabPaused(true);
          for (const s of store.get().sessions) {
            if (isDesktop(s) && s.state === "live") s.releaseAllKeys();
          }
          syncGrab();
          break;
        case "toggleGame":
          target?.toggleGameMode();
          break;
        case "releaseAll":
          for (const s of store.get().sessions) {
            if (isDesktop(s) && s.state === "live") s.releaseAllKeys();
          }
          break;
      }
    });
    syncGrab();
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("keyup", onKeyUp, true);
    window.addEventListener("focus", onWindowFocus);
    window.addEventListener("blur", onWindowBlur);
    document.addEventListener("focusin", syncGrab);
    document.addEventListener("focusout", syncGrab);
    const noMenu = (e: MouseEvent) => {
      if (!(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)) e.preventDefault();
    };
    window.addEventListener("contextmenu", noMenu);
    // 网页版：关闭或刷新标签页会断开所有会话，先让浏览器确认一下
    const confirmLeave = (e: BeforeUnloadEvent) => {
      if (api.kind === "web" && store.get().sessions.length > 0) e.preventDefault();
    };
    window.addEventListener("beforeunload", confirmLeave);
    // 全屏被系统退出（长按 Esc、系统快捷键……）时同步状态
    const exitImmersive = () => {
      if (store.get().immersive) store.setImmersive(false);
    };
    const onFullscreenChange = () => {
      if (!document.fullscreenElement) exitImmersive();
    };
    document.addEventListener("fullscreenchange", onFullscreenChange);
    const unWinFs = api.onWindowFullscreenExit(exitImmersive);
    return () => {
      unStatus();
      unOnline();
      unLang();
      unHost?.();
      unUpdate?.();
      unClose?.();
      unWinFs();
      unStoreGrab();
      for (const unsub of sessionUnsubs.values()) unsub();
      sessionUnsubs.clear();
      unNativeKey?.();
      mutObs.disconnect();
      if (lastGrab) void api.setKeyboardGrab?.(false).catch(() => {});
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("keyup", onKeyUp, true);
      window.removeEventListener("focus", onWindowFocus);
      window.removeEventListener("blur", onWindowBlur);
      document.removeEventListener("focusin", syncGrab);
      document.removeEventListener("focusout", syncGrab);
      window.removeEventListener("contextmenu", noMenu);
      window.removeEventListener("beforeunload", confirmLeave);
      document.removeEventListener("fullscreenchange", onFullscreenChange);
    };
  }, []);

  // 退出沉浸模式（包括关掉了全屏中的会话、切到了别的页面）时，窗口也退出全屏
  const wasImmersive = useRef(immersive);
  useEffect(() => {
    if (wasImmersive.current && !immersive) void applyFullscreen(false);
    wasImmersive.current = immersive;
  }, [immersive]);

  const active = sessions.find((s) => s.id === view);

  return (
    <div className={`app ${immersive ? "immersive" : ""}`}>
      {!immersive && <TitleBar />}
      <main className="main">
        {view === "settings" ? (
          <SettingsView />
        ) : view === "grid" && sessions.some(isDesktop) ? (
          <GridView />
        ) : active?.kind === "terminal" ? (
          <Suspense fallback={null}>
            <TerminalView key={active.id} s={active} />
          </Suspense>
        ) : active ? (
          <SessionView key={active.id} s={active} />
        ) : (
          <HomeView />
        )}
      </main>
      <ConfirmDialog />
      <ConsentDialog />
      {/* 放在单独窗口里的显示器：界面渲染到那些窗口里（portal） */}
      <Popouts />
    </div>
  );
}
