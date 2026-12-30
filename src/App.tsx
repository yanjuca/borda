import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { List, SlidersHorizontal } from "@phosphor-icons/react";
import { api } from "./api";
import { applyThemeCssVars } from "./theme";
import { checkForBordaUpdate } from "./utils/updates";
import { ClockButton } from "./components/ClockButton";
import { DockItem } from "./components/DockItem";
import { InvertedCorner } from "./components/InvertedCorner";
import {
  AppContextMenu,
  type ContextMenuState,
} from "./components/AppContextMenu";
import { WindowListPanel } from "./components/panels/WindowListPanel";
import { CalendarPanel } from "./components/panels/CalendarPanel";
import { ControlCenterPanel } from "./components/panels/ControlCenterPanel";
import { ClipboardPanel } from "./components/panels/ClipboardPanel";
import {
  CommandPalettePanel,
  type LauncherCommandId,
} from "./components/panels/CommandPalettePanel";
import {
  DEFAULT_CONFIG,
  type ActivePanel,
  type AudioState,
  type BordaConfig,
  type ClipboardItem,
  type DockAppGroup,
  type Edge,
  type LauncherApp,
  type MediaState,
  type NetworkState,
  type NotificationsState,
  type RectF,
  type SystemOverview,
  type TrayItem,
  type WindowSnapshot,
} from "./types";

const EASE_BORDA = [0.02, 0.72, 0.15, 0.99] as const;
const EASE_CLOSE = [0.43, 0.1, 0.43, 0.98] as const;

const TRANSITION_OPEN = {
  duration: 0.36,
  ease: EASE_BORDA,
};

const TRANSITION_CLOSE = {
  duration: 0.34,
  ease: EASE_CLOSE,
};

function getHiddenOffset(edge: Edge) {
  switch (edge) {
    case "bottom":
      return { x: 0, y: 92 };
    case "top":
      return { x: 0, y: -92 };
    case "left":
      return { x: -92, y: 0 };
    case "right":
      return { x: 92, y: 0 };
  }
}

interface HoverWindowState {
  appId: string;
  anchorCenterX: number;
  anchorCenterY: number;
}

export default function App() {
  const [config, setConfig] = useState<BordaConfig>(DEFAULT_CONFIG);
  const [snapshot, setSnapshot] = useState<WindowSnapshot>({
    windows: [],
    isFullscreen: false,
    hasMaximized: false,
    foregroundHwnd: 0,
  });
  const [unpinnedOrder, setUnpinnedOrder] = useState<string[]>([]);
  const [visible, setVisible] = useState(true);
  const [activePanel, setActivePanel] = useState<ActivePanel>(null);
  const [contextMenu, setContextMenu] = useState<ContextMenuState>(null);
  const [hoverWindow, setHoverWindow] = useState<HoverWindowState | null>(null);

  const [audio, setAudio] = useState<AudioState | null>(null);
  const [media, setMedia] = useState<MediaState | null>(null);
  const [notifications, setNotifications] = useState<NotificationsState | null>(
    null,
  );
  const [network, setNetwork] = useState<NetworkState | null>(null);
  const [system, setSystem] = useState<SystemOverview | null>(null);
  const [trayItems, setTrayItems] = useState<TrayItem[]>([]);
  const [launcherApps, setLauncherApps] = useState<LauncherApp[]>([]);
  const [clipboardItems, setClipboardItems] = useState<ClipboardItem[]>([]);
  const [calendarNow, setCalendarNow] = useState(() => new Date());

  const [mouseLocalAxis, setMouseLocalAxis] = useState<number | null>(null);
  const [dragState, setDragState] = useState<{
    appId: string;
    offsetPx: number;
  } | null>(null);
  const [ccTriggerHovered, setCcTriggerHovered] = useState(false);
  const [updateAvailableTag, setUpdateAvailableTag] = useState<string | null>(null);
  const [barExtent, setBarExtent] = useState<number>(0);
  const [panelExiting, setPanelExiting] = useState<boolean>(false);
  const panelExitingRef = useRef<boolean>(false);
  panelExitingRef.current = panelExiting;
  const lastWeldedPanelTypeRef = useRef<
    "calendar" | "control-center" | "launcher" | "clipboard"
  >("control-center");

  // Inertial mouse axis smoothing for silky wave magnification
  const targetMouseAxisRef = useRef<number | null>(null);
  const smoothMouseAxisRef = useRef<number | null>(null);
  const mouseRafRef = useRef<number | null>(null);
  const lastSyncRectsRef = useRef<number>(0);
  const syncRectsTimerRef = useRef<number | null>(null);
  const suppressNextClickRef = useRef<boolean>(false);
  const updateCheckedRef = useRef<boolean>(false);

  // Refs for race-free rect reporting, focus history, hover bridge, and slider throttling
  const barRef = useRef<HTMLDivElement | null>(null);
  const panelPopoverRef = useRef<HTMLDivElement | null>(null);
  const floatingLauncherRef = useRef<HTMLDivElement | null>(null);
  const hoverPopoverRef = useRef<HTMLDivElement | null>(null);
  const contextMenuRef = useRef<HTMLDivElement | null>(null);
  const appsRowRef = useRef<HTMLDivElement | null>(null);

  const activePanelRef = useRef<ActivePanel>(null);
  const contextMenuStateRef = useRef<ContextMenuState>(null);
  const hoverWindowRef = useRef<HoverWindowState | null>(null);
  const visibleRef = useRef<boolean>(true);
  const configRef = useRef<BordaConfig>(config);
  const snapshotRef = useRef<WindowSnapshot>(snapshot);
  const launcherModeActiveRef = useRef<boolean>(false);
  const floatingCanvasHeldRef = useRef<boolean>(false);
  const restorePrevFocusRef = useRef<boolean>(false);
  const pendingWeldedPanelRef = useRef<ActivePanel>(null);
  const dockAppsRef = useRef<DockAppGroup[]>([]);
  const handleDockAppClickRef = useRef<
    (app: DockAppGroup, e?: React.MouseEvent) => void
  >(() => {});
  const isDraggingAudioRef = useRef<boolean>(false);
  const isDraggingBrightnessRef = useRef<boolean>(false);
  const volumeThrottleRef = useRef<number>(0);
  const brightnessThrottleRef = useRef<number>(0);
  const lastFocusedHwndByApp = useRef<Map<string, number>>(new Map());
  const hoverOpenTimerRef = useRef<number | null>(null);
  const hoverCloseTimerRef = useRef<number | null>(null);

  activePanelRef.current = activePanel;
  contextMenuStateRef.current = contextMenu;
  hoverWindowRef.current = hoverWindow;
  visibleRef.current = visible;
  configRef.current = config;
  snapshotRef.current = snapshot;

  const isVertical = config.edge === "left" || config.edge === "right";
  const isDocked = config.mode === "docked";

  // Apply live theme CSS variables whenever config updates
  useEffect(() => {
    applyThemeCssVars(config);
  }, [config]);

  // Silent startup update check (once per session when enabled)
  useEffect(() => {
    if (!config.checkUpdatesOnStartup || updateCheckedRef.current) return;
    updateCheckedRef.current = true;
    const timer = window.setTimeout(() => {
      api
        .getAppVersion()
        .then((ver) => checkForBordaUpdate(ver))
        .then((res) => {
          if (res.status === "update-available") {
            setUpdateAvailableTag(res.latestVersion);
          }
        })
        .catch(() => {});
    }, 3500);
    return () => window.clearTimeout(timer);
  }, [config.checkUpdatesOnStartup]);

  // Track last focused window per app so clicking a grouped app restores your exact window
  useEffect(() => {
    if (!snapshot.foregroundHwnd) return;
    const fgWin = snapshot.windows.find(
      (w) => w.hwnd === snapshot.foregroundHwnd,
    );
    if (fgWin) {
      lastFocusedHwndByApp.current.set(fgWin.appId.toLowerCase(), fgWin.hwnd);
    }
  }, [snapshot.foregroundHwnd, snapshot.windows]);

  // ── Initial load & StrictMode-safe Tauri event subscriptions ───────────────
  useEffect(() => {
    let mounted = true;
    const unlisteners: (() => void)[] = [];

    const register = async (promise: Promise<() => void>) => {
      const unlisten = await promise;
      if (!mounted) {
        unlisten();
      } else {
        unlisteners.push(unlisten);
      }
    };

    (async () => {
      // 1. Register ALL Tauri event listeners FIRST so nothing can ever block events/hotkeys/windows!
      await Promise.all([
        register(api.onWindows((snap) => mounted && setSnapshot(snap))),
        register(
          api.onVisibility((vis) => {
            if (!mounted) return;
            setVisible(vis.visible);
            if (!vis.visible) {
              setActivePanel((cur) =>
                (cur?.type === "launcher" || cur?.type === "clipboard") &&
                cur.floating
                  ? cur
                  : null,
              );
              setContextMenu(null);
              setHoverWindow(null);
            }
          }),
        ),
        register(
          api.onConfig((cfg) => {
            if (!mounted) return;
            setConfig(cfg);
          }),
        ),
        register(
          api.onDismiss(() => {
            if (!mounted) return;
            pendingWeldedPanelRef.current = null;
            if (
              activePanelRef.current?.type === "launcher" ||
              activePanelRef.current?.type === "clipboard"
            ) {
              restorePrevFocusRef.current = true;
            }
            setActivePanel(null);
            setContextMenu(null);
            setHoverWindow(null);
          }),
        ),
        register(
          api.onTray((items) => {
            if (!mounted) return;
            setTrayItems(items);
          }),
        ),
        register(
          api.onClipboard((items) => {
            if (!mounted) return;
            setClipboardItems(items);
          }),
        ),
        register(
          api.onExternalDragHover(({ x, y }) => {
            if (!mounted || !appsRowRef.current) return;
            const buttons = appsRowRef.current.querySelectorAll<HTMLButtonElement>(
              "[data-dock-app-id]",
            );
            for (const btn of buttons) {
              const r = btn.getBoundingClientRect();
              if (
                x >= r.left - 4 &&
                x <= r.right + 4 &&
                y >= r.top - 6 &&
                y <= r.bottom + 6
              ) {
                const appId = btn.dataset.dockAppId;
                const target = dockAppsRef.current.find((a) => a.id === appId);
                if (target && target.windows.length > 0) {
                  const lastHwnd = lastFocusedHwndByApp.current.get(target.id);
                  const preferred =
                    (lastHwnd &&
                      target.windows.find((w) => w.hwnd === lastHwnd)) ||
                    target.windows.find((w) => !w.isMinimized) ||
                    target.windows[0];
                  api.focusWindow(preferred.hwnd).catch(() => {});
                }
                break;
              }
            }
          }),
        ),
        register(
          api.onHotkey((payload) => {
            if (!mounted) return;
            if (payload.action === "toggle-control-center") {
              setVisible(true);
              setHoverWindow(null);
              setContextMenu(null);
              const cur = activePanelRef.current;
              const isCurFloating =
                (cur?.type === "launcher" || cur?.type === "clipboard") &&
                cur.floating;
              if (cur?.type === "control-center") {
                pendingWeldedPanelRef.current = null;
                setActivePanel(null);
              } else if (cur && !isCurFloating) {
                // Clean two-phase handoff when switching between different welded panel geometries
                pendingWeldedPanelRef.current = { type: "control-center" };
                setActivePanel(null);
              } else {
                setActivePanel({ type: "control-center" });
              }
            } else if (payload.action === "toggle-notifications") {
              setVisible(true);
              setHoverWindow(null);
              setContextMenu(null);
              const cur = activePanelRef.current;
              const isCurFloating =
                (cur?.type === "launcher" || cur?.type === "clipboard") &&
                cur.floating;
              if (cur?.type === "calendar") {
                pendingWeldedPanelRef.current = null;
                setActivePanel(null);
              } else if (cur && !isCurFloating) {
                pendingWeldedPanelRef.current = { type: "calendar" };
                setActivePanel(null);
              } else {
                setActivePanel({ type: "calendar" });
              }
            } else if (
              payload.action === "toggle-launcher" ||
              payload.action === "toggle-clipboard"
            ) {
              const targetType =
                payload.action === "toggle-clipboard"
                  ? "clipboard"
                  : "launcher";
              setHoverWindow(null);
              setContextMenu(null);
              const cur = activePanelRef.current;
              if (cur?.type === targetType) {
                pendingWeldedPanelRef.current = null;
                restorePrevFocusRef.current = true;
                setActivePanel(null);
              } else {
                const shouldFloat =
                  configRef.current.launcherMode === "floating" ||
                  !visibleRef.current ||
                  snapshotRef.current.isFullscreen;
                const isCurFloating =
                  (cur?.type === "launcher" || cur?.type === "clipboard") &&
                  cur.floating;

                if (shouldFloat) {
                  pendingWeldedPanelRef.current = null;
                  if (isCurFloating) {
                    setActivePanel({ type: targetType, floating: true });
                  } else {
                    // Expand canvas to full monitor BEFORE mounting floating overlay -> ZERO jump/flicker!
                    floatingCanvasHeldRef.current = true;
                    launcherModeActiveRef.current = true;
                    api
                      .setLauncherWindowMode(true, true, false)
                      .then(() => {
                        requestAnimationFrame(() => {
                          if (mounted) {
                            setActivePanel({
                              type: targetType,
                              floating: true,
                            });
                          }
                        });
                      })
                      .catch(() => {
                        if (mounted) {
                          setActivePanel({ type: targetType, floating: true });
                        }
                      });
                  }
                } else if (cur !== null && !isCurFloating) {
                  // Switching directly between welded panels: let outgoing panel retract cleanly first!
                  pendingWeldedPanelRef.current = {
                    type: targetType,
                    floating: false,
                  };
                  setActivePanel(null);
                } else {
                  setActivePanel({ type: targetType, floating: false });
                }
              }
            } else if (
              payload.action === "activate-index" &&
              typeof payload.index === "number"
            ) {
              const target = dockAppsRef.current[payload.index];
              if (target) {
                handleDockAppClickRef.current(target);
              }
            }
          }),
        ),
      ]);

      // 2. Load each state independently (zero Promise.all blocking!)
      api
        .getConfig()
        .then((cfg) => mounted && setConfig(cfg))
        .catch(() => {});
      api
        .getWindowsSnapshot()
        .then((winSnap) => mounted && setSnapshot(winSnap))
        .catch(() => {});
      api
        .getAudioState()
        .then((aud) => mounted && setAudio(aud))
        .catch(() => {});
      api
        .getMediaState()
        .then((med) => mounted && setMedia(med))
        .catch(() => {});
      api
        .getNotifications()
        .then((notif) => mounted && setNotifications(notif))
        .catch(() => {});
      api
        .getNetworkState()
        .then((net) => mounted && setNetwork(net))
        .catch(() => {});
      api
        .getSystemOverview()
        .then((sys) => mounted && setSystem(sys))
        .catch(() => {});
      api
        .getSystrayItems()
        .then((tray) => mounted && setTrayItems(tray))
        .catch(() => {});
      api
        .getLauncherItems(false)
        .then((items) => mounted && setLauncherApps(items))
        .catch(() => {});
      api
        .getClipboardHistory()
        .then((items) => mounted && setClipboardItems(items))
        .catch(() => {});
    })();

    return () => {
      mounted = false;
      unlisteners.forEach((u) => u());
      if (hoverOpenTimerRef.current !== null) {
        window.clearTimeout(hoverOpenTimerRef.current);
      }
      if (hoverCloseTimerRef.current !== null) {
        window.clearTimeout(hoverCloseTimerRef.current);
      }
      if (mouseRafRef.current !== null) {
        cancelAnimationFrame(mouseRafRef.current);
      }
      if (syncRectsTimerRef.current !== null) {
        window.clearTimeout(syncRectsTimerRef.current);
      }
    };
  }, []);

  // Stable unpinned insertion order (never reorders on focus)
  useEffect(() => {
    const pinnedSet = new Set(config.pinnedApps.map((p) => p.id.toLowerCase()));
    const openUnpinned = new Set<string>();
    for (const w of snapshot.windows) {
      const id = w.appId.toLowerCase();
      if (!pinnedSet.has(id)) {
        openUnpinned.add(id);
      }
    }

    setUnpinnedOrder((prev) => {
      const next = prev.filter((id) => openUnpinned.has(id));
      const nextSet = new Set(next);
      for (const id of openUnpinned) {
        if (!nextSet.has(id)) {
          next.push(id);
        }
      }
      if (
        next.length === prev.length &&
        next.every((id, i) => id === prev[i])
      ) {
        return prev;
      }
      return next;
    });
  }, [config.pinnedApps, snapshot.windows]);

  // Temporarily enable keyboard focus (+ full-monitor canvas when floating) while Launcher or Clipboard is open.
  // When closing a floating overlay, keep the full-monitor canvas alive until AnimatePresence onExitComplete
  // finishes so the overlay NEVER teleports or flickers during exit!
  useEffect(() => {
    const isFocusable =
      activePanel?.type === "launcher" || activePanel?.type === "clipboard";
    if (isFocusable) {
      launcherModeActiveRef.current = true;
      if (activePanel.floating) {
        floatingCanvasHeldRef.current = true;
      }
      api
        .setLauncherWindowMode(true, activePanel.floating, false)
        .catch(() => {});
      if (activePanel.type === "launcher") {
        api
          .getLauncherItems(false)
          .then(setLauncherApps)
          .catch(() => {});
      } else {
        api
          .getClipboardHistory()
          .then(setClipboardItems)
          .catch(() => {});
      }
    } else if (launcherModeActiveRef.current) {
      launcherModeActiveRef.current = false;
      const restorePrev = restorePrevFocusRef.current;
      restorePrevFocusRef.current = false;
      const keepFloatingCanvasForExit = floatingCanvasHeldRef.current;
      api
        .setLauncherWindowMode(false, keepFloatingCanvasForExit, restorePrev)
        .catch(() => {});
    }
  }, [activePanel]);

  // Calendar live clock tick only while calendar panel is open
  useEffect(() => {
    if (activePanel?.type !== "calendar") return;
    setCalendarNow(new Date());
    const id = window.setInterval(() => setCalendarNow(new Date()), 1000);
    return () => window.clearInterval(id);
  }, [activePanel?.type]);

  // ── Non-overlapping system polling ─────────────────────────────────────────
  useEffect(() => {
    const refreshAudio = () => {
      if (isDraggingAudioRef.current) return;
      api
        .getAudioState()
        .then((st) => {
          if (!isDraggingAudioRef.current) setAudio(st);
        })
        .catch(() => {});
    };
    const refreshMedia = () =>
      api
        .getMediaState()
        .then(setMedia)
        .catch(() => {});
    const refreshNotifications = () =>
      api
        .getNotifications()
        .then(setNotifications)
        .catch(() => {});
    const refreshNetwork = () =>
      api
        .getNetworkState()
        .then(setNetwork)
        .catch(() => {});
    const refreshSystem = () =>
      api
        .getSystemOverview()
        .then((ov) => {
          setSystem((prev) => {
            if (isDraggingBrightnessRef.current && prev) {
              return { ...ov, brightness: prev.brightness };
            }
            return ov;
          });
        })
        .catch(() => {});
    const refreshTray = () =>
      api
        .getSystrayItems()
        .then(setTrayItems)
        .catch(() => {});

    const ccOpen = activePanel?.type === "control-center";
    const calOpen = activePanel?.type === "calendar";
    if (ccOpen) {
      refreshAudio();
      refreshMedia();
      refreshNetwork();
      refreshSystem();
      refreshTray();
    }
    if (calOpen) {
      refreshNotifications();
    }

    const fastId =
      ccOpen || calOpen
        ? window.setInterval(() => {
            if (ccOpen) {
              refreshAudio();
              refreshMedia();
              refreshNetwork();
              refreshSystem();
            }
            if (calOpen) {
              refreshNotifications();
            }
          }, 1500)
        : null;

    const slowId = window.setInterval(() => {
      if (!ccOpen) {
        refreshAudio();
        refreshNetwork();
      }
    }, 20000);

    return () => {
      if (fastId !== null) window.clearInterval(fastId);
      window.clearInterval(slowId);
    };
  }, [activePanel?.type]);

  // ── Pixel-accurate interactive rect sync (throttled to <=16Hz so hover never floods IPC!) ──
  const flushSyncRects = useCallback(() => {
    const isFloatingOverlayOpen =
      (activePanelRef.current?.type === "launcher" ||
        activePanelRef.current?.type === "clipboard") &&
      activePanelRef.current.floating;
    if (!visibleRef.current && !isFloatingOverlayOpen) {
      if (activePanelRef.current === null) {
        api.reportInteractiveRects([], false).catch(() => {});
      }
      return;
    }
    lastSyncRectsRef.current = performance.now();
    const rects: RectF[] = [];
    const pushEl = (el: HTMLElement | null) => {
      if (!el) return;
      const r = el.getBoundingClientRect();
      if (r.width > 1 && r.height > 1) {
        rects.push({ x: r.left, y: r.top, width: r.width, height: r.height });
      }
    };

    if (visibleRef.current) {
      pushEl(barRef.current);
    }
    if (isFloatingOverlayOpen) {
      pushEl(floatingLauncherRef.current);
    } else if (activePanelRef.current !== null) {
      pushEl(panelPopoverRef.current);
    }
    if (hoverWindowRef.current !== null) {
      pushEl(hoverPopoverRef.current);
    }
    if (contextMenuStateRef.current !== null) {
      pushEl(contextMenuRef.current);
    }

    const hasOpen =
      activePanelRef.current !== null ||
      contextMenuStateRef.current !== null ||
      hoverWindowRef.current !== null;

    if (rects.length > 0) {
      api.reportInteractiveRects(rects, hasOpen).catch(() => {});
    }
  }, []);

  const syncRects = useCallback(() => {
    const elapsed = performance.now() - lastSyncRectsRef.current;
    if (elapsed >= 65) {
      if (syncRectsTimerRef.current !== null) {
        window.clearTimeout(syncRectsTimerRef.current);
        syncRectsTimerRef.current = null;
      }
      flushSyncRects();
    } else if (syncRectsTimerRef.current === null) {
      syncRectsTimerRef.current = window.setTimeout(() => {
        syncRectsTimerRef.current = null;
        flushSyncRects();
      }, 65 - elapsed);
    }
  }, [flushSyncRects]);

  useEffect(() => {
    const isFloatingOverlayNow =
      (activePanel?.type === "launcher" || activePanel?.type === "clipboard") &&
      activePanel.floating;
    if (!visible && !isFloatingOverlayNow) return;
    const measureExtents = () => {
      // Only measure natural resting bar width when NOT widened by a fused panel or hover magnification,
      // otherwise closing a 520px welded launcher poisons barExtent with 520px!
      if (
        barRef.current &&
        targetMouseAxisRef.current === null &&
        activePanelRef.current === null &&
        !panelExitingRef.current
      ) {
        const nextBar = isVertical
          ? barRef.current.offsetHeight
          : barRef.current.offsetWidth;
        if (nextBar > 0) {
          setBarExtent((prev) => (Math.abs(prev - nextBar) > 4 ? nextBar : prev));
        }
      }
    };

    const ro = new ResizeObserver(() => {
      measureExtents();
      syncRects();
    });
    if (barRef.current) ro.observe(barRef.current);
    if (activePanel && panelPopoverRef.current) {
      ro.observe(panelPopoverRef.current);
    }
    if (isFloatingOverlayNow && floatingLauncherRef.current) {
      ro.observe(floatingLauncherRef.current);
    }
    if (hoverWindow && hoverPopoverRef.current) {
      ro.observe(hoverPopoverRef.current);
    }
    if (contextMenu && contextMenuRef.current) {
      ro.observe(contextMenuRef.current);
    }

    measureExtents();
    flushSyncRects();
    // Discrete sync checkpoints instead of a 60fps 820ms RAF loop
    const t0 = window.setTimeout(flushSyncRects, 45);
    const t1 = window.setTimeout(flushSyncRects, 140);
    const t2 = window.setTimeout(flushSyncRects, 380);
    const t3 = window.setTimeout(() => {
      measureExtents();
      flushSyncRects();
    }, 780);

    return () => {
      ro.disconnect();
      window.clearTimeout(t0);
      window.clearTimeout(t1);
      window.clearTimeout(t2);
      window.clearTimeout(t3);
    };
  }, [
    syncRects,
    flushSyncRects,
    visible,
    isVertical,
    config.edge,
    config.mode,
    config.pillScale,
    config.floatingMargin,
    config.pinnedApps.length,
    activePanel,
    hoverWindow,
    contextMenu,
    snapshot.windows.length,
  ]);

  // ── Pure grouping of pinned apps + open windows ────────────────────────────
  const dockApps = useMemo<DockAppGroup[]>(() => {
    const map = new Map<string, DockAppGroup>();
    const pinnedOrder: string[] = [];

    for (const pin of config.pinnedApps) {
      const id = pin.id.toLowerCase();
      if (map.has(id)) continue;
      pinnedOrder.push(id);
      map.set(id, {
        id,
        name: pin.name,
        exePath: pin.exePath,
        args: pin.args,
        iconDataUrl: pin.iconDataUrl,
        isPinned: true,
        windows: [],
        isActive: false,
        isFlashing: false,
        isOpen: false,
      });
    }

    for (const win of snapshot.windows) {
      const id = win.appId.toLowerCase();
      const existing = map.get(id);
      if (existing) {
        existing.windows.push(win);
        existing.isOpen = true;
        if (win.isActive) existing.isActive = true;
        if (win.isFlashing) existing.isFlashing = true;
        if (!existing.iconDataUrl && win.iconDataUrl) {
          existing.iconDataUrl = win.iconDataUrl;
        }
      } else {
        map.set(id, {
          id,
          name: win.appName,
          exePath: win.exePath,
          args: null,
          iconDataUrl: win.iconDataUrl,
          isPinned: false,
          windows: [win],
          isActive: win.isActive,
          isFlashing: Boolean(win.isFlashing),
          isOpen: true,
        });
      }
    }

    const ordered: DockAppGroup[] = [];
    const emitted = new Set<string>();
    for (const id of pinnedOrder) {
      const g = map.get(id);
      if (g) {
        ordered.push(g);
        emitted.add(id);
      }
    }
    for (const id of unpinnedOrder) {
      if (!emitted.has(id)) {
        const g = map.get(id);
        if (g) {
          ordered.push(g);
          emitted.add(id);
        }
      }
    }
    for (const [id, g] of map.entries()) {
      if (!emitted.has(id)) {
        ordered.push(g);
      }
    }

    return ordered;
  }, [config.pinnedApps, snapshot.windows, unpinnedOrder]);

  const hoveredWindowsApp = useMemo(() => {
    if (!hoverWindow) return null;
    const found = dockApps.find((a) => a.id === hoverWindow.appId) ?? null;
    return found && found.windows.length > 1 ? found : null;
  }, [hoverWindow, dockApps]);

  useEffect(() => {
    if (hoverWindow && !hoveredWindowsApp) {
      setHoverWindow(null);
    }
  }, [hoverWindow, hoveredWindowsApp]);

  // ── Hover preview timers (only opens window list on mouse hover!) ──────────
  const clearHoverTimers = useCallback(() => {
    if (hoverOpenTimerRef.current !== null) {
      window.clearTimeout(hoverOpenTimerRef.current);
      hoverOpenTimerRef.current = null;
    }
    if (hoverCloseTimerRef.current !== null) {
      window.clearTimeout(hoverCloseTimerRef.current);
      hoverCloseTimerRef.current = null;
    }
  }, []);

  const scheduleHoverClose = useCallback(() => {
    if (hoverOpenTimerRef.current !== null) {
      window.clearTimeout(hoverOpenTimerRef.current);
      hoverOpenTimerRef.current = null;
    }
    if (hoverCloseTimerRef.current !== null) {
      window.clearTimeout(hoverCloseTimerRef.current);
    }
    hoverCloseTimerRef.current = window.setTimeout(() => {
      hoverCloseTimerRef.current = null;
      setHoverWindow(null);
    }, 240);
  }, []);

  const handleDockItemHoverEnter = useCallback(
    (app: DockAppGroup, el: HTMLButtonElement) => {
      if (
        activePanelRef.current !== null ||
        contextMenuStateRef.current !== null
      ) {
        return;
      }
      if (app.windows.length <= 1) {
        // Moving onto a single-window or closed app closes any open hover preview cleanly
        if (hoverWindowRef.current !== null) {
          scheduleHoverClose();
        }
        return;
      }

      clearHoverTimers();
      const rect = el.getBoundingClientRect();
      const delay = hoverWindowRef.current
        ? 90
        : Math.max(150, config.hoverPreviewDelayMs || 500);

      hoverOpenTimerRef.current = window.setTimeout(() => {
        hoverOpenTimerRef.current = null;
        if (
          activePanelRef.current === null &&
          contextMenuStateRef.current === null
        ) {
          setHoverWindow({
            appId: app.id,
            anchorCenterX: rect.left + rect.width / 2,
            anchorCenterY: rect.top + rect.height / 2,
          });
        }
      }, delay);
    },
    [clearHoverTimers, scheduleHoverClose, config.hoverPreviewDelayMs],
  );

  const handleDockItemHoverLeave = useCallback(() => {
    scheduleHoverClose();
  }, [scheduleHoverClose]);

  // ── Actions ────────────────────────────────────────────────────────────────
  const togglePanel = useCallback(
    (next: ActivePanel) => {
      clearHoverTimers();
      setHoverWindow(null);
      setContextMenu(null);
      const cur = activePanelRef.current;
      if (!next || !cur) {
        pendingWeldedPanelRef.current = null;
        setActivePanel(next);
        return;
      }
      if (cur.type === next.type) {
        pendingWeldedPanelRef.current = null;
        setActivePanel(null);
        return;
      }
      const isCurFloating =
        (cur.type === "launcher" || cur.type === "clipboard") && cur.floating;
      if (!isCurFloating) {
        pendingWeldedPanelRef.current = next;
        setActivePanel(null);
      } else {
        setActivePanel(next);
      }
    },
    [clearHoverTimers],
  );

  // Native Windows taskbar click behaviors:
  // - Ctrl + Shift + Click -> Run as Administrator
  // - Shift + Click        -> Launch new instance
  // - Ctrl + Click         -> Cycle grouped windows
  // - Normal Click         -> Bring running app directly to foreground (or launch if closed)
  const handleDockAppClick = useCallback(
    (app: DockAppGroup, e?: React.MouseEvent) => {
      if (suppressNextClickRef.current) {
        suppressNextClickRef.current = false;
        return;
      }

      clearHoverTimers();
      setHoverWindow(null);
      setContextMenu(null);
      setActivePanel(null);
      api.recordAppUsage(app.id).catch(() => {});

      if (e?.ctrlKey && e?.shiftKey) {
        api.launchAppElevated(app.exePath, app.args).catch(() => {});
        return;
      }

      if (e?.shiftKey) {
        api.launchApp(app.exePath, app.args).catch(() => {});
        return;
      }

      if (app.windows.length === 0) {
        api.launchApp(app.exePath, app.args).catch(() => {});
        return;
      }

      if (app.windows.length === 1) {
        const w = app.windows[0];
        if (w.isActive && !w.isMinimized) {
          api.focusOrToggleWindow(w.hwnd, true).catch(() => {});
        } else {
          api.focusWindow(w.hwnd).catch(() => {});
        }
        return;
      }

      // 2+ grouped windows: Ctrl+Click always cycles; normal click restores last focused or cycles if active
      const activeIdx = app.windows.findIndex(
        (w) => w.isActive && !w.isMinimized,
      );
      if (e?.ctrlKey) {
        const nextIdx = activeIdx === -1 ? 0 : (activeIdx + 1) % app.windows.length;
        api.focusWindow(app.windows[nextIdx].hwnd).catch(() => {});
        return;
      }

      if (activeIdx !== -1) {
        const nextWin = app.windows[(activeIdx + 1) % app.windows.length];
        api.focusWindow(nextWin.hwnd).catch(() => {});
      } else {
        const lastHwnd = lastFocusedHwndByApp.current.get(app.id);
        const preferred =
          (lastHwnd && app.windows.find((w) => w.hwnd === lastHwnd)) ||
          app.windows.find((w) => !w.isMinimized) ||
          app.windows[0];
        api.focusWindow(preferred.hwnd).catch(() => {});
      }
    },
    [clearHoverTimers],
  );

  dockAppsRef.current = dockApps;
  handleDockAppClickRef.current = handleDockAppClick;

  const handleUpdateConfig = useCallback((patch: Partial<BordaConfig>) => {
    setConfig((prev) => {
      const next = { ...prev, ...patch };
      api
        .updateConfig(next)
        .then((saved) => setConfig(saved))
        .catch((err) => console.error("Erro ao atualizar config:", err));
      return next;
    });
  }, []);

  // Pointer-based physics spring reorder (pinned stays persisted, unpinned stays session-ordered)
  const handlePointerStartDrag = useCallback(
    (e: React.PointerEvent, app: DockAppGroup, startIdx: number) => {
      if (e.button !== 0) return;

      const baseSize =
        config.pillScale === "compact"
          ? 34
          : config.pillScale === "comfortable"
            ? 42
            : 38;
      const slotStep = baseSize + 4;
      const startCoord = isVertical ? e.clientY : e.clientX;
      let anchorCoord = startCoord;
      let currentIdx = startIdx;
      let started = false;
      let pinnedOrderDirty = false;
      let latestPinnedIds: string[] = config.pinnedApps.map((p) =>
        p.id.toLowerCase(),
      );

      const pinnedCount = config.pinnedApps.length;
      const groupMin = app.isPinned ? 0 : pinnedCount;
      const groupMax = app.isPinned
        ? Math.max(0, pinnedCount - 1)
        : Math.max(pinnedCount, dockAppsRef.current.length - 1);

      const onMove = (ev: PointerEvent) => {
        const pos = isVertical ? ev.clientY : ev.clientX;
        const rawDelta = pos - anchorCoord;

        if (!started) {
          if (Math.abs(pos - startCoord) < 6) return;
          started = true;
          suppressNextClickRef.current = true;
          clearHoverTimers();
          setHoverWindow(null);
          setActivePanel(null);
          setContextMenu(null);
          targetMouseAxisRef.current = null;
          smoothMouseAxisRef.current = null;
          setMouseLocalAxis(null);
        }

        const shiftSlots = Math.trunc(rawDelta / (slotStep * 0.65));
        if (shiftSlots !== 0) {
          const nextIdx = Math.max(
            groupMin,
            Math.min(groupMax, currentIdx + shiftSlots),
          );
          if (nextIdx !== currentIdx) {
            const stepsMoved = nextIdx - currentIdx;
            anchorCoord += stepsMoved * slotStep;
            currentIdx = nextIdx;

            if (app.isPinned) {
              pinnedOrderDirty = true;
              setConfig((prev) => {
                const pins = [...prev.pinnedApps];
                const from = pins.findIndex(
                  (p) => p.id.toLowerCase() === app.id,
                );
                if (from === -1 || from === nextIdx) return prev;
                const [moved] = pins.splice(from, 1);
                pins.splice(nextIdx, 0, moved);
                latestPinnedIds = pins.map((p) => p.id.toLowerCase());
                return { ...prev, pinnedApps: pins };
              });
            } else {
              const targetUnpinnedIdx = nextIdx - pinnedCount;
              setUnpinnedOrder((prev) => {
                const next = [...prev];
                const from = next.indexOf(app.id);
                if (from === -1 || from === targetUnpinnedIdx) return prev;
                const [moved] = next.splice(from, 1);
                next.splice(targetUnpinnedIdx, 0, moved);
                return next;
              });
            }
          }
        }

        setDragState({ appId: app.id, offsetPx: pos - anchorCoord });
      };

      const onUp = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", onUp);
        setDragState(null);
        if (started) {
          window.setTimeout(() => {
            suppressNextClickRef.current = false;
          }, 80);
          if (pinnedOrderDirty && latestPinnedIds.length > 0) {
            api
              .reorderPinnedApps(latestPinnedIds)
              .then(setConfig)
              .catch(() => {});
          }
        }
      };

      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      window.addEventListener("pointercancel", onUp);
    },
    [clearHoverTimers, config.pillScale, config.pinnedApps, isVertical],
  );

  const throttledMasterVolume = useCallback((vol: number) => {
    setAudio((prev) =>
      prev ? { ...prev, masterVolume: vol, masterMuted: false } : prev,
    );
    const now = performance.now();
    if (now - volumeThrottleRef.current >= 25) {
      volumeThrottleRef.current = now;
      api.setMasterVolume(vol).catch(() => {});
    } else {
      window.setTimeout(() => api.setMasterVolume(vol).catch(() => {}), 30);
    }
  }, []);

  const throttledBrightness = useCallback((level: number) => {
    setSystem((prev) =>
      prev
        ? { ...prev, brightness: { ...prev.brightness, level } }
        : prev,
    );
    const now = performance.now();
    if (now - brightnessThrottleRef.current >= 35) {
      brightnessThrottleRef.current = now;
      api.setBrightness(level).catch(() => {});
    } else {
      window.setTimeout(() => api.setBrightness(level).catch(() => {}), 45);
    }
  }, []);

  const handleAppsMouseMove = (e: React.MouseEvent) => {
    if (!appsRowRef.current) return;
    const rect = appsRowRef.current.getBoundingClientRect();
    const extent = isVertical ? rect.height : rect.width;
    const count = dockAppsRef.current.length;
    if (extent <= 1 || count === 0) return;

    // Map pointer proportionally into resting-slot coordinate space so slot expansion
    // NEVER feeds back into item centers (zero magnification jitter / "tremelique")!
    const baseSize =
      config.pillScale === "compact"
        ? 34
        : config.pillScale === "comfortable"
          ? 42
          : 38;
    const restTotal = count * (baseSize + 4);
    const localPos = isVertical ? e.clientY - rect.top : e.clientX - rect.left;
    const u = Math.max(0, Math.min(1, localPos / extent));
    const rawRestAxis = u * restTotal;
    targetMouseAxisRef.current = rawRestAxis;

    // First entry snaps smoothly to pointer; subsequent motion glides with inertial follow-through
    if (smoothMouseAxisRef.current === null) {
      smoothMouseAxisRef.current = rawRestAxis;
      setMouseLocalAxis(rawRestAxis);
      return;
    }

    if (mouseRafRef.current === null) {
      const step = () => {
        const target = targetMouseAxisRef.current;
        const current = smoothMouseAxisRef.current;
        if (target === null || current === null) {
          mouseRafRef.current = null;
          return;
        }
        const delta = target - current;
        if (Math.abs(delta) < 1.2) {
          smoothMouseAxisRef.current = target;
          setMouseLocalAxis(Math.round(target));
          mouseRafRef.current = null;
          return;
        }
        const next = current + delta * 0.28;
        smoothMouseAxisRef.current = next;
        setMouseLocalAxis((prev) =>
          prev !== null && Math.abs(prev - next) < 1.5 ? prev : Math.round(next),
        );
        mouseRafRef.current = requestAnimationFrame(step);
      };
      mouseRafRef.current = requestAnimationFrame(step);
    }
  };

  const handleAppsMouseLeave = () => {
    targetMouseAxisRef.current = null;
    smoothMouseAxisRef.current = null;
    if (mouseRafRef.current !== null) {
      cancelAnimationFrame(mouseRafRef.current);
      mouseRafRef.current = null;
    }
    setMouseLocalAxis(null);
  };

  // ── Extremity Components (Date/Clock on one end, Control Center drawer on the other) ─
  const clockTrigger = (
    <ClockButton
      isVertical={isVertical}
      isActive={activePanel?.type === "calendar"}
      showDate={config.showClockDate}
      clock24h={config.clock24h}
      showSeconds={config.showClockSeconds}
      onClick={() => togglePanel({ type: "calendar" })}
    />
  );

  const ccIsOpen = activePanel?.type === "control-center";

  const controlCenterTrigger = (
    <motion.button
      whileTap={{ scale: 0.9 }}
      type="button"
      aria-label={
        ccIsOpen ? "Fechar Central de Controle" : "Abrir Central de Controle"
      }
      onMouseEnter={() => setCcTriggerHovered(true)}
      onMouseLeave={() => setCcTriggerHovered(false)}
      onClick={() => togglePanel({ type: "control-center" })}
      className={`relative flex items-center justify-center rounded-xl transition-all duration-200 cursor-pointer shrink-0 ${
        isVertical ? "w-9 h-9" : "w-9 h-8"
      } ${
        ccIsOpen
          ? "text-white [filter:drop-shadow(0_0_8px_rgba(var(--borda-accent-rgb),0.55))]"
          : "text-zinc-400 hover:text-white"
      }`}
    >
      <AnimatePresence mode="wait" initial={false}>
        {ccIsOpen ? (
          <motion.span
            key="cc-icon-open"
            initial={{ opacity: 0, rotate: -45, scale: 0.78 }}
            animate={{ opacity: 1, rotate: 0, scale: 1 }}
            exit={{ opacity: 0, rotate: 45, scale: 0.78 }}
            transition={{ duration: 0.18, ease: EASE_BORDA }}
            className="flex items-center justify-center"
          >
            <SlidersHorizontal size={18} weight="bold" />
          </motion.span>
        ) : (
          <motion.span
            key="cc-icon-closed"
            initial={{ opacity: 0, rotate: 45, scale: 0.78 }}
            animate={{ opacity: 1, rotate: 0, scale: 1 }}
            exit={{ opacity: 0, rotate: -45, scale: 0.78 }}
            transition={{ duration: 0.18, ease: EASE_BORDA }}
            className="flex items-center justify-center"
          >
            <List size={18} weight={ccTriggerHovered ? "bold" : "regular"} />
          </motion.span>
        )}
      </AnimatePresence>
      {(audio?.masterMuted || (network && !network.connected)) && (
        <span className="absolute top-1.5 right-1.5 w-1.5 h-1.5 rounded-full bg-red-400" />
      )}
      {updateAvailableTag && !audio?.masterMuted && network?.connected && (
        <span
          style={{ backgroundColor: "var(--borda-accent)" }}
          className="absolute top-1.5 right-1.5 w-1.5 h-1.5 rounded-full borda-indicator-glow"
        />
      )}
    </motion.button>
  );

  const startExtremity = config.swapBarEnds
    ? controlCenterTrigger
    : clockTrigger;
  const endExtremity = config.swapBarEnds ? clockTrigger : controlCenterTrigger;

  const suppressTooltip =
    activePanel !== null || contextMenu !== null || hoverWindow !== null;

  // ── Main Bar Strip (responsive across all 4 edges, zero distortion!) ───────
  const mainStrip = (
    <div
      onContextMenu={(e) => {
        e.preventDefault();
        clearHoverTimers();
        setHoverWindow(null);
        setActivePanel(null);
        setContextMenu({ kind: "bar", x: e.clientX, y: e.clientY });
      }}
      className={`flex items-center justify-between ${isVertical ? "flex-col" : "flex-row"} ${
        isDocked
          ? isVertical
            ? "h-full w-full py-2.5 px-1.5 gap-2"
            : "w-full h-full px-3 gap-2"
          : isVertical
            ? "h-full py-2 px-1.5 gap-2"
            : "w-full px-2 py-1.5 gap-2"
      }`}
    >
      {/* Start extremity */}
      <div className="shrink-0 flex items-center justify-center">
        {startExtremity}
      </div>

      {/* Apps group — overflow-visible so tooltips & lifted icons are never clipped or shadowed */}
      <div
        ref={appsRowRef}
        onMouseMove={handleAppsMouseMove}
        onMouseLeave={handleAppsMouseLeave}
        className={`relative flex items-center overflow-visible ${
          isVertical ? "flex-col" : "flex-row"
        }`}
      >
        <AnimatePresence initial={false}>
          {dockApps.map((app, index) => (
            <DockItem
              key={app.id}
              app={app}
              index={index}
              edge={config.edge}
              scaleMode={config.pillScale}
              indicatorStyle={config.indicatorStyle}
              magnification={config.magnification}
              mouseRestAxis={mouseLocalAxis}
              isPreviewOpen={hoverWindow?.appId === app.id}
              suppressTooltip={suppressTooltip || dragState !== null}
              isDragging={dragState?.appId === app.id}
              isAnyDragging={dragState !== null}
              dragOffsetPx={
                dragState?.appId === app.id ? dragState.offsetPx : 0
              }
              onPointerStartDrag={handlePointerStartDrag}
              onClick={(e) => handleDockAppClick(app, e)}
              onMiddleClick={() =>
                api.launchApp(app.exePath, app.args).catch(() => {})
              }
              onContextMenu={(e) => {
                e.preventDefault();
                e.stopPropagation();
                clearHoverTimers();
                setHoverWindow(null);
                setActivePanel(null);
                setContextMenu({ kind: "app", x: e.clientX, y: e.clientY, app });
              }}
              onHoverEnter={handleDockItemHoverEnter}
              onHoverLeave={handleDockItemHoverLeave}
            />
          ))}
        </AnimatePresence>
      </div>

      {/* End extremity */}
      <div className="shrink-0 flex items-center justify-center">
        {endExtremity}
      </div>
    </div>
  );

  // Hover Window List positioning (anchored directly to hovered icon, wide enough for live thumbnails)
  const hoverPopoverStyle = useMemo<React.CSSProperties>(() => {
    if (!hoverWindow) return {};
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const count = hoveredWindowsApp?.windows.length ?? 2;
    const popW = Math.min(vw - 24, Math.max(240, Math.min(count, 3) * 214 + 32));
    const popH = 220;
    const gap = isDocked ? 54 : (config.floatingMargin || 10) + 56;

    if (config.edge === "bottom") {
      const left = Math.max(
        10,
        Math.min(hoverWindow.anchorCenterX - popW / 2, vw - popW - 10),
      );
      return { left, bottom: gap };
    }
    if (config.edge === "top") {
      const left = Math.max(
        10,
        Math.min(hoverWindow.anchorCenterX - popW / 2, vw - popW - 10),
      );
      return { left, top: gap };
    }
    if (config.edge === "left") {
      const top = Math.max(
        10,
        Math.min(hoverWindow.anchorCenterY - popH / 2, vh - popH - 10),
      );
      return { left: gap, top };
    }
    const top = Math.max(
      10,
      Math.min(hoverWindow.anchorCenterY - popH / 2, vh - popH - 10),
    );
    return { right: gap, top };
  }, [hoverWindow, hoveredWindowsApp?.windows.length, config.edge, config.floatingMargin, isDocked]);

  const panelSlideOrigin = {
    x: config.edge === "left" ? -12 : config.edge === "right" ? 12 : 0,
    y: config.edge === "top" ? -12 : config.edge === "bottom" ? 12 : 0,
  };

  // ── Canvas alignment & floating margin ─────────────────────────────────────
  const canvasAlignClass =
    config.edge === "bottom"
      ? "items-end justify-center"
      : config.edge === "top"
        ? "items-start justify-center"
        : config.edge === "left"
          ? "items-center justify-start"
          : "items-center justify-end";

  const pillMarginStyle: React.CSSProperties = isDocked
    ? {}
    : config.edge === "bottom"
      ? { marginBottom: config.floatingMargin }
      : config.edge === "top"
        ? { marginTop: config.floatingMargin }
        : config.edge === "left"
          ? { marginLeft: config.floatingMargin }
          : { marginRight: config.floatingMargin };

  const dockedSizeClass =
    config.edge === "bottom" || config.edge === "top"
      ? "w-full h-[46px]"
      : "h-full w-[52px]";

  const hiddenOffset = getHiddenOffset(config.edge);

  const isFloatingOverlay =
    (activePanel?.type === "launcher" || activePanel?.type === "clipboard") &&
    activePanel.floating;
  const weldedPanel =
    activePanel && !isFloatingOverlay ? activePanel : null;

  if (weldedPanel) {
    lastWeldedPanelTypeRef.current = weldedPanel.type;
  }
  const activeOrExitingWeldedType = weldedPanel
    ? weldedPanel.type
    : lastWeldedPanelTypeRef.current;

  // ── Welded Notch Pixel geometry (364px CC/Calendar, 520px Command Palette & Clipboard + concave ears) ─
  const expectedPanelExtent =
    activeOrExitingWeldedType === "launcher" ||
    activeOrExitingWeldedType === "clipboard"
      ? isVertical
        ? 380
        : 520
      : activeOrExitingWeldedType === "calendar"
        ? isVertical
          ? 420
          : 364
        : isVertical
          ? 340
          : 364;
  const effectivePanelExtent = expectedPanelExtent;
  const panelWeldedVisual = weldedPanel !== null || panelExiting;
  const barWiderThanPanel =
    isDocked || barExtent > effectivePanelExtent + 64;
  // Fuse into ONE single seamless monolith whenever the pill is narrower than the panel + concave ears:
  // - `fusePanelAndBar` stays true through exit so the single outer border never splits mid-retract
  // - `fuseTargetExpanded` drops immediately on close so width & height shrink TOGETHER in 1 fluid curve!
  const fusePanelAndBar =
    !isDocked && panelWeldedVisual && !barWiderThanPanel;
  const fuseTargetExpanded =
    !isDocked && weldedPanel !== null && !barWiderThanPanel;
  const fusedExtent = fusePanelAndBar
    ? Math.max(barExtent, effectivePanelExtent)
    : undefined;
  const fusedRetractExtent = barExtent > 0 ? barExtent : "auto";

  const isStartPanel =
    (activeOrExitingWeldedType === "calendar" && !config.swapBarEnds) ||
    (activeOrExitingWeldedType === "control-center" && config.swapBarEnds);
  const isCenteredDockedPanel =
    activeOrExitingWeldedType === "launcher" ||
    activeOrExitingWeldedType === "clipboard";

  const barR = isDocked ? 0 : config.cornerRadius || 16;
  const outerR = fusePanelAndBar ? barR : Math.max(18, barR + 2);

  // Panel style:
  // - When fused inside the single outer monolith (`fusePanelAndBar`): NO duplicate outer border!
  // - When rising above a wider bar (`barWiderThanPanel`): crisp 3-sided border + concave InvertedCorners!
  const panelWeldedStyle: React.CSSProperties = (() => {
    const surfaceBg =
      activeOrExitingWeldedType === "launcher" ||
      activeOrExitingWeldedType === "clipboard"
        ? "#000000"
        : "rgba(var(--borda-surface-rgb), var(--borda-surface-opacity))";

    if (fusePanelAndBar) {
      return isVertical
        ? { background: surfaceBg, height: "100%" }
        : { background: surfaceBg, width: "100%" };
    }

    const baseBg: React.CSSProperties = {
      background: surfaceBg,
      borderColor: "var(--borda-border)",
      borderStyle: "solid",
    };

    const extentStyle: React.CSSProperties = isVertical
      ? { height: `${effectivePanelExtent}px` }
      : { width: `${effectivePanelExtent}px` };

    if (config.edge === "bottom") {
      return {
        ...baseBg,
        ...extentStyle,
        borderTopWidth: "1px",
        borderLeftWidth: "1px",
        borderRightWidth: "1px",
        borderBottomWidth: "0px",
        borderRadius: `${outerR}px ${outerR}px 0 0`,
        marginBottom: "-1px",
      };
    }
    if (config.edge === "top") {
      return {
        ...baseBg,
        ...extentStyle,
        borderBottomWidth: "1px",
        borderLeftWidth: "1px",
        borderRightWidth: "1px",
        borderTopWidth: "0px",
        borderRadius: `0 0 ${outerR}px ${outerR}px`,
        marginTop: "-1px",
      };
    }
    if (config.edge === "left") {
      return {
        ...baseBg,
        ...extentStyle,
        borderTopWidth: "1px",
        borderRightWidth: "1px",
        borderBottomWidth: "1px",
        borderLeftWidth: "0px",
        borderRadius: `0 ${outerR}px ${outerR}px 0`,
        marginLeft: "-1px",
      };
    }
    return {
      ...baseBg,
      ...extentStyle,
      borderTopWidth: "1px",
      borderLeftWidth: "1px",
      borderBottomWidth: "1px",
      borderRightWidth: "0px",
      borderRadius: `${outerR}px 0 0 ${outerR}px`,
      marginRight: "-1px",
    };
  })();

  // Track welded state through exit animation so monolith border stays unified until panel reaches 0px
  useEffect(() => {
    if (weldedPanel !== null) {
      setPanelExiting(true);
    }
  }, [weldedPanel]);

  // Unified outer assembly style: when fused, the outer motion.div ITSELF is the single rounded surface!
  const assemblyContainerStyle: React.CSSProperties = fusePanelAndBar
    ? {
        ...pillMarginStyle,
        borderRadius: `${barR}px`,
      }
    : pillMarginStyle;

  // Bar style: transparent borderless bottom strip when fused inside the unified monolith;
  // full .borda-surface pill when resting or when wider than panel with concave ears.
  const barWeldedStyle: React.CSSProperties = (() => {
    if (fusePanelAndBar) {
      return {};
    }
    return {
      borderRadius: isDocked ? 0 : `${barR}px`,
    };
  })();

  const dockedPanelAlignClass = !isDocked
    ? ""
    : isCenteredDockedPanel
      ? "self-center"
      : isVertical
        ? isStartPanel
          ? "self-start mt-5"
          : "self-end mb-5"
        : isStartPanel
          ? "self-start ml-5"
          : "self-end mr-5";

  const handleExecuteLauncherApp = useCallback(
    (
      app: {
        id: string;
        exePath: string;
        args?: string | null;
        openHwnd: number | null;
      },
      modifiers: { shift: boolean; ctrl: boolean },
    ) => {
      restorePrevFocusRef.current = false;
      setActivePanel(null);
      api.recordAppUsage(app.id).catch(() => {});

      if (modifiers.ctrl && modifiers.shift) {
        api.launchAppElevated(app.exePath, app.args).catch(() => {});
        return;
      }
      if (modifiers.shift || !app.openHwnd) {
        api.launchApp(app.exePath, app.args).catch(() => {});
        return;
      }
      api.focusWindow(app.openHwnd).catch(() => {});
    },
    [],
  );

  const handleExecuteLauncherCommand = useCallback(
    (commandId: LauncherCommandId) => {
      restorePrevFocusRef.current = false;
      switch (commandId) {
        case "open-settings":
          setActivePanel(null);
          api.openSettingsWindow().catch(() => {});
          break;
        case "open-control-center":
          setVisible(true);
          setActivePanel({ type: "control-center" });
          break;
        case "open-calendar":
          setVisible(true);
          setActivePanel({ type: "calendar" });
          break;
        case "open-clipboard": {
          const shouldFloat =
            configRef.current.launcherMode === "floating" ||
            !visibleRef.current ||
            snapshotRef.current.isFullscreen;
          if (shouldFloat) {
            setActivePanel({ type: "clipboard", floating: true });
          } else {
            pendingWeldedPanelRef.current = {
              type: "clipboard",
              floating: false,
            };
            setActivePanel(null);
          }
          break;
        }
        case "open-task-manager":
          setActivePanel(null);
          api.openTaskManager().catch(() => {});
          break;
        case "open-windows-settings":
          setActivePanel(null);
          api.openMsSettings("ms-settings:").catch(() => {});
          break;
        case "toggle-bar-mode":
          setActivePanel(null);
          handleUpdateConfig({ mode: isDocked ? "pill" : "docked" });
          break;
        case "power-lock":
          setActivePanel(null);
          api.powerAction("lock").catch(() => {});
          break;
        case "power-sleep":
          setActivePanel(null);
          api.powerAction("sleep").catch(() => {});
          break;
        case "power-restart":
          setActivePanel(null);
          api.powerAction("restart").catch(() => {});
          break;
        case "power-shutdown":
          setActivePanel(null);
          api.powerAction("shutdown").catch(() => {});
          break;
        case "quit-borda":
          setActivePanel(null);
          api.quitBorda().catch(() => {});
          break;
      }
    },
    [handleUpdateConfig, isDocked],
  );

  const handleDismissLauncher = useCallback(() => {
    restorePrevFocusRef.current = true;
    setActivePanel(null);
  }, []);

  const handlePasteClipboardItem = useCallback(
    (id: string, autoPaste: boolean) => {
      // Restore focus to previous window immediately so Rust's 95ms Ctrl+V lands right in it!
      restorePrevFocusRef.current = true;
      setActivePanel(null);
      api.pasteClipboardItem(id, autoPaste).catch(() => {});
    },
    [],
  );

  // ── Render active panel content ────────────────────────────────────────────
  const renderActivePanelBody = () => {
    if (!weldedPanel) return null;
    if (weldedPanel.type === "clipboard") {
      return (
        <ClipboardPanel
          floating={false}
          items={clipboardItems}
          onPasteItem={handlePasteClipboardItem}
          onTogglePin={(id) =>
            api.togglePinClipboardItem(id).then(setClipboardItems).catch(() => {})
          }
          onDeleteItem={(id) =>
            api.deleteClipboardItem(id).then(setClipboardItems).catch(() => {})
          }
          onClearAll={() =>
            api.clearClipboardHistory().then(setClipboardItems).catch(() => {})
          }
          onDismiss={handleDismissLauncher}
        />
      );
    }
    if (weldedPanel.type === "launcher") {
      return (
        <CommandPalettePanel
          edge={config.edge}
          floating={false}
          dockApps={dockApps}
          launcherApps={launcherApps}
          lastFocusedHwndByApp={lastFocusedHwndByApp.current}
          onExecuteApp={handleExecuteLauncherApp}
          onExecuteCommand={handleExecuteLauncherCommand}
          onDismiss={handleDismissLauncher}
        />
      );
    }
    if (weldedPanel.type === "calendar") {
      return (
        <CalendarPanel
          now={calendarNow}
          edge={config.edge}
          clock24h={config.clock24h}
          notifications={notifications}
          onActivateNotification={(item) => {
            api
              .activateNotification(item.id, item.hwnd, item.toastId)
              .then(() =>
                api.getNotifications().then(setNotifications).catch(() => {}),
              )
              .catch(() => {});
            if (item.hwnd) {
              setActivePanel(null);
            }
          }}
          onDismissNotification={(item) => {
            api
              .dismissNotification(item.id, item.hwnd, item.toastId)
              .then(() =>
                api.getNotifications().then(setNotifications).catch(() => {}),
              )
              .catch(() => {});
          }}
          onClearAllNotifications={() => {
            api
              .clearAllNotifications()
              .then(() =>
                api.getNotifications().then(setNotifications).catch(() => {}),
              )
              .catch(() => {});
          }}
          onOpenNotificationSettings={() => {
            api.openMsSettings("ms-settings:notifications").catch(() => {});
            setActivePanel(null);
          }}
        />
      );
    }
    return (
      <ControlCenterPanel
        config={config}
        audio={audio}
        media={media}
        network={network}
        system={system}
        trayItems={trayItems}
        onMasterVolume={throttledMasterVolume}
        onMasterMute={(muted) => {
          setAudio((prev) =>
            prev ? { ...prev, masterMuted: muted } : prev,
          );
          api.setMasterMute(muted).catch(() => {});
        }}
        onAppVolume={(pid, vol) => {
          setAudio((prev) =>
            prev
              ? {
                  ...prev,
                  sessions: prev.sessions.map((s) =>
                    s.pid === pid ? { ...s, volume: vol, muted: false } : s,
                  ),
                }
              : prev,
          );
          api.setAppVolume(pid, vol).catch(() => {});
        }}
        onAppMute={(pid, muted) => {
          setAudio((prev) =>
            prev
              ? {
                  ...prev,
                  sessions: prev.sessions.map((s) =>
                    s.pid === pid ? { ...s, muted } : s,
                  ),
                }
              : prev,
          );
          api.setAppMute(pid, muted).catch(() => {});
        }}
        onSelectDevice={(id) => {
          api
            .setDefaultAudioDevice(id)
            .then(() => api.getAudioState().then(setAudio))
            .catch(() => {});
        }}
        onAudioDraggingChange={(dragging) => {
          isDraggingAudioRef.current = dragging;
        }}
        onMediaCommand={(cmd) => {
          // Instant optimistic UI toggle on play_pause + double verification sync
          if (cmd === "play_pause") {
            setMedia((prev) =>
              prev ? { ...prev, isPlaying: !prev.isPlaying } : prev,
            );
          }
          api
            .mediaCommand(cmd)
            .then(() => {
              window.setTimeout(
                () => api.getMediaState().then(setMedia).catch(() => {}),
                260,
              );
              window.setTimeout(
                () => api.getMediaState().then(setMedia).catch(() => {}),
                750,
              );
            })
            .catch(() => {
              api.getMediaState().then(setMedia).catch(() => {});
            });
        }}
        onToggleRadio={(kind) => {
          api
            .toggleRadio(kind)
            .then(() => {
              setTimeout(() => {
                api.getSystemOverview().then(setSystem).catch(() => {});
                api.getNetworkState().then(setNetwork).catch(() => {});
              }, 350);
            })
            .catch(() => {});
        }}
        onBrightnessChange={throttledBrightness}
        onBrightnessDraggingChange={(dragging) => {
          isDraggingBrightnessRef.current = dragging;
        }}
        onTrayClick={(item, button, doubleClick = false, coords) => {
          api
            .clickSystrayItem(
              item.id,
              button,
              doubleClick,
              item.pid,
              item.exePath,
            )
            .then((handledNatively) => {
              if (button === "left") {
                setActivePanel(null);
              } else if (button === "right") {
                if (handledNatively) {
                  setActivePanel(null);
                } else if (coords) {
                  setContextMenu({
                    kind: "tray",
                    x: coords.x,
                    y: coords.y,
                    item,
                  });
                }
              }
            })
            .catch(() => {
              if (button === "right" && coords) {
                setContextMenu({
                  kind: "tray",
                  x: coords.x,
                  y: coords.y,
                  item,
                });
              }
            });
        }}
        onCloseTray={(item) => {
          api
            .closeSystrayItem(item.pid, item.exePath)
            .then(() =>
              setTimeout(
                () =>
                  api
                    .getSystrayItems()
                    .then(setTrayItems)
                    .catch(() => {}),
                350,
              ),
            )
            .catch(() => {});
        }}
        onRefreshTray={() => {
          api.getSystrayItems().then(setTrayItems).catch(() => {});
        }}
        onOpenNativeTray={() => {
          api.openNativeTrayOverflow().catch(() => {});
          setActivePanel(null);
        }}
        onOpenMsSettings={(uri) => {
          api.openMsSettings(uri).catch(() => {});
          setActivePanel(null);
        }}
        onPowerAction={(action) => {
          setActivePanel(null);
          api.powerAction(action).catch(() => {});
        }}
        onOpenSettingsWindow={() => {
          setActivePanel(null);
          api.openSettingsWindow().catch(() => {});
        }}
        onClose={() => setActivePanel(null)}
        onQuitBorda={() => api.quitBorda().catch(() => {})}
      />
    );
  };

  const dockFlexDir =
    config.edge === "bottom"
      ? "flex-col"
      : config.edge === "top"
        ? "flex-col-reverse"
        : config.edge === "left"
          ? "flex-row-reverse"
          : "flex-row";

  return (
    <div
      className={`relative w-full h-full flex ${canvasAlignClass}`}
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          if (
            activePanelRef.current?.type === "launcher" ||
            activePanelRef.current?.type === "clipboard"
          ) {
            restorePrevFocusRef.current = true;
          }
          setActivePanel(null);
          setContextMenu(null);
          setHoverWindow(null);
        }
      }}
    >
      {/* ── Centered Floating Overlay (Command Palette OR Clipboard History when floating / Intellihide / Fullscreen) ── */}
      <AnimatePresence
        onExitComplete={() => {
          const cur = activePanelRef.current;
          const stillFloating =
            (cur?.type === "launcher" || cur?.type === "clipboard") &&
            cur.floating;
          if (floatingCanvasHeldRef.current && !stillFloating) {
            floatingCanvasHeldRef.current = false;
            api
              .setLauncherWindowMode(false, false, false)
              .then(() => requestAnimationFrame(flushSyncRects))
              .catch(() => {});
          } else {
            syncRects();
          }
        }}
      >
        {isFloatingOverlay && activePanel && (
          <div
            className={`fixed inset-0 z-50 pointer-events-none flex justify-center ${
              activePanel.type === "clipboard"
                ? "items-center"
                : "items-start pt-[calc(50vh-30px)]"
            }`}
          >
            <motion.div
              ref={floatingLauncherRef}
              key={`floating-${activePanel.type}`}
              initial={{ opacity: 0, scale: 0.96, y: 6 }}
              animate={{
                opacity: 1,
                scale: 1,
                y: 0,
                transition: { duration: 0.24, ease: EASE_BORDA },
              }}
              exit={{
                opacity: 0,
                scale: 0.97,
                y: 4,
                transition: { duration: 0.2, ease: EASE_CLOSE },
              }}
              onAnimationComplete={syncRects}
              style={{ borderRadius: `${Math.max(16, barR)}px` }}
              className="pointer-events-auto borda-surface overflow-hidden shadow-[0_24px_64px_rgba(0,0,0,0.85)]"
            >
              {activePanel.type === "clipboard" ? (
                <ClipboardPanel
                  floating={true}
                  items={clipboardItems}
                  onPasteItem={handlePasteClipboardItem}
                  onTogglePin={(id) =>
                    api
                      .togglePinClipboardItem(id)
                      .then(setClipboardItems)
                      .catch(() => {})
                  }
                  onDeleteItem={(id) =>
                    api
                      .deleteClipboardItem(id)
                      .then(setClipboardItems)
                      .catch(() => {})
                  }
                  onClearAll={() =>
                    api
                      .clearClipboardHistory()
                      .then(setClipboardItems)
                      .catch(() => {})
                  }
                  onDismiss={handleDismissLauncher}
                />
              ) : (
                <CommandPalettePanel
                  edge={config.edge}
                  floating={true}
                  dockApps={dockApps}
                  launcherApps={launcherApps}
                  lastFocusedHwndByApp={lastFocusedHwndByApp.current}
                  onExecuteApp={handleExecuteLauncherApp}
                  onExecuteCommand={handleExecuteLauncherCommand}
                  onDismiss={handleDismissLauncher}
                />
              )}
            </motion.div>
          </div>
        )}
      </AnimatePresence>

      {/* ── Hover-Only Grouped Window List Popover ── */}
      <AnimatePresence onExitComplete={syncRects}>
        {visible && !activePanel && !contextMenu && hoveredWindowsApp && (
          <motion.div
            ref={hoverPopoverRef}
            key={`hover-win-${hoveredWindowsApp.id}`}
            initial={{
              opacity: 0,
              scale: 0.95,
              x: panelSlideOrigin.x * 0.7,
              y: panelSlideOrigin.y * 0.7,
            }}
            animate={{
              opacity: 1,
              scale: 1,
              x: 0,
              y: 0,
              transition: { duration: 0.2, ease: EASE_BORDA },
            }}
            exit={{
              opacity: 0,
              scale: 0.96,
              transition: { duration: 0.18, ease: EASE_CLOSE },
            }}
            onMouseEnter={() => clearHoverTimers()}
            onMouseLeave={() => scheduleHoverClose()}
            onAnimationComplete={syncRects}
            style={{
              ...hoverPopoverStyle,
              borderRadius: `${Math.max(14, config.cornerRadius || 16)}px`,
            }}
            className="fixed z-40 borda-surface overflow-hidden"
          >
            <WindowListPanel
              app={hoveredWindowsApp}
              onSelectWindow={(hwnd) => {
                api.focusWindow(hwnd).catch(() => {});
                clearHoverTimers();
                setHoverWindow(null);
              }}
              onCloseWindow={(hwnd) => {
                api.closeWindow(hwnd).catch(() => {});
              }}
              onLaunchNew={() => {
                api
                  .launchApp(hoveredWindowsApp.exePath, hoveredWindowsApp.args)
                  .catch(() => {});
                clearHoverTimers();
                setHoverWindow(null);
              }}
            />
          </motion.div>
        )}
      </AnimatePresence>

      {/* ── Unified Welded Notch Assembly (Dynamic single monolith when narrow pill; concave ears when wider/docked) ── */}
      <motion.div
        key={`assembly-${config.edge}-${config.mode}`}
        initial={false}
        animate={
          visible
            ? {
                x: 0,
                y: 0,
                opacity: 1,
                ...(!isDocked && !isVertical
                  ? {
                      width:
                        fuseTargetExpanded && fusedExtent
                          ? fusedExtent
                          : fusePanelAndBar
                            ? fusedRetractExtent
                            : "auto",
                    }
                  : {}),
                ...(!isDocked && isVertical
                  ? {
                      height:
                        fuseTargetExpanded && fusedExtent
                          ? fusedExtent
                          : fusePanelAndBar
                            ? fusedRetractExtent
                            : "auto",
                    }
                  : {}),
              }
            : { x: hiddenOffset.x, y: hiddenOffset.y, opacity: 0 }
        }
        transition={{
          x: visible ? TRANSITION_OPEN : TRANSITION_CLOSE,
          y: visible ? TRANSITION_OPEN : TRANSITION_CLOSE,
          opacity: visible ? TRANSITION_OPEN : TRANSITION_CLOSE,
          width: fuseTargetExpanded
            ? { duration: 0.36, ease: EASE_BORDA }
            : { duration: 0.32, ease: EASE_CLOSE },
          height: fuseTargetExpanded
            ? { duration: 0.36, ease: EASE_BORDA }
            : { duration: 0.32, ease: EASE_CLOSE },
        }}
        onAnimationComplete={syncRects}
        style={assemblyContainerStyle}
        className={`flex ${dockFlexDir} ${
          fusePanelAndBar
            ? "borda-surface overflow-hidden items-stretch"
            : isDocked
              ? isVertical
                ? "h-full items-stretch"
                : "w-full items-stretch"
              : "items-center overflow-visible"
        }`}
      >
        {/* Welded Fixed-Size Panel: true height/width retraction into the bar edge (ZERO step, ZERO ghost fade!) */}
        <AnimatePresence
          mode="wait"
          initial={false}
          onExitComplete={() => {
            setPanelExiting(false);
            const queued = pendingWeldedPanelRef.current;
            if (queued) {
              pendingWeldedPanelRef.current = null;
              requestAnimationFrame(() => setActivePanel(queued));
            } else {
              syncRects();
            }
          }}
        >
          {weldedPanel && (
            <motion.div
              ref={panelPopoverRef}
              key={`welded-panel-${weldedPanel.type}`}
              initial={{ opacity: 0 }}
              animate={{
                opacity: 1,
                transition: { duration: 0.12, ease: "easeOut" },
              }}
              exit={{
                opacity: [1, 1, 0],
                transition: {
                  duration: 0.34,
                  times: [0, 0.84, 1],
                  ease: EASE_CLOSE,
                },
              }}
              onAnimationComplete={syncRects}
              style={panelWeldedStyle}
              className={`relative overflow-visible shrink-0 ${
                barWiderThanPanel ? "z-20" : "z-10"
              } ${dockedPanelAlignClass}`}
            >
              {/* Concave inverted-radius ears aligned 0.00px flush with panel & bar border centerlines */}
              {barWiderThanPanel && config.edge === "bottom" && (
                <>
                  <motion.div
                    initial={{ scaleY: 0, opacity: 0 }}
                    animate={{
                      scaleY: 1,
                      opacity: 1,
                      transition: { duration: 0.32, ease: EASE_BORDA },
                    }}
                    exit={{
                      scaleY: 0,
                      opacity: 0,
                      transition: { duration: 0.32, ease: EASE_CLOSE },
                    }}
                    style={{ transformOrigin: "bottom" }}
                    className="pointer-events-none absolute bottom-0 right-full"
                  >
                    <InvertedCorner quadrant="br" />
                  </motion.div>
                  <motion.div
                    initial={{ scaleY: 0, opacity: 0 }}
                    animate={{
                      scaleY: 1,
                      opacity: 1,
                      transition: { duration: 0.32, ease: EASE_BORDA },
                    }}
                    exit={{
                      scaleY: 0,
                      opacity: 0,
                      transition: { duration: 0.32, ease: EASE_CLOSE },
                    }}
                    style={{ transformOrigin: "bottom" }}
                    className="pointer-events-none absolute bottom-0 left-full"
                  >
                    <InvertedCorner quadrant="bl" />
                  </motion.div>
                </>
              )}
              {barWiderThanPanel && config.edge === "top" && (
                <>
                  <motion.div
                    initial={{ scaleY: 0, opacity: 0 }}
                    animate={{
                      scaleY: 1,
                      opacity: 1,
                      transition: { duration: 0.32, ease: EASE_BORDA },
                    }}
                    exit={{
                      scaleY: 0,
                      opacity: 0,
                      transition: { duration: 0.32, ease: EASE_CLOSE },
                    }}
                    style={{ transformOrigin: "top" }}
                    className="pointer-events-none absolute top-0 right-full"
                  >
                    <InvertedCorner quadrant="tr" />
                  </motion.div>
                  <motion.div
                    initial={{ scaleY: 0, opacity: 0 }}
                    animate={{
                      scaleY: 1,
                      opacity: 1,
                      transition: { duration: 0.32, ease: EASE_BORDA },
                    }}
                    exit={{
                      scaleY: 0,
                      opacity: 0,
                      transition: { duration: 0.32, ease: EASE_CLOSE },
                    }}
                    style={{ transformOrigin: "top" }}
                    className="pointer-events-none absolute top-0 left-full"
                  >
                    <InvertedCorner quadrant="tl" />
                  </motion.div>
                </>
              )}
              {barWiderThanPanel && config.edge === "left" && (
                <>
                  <motion.div
                    initial={{ scaleX: 0, opacity: 0 }}
                    animate={{
                      scaleX: 1,
                      opacity: 1,
                      transition: { duration: 0.32, ease: EASE_BORDA },
                    }}
                    exit={{
                      scaleX: 0,
                      opacity: 0,
                      transition: { duration: 0.32, ease: EASE_CLOSE },
                    }}
                    style={{ transformOrigin: "left" }}
                    className="pointer-events-none absolute left-0 bottom-full"
                  >
                    <InvertedCorner quadrant="bl" />
                  </motion.div>
                  <motion.div
                    initial={{ scaleX: 0, opacity: 0 }}
                    animate={{
                      scaleX: 1,
                      opacity: 1,
                      transition: { duration: 0.32, ease: EASE_BORDA },
                    }}
                    exit={{
                      scaleX: 0,
                      opacity: 0,
                      transition: { duration: 0.32, ease: EASE_CLOSE },
                    }}
                    style={{ transformOrigin: "left" }}
                    className="pointer-events-none absolute left-0 top-full"
                  >
                    <InvertedCorner quadrant="tl" />
                  </motion.div>
                </>
              )}
              {barWiderThanPanel && config.edge === "right" && (
                <>
                  <motion.div
                    initial={{ scaleX: 0, opacity: 0 }}
                    animate={{
                      scaleX: 1,
                      opacity: 1,
                      transition: { duration: 0.32, ease: EASE_BORDA },
                    }}
                    exit={{
                      scaleX: 0,
                      opacity: 0,
                      transition: { duration: 0.32, ease: EASE_CLOSE },
                    }}
                    style={{ transformOrigin: "right" }}
                    className="pointer-events-none absolute right-0 bottom-full"
                  >
                    <InvertedCorner quadrant="br" />
                  </motion.div>
                  <motion.div
                    initial={{ scaleX: 0, opacity: 0 }}
                    animate={{
                      scaleX: 1,
                      opacity: 1,
                      transition: { duration: 0.32, ease: EASE_BORDA },
                    }}
                    exit={{
                      scaleX: 0,
                      opacity: 0,
                      transition: { duration: 0.32, ease: EASE_CLOSE },
                    }}
                    style={{ transformOrigin: "right" }}
                    className="pointer-events-none absolute right-0 top-full"
                  >
                    <InvertedCorner quadrant="tr" />
                  </motion.div>
                </>
              )}

              <motion.div
                initial={isVertical ? { width: 0 } : { height: 0 }}
                animate={
                  isVertical
                    ? {
                        width: "auto",
                        transition: { duration: 0.42, ease: EASE_BORDA },
                      }
                    : {
                        height: "auto",
                        transition: { duration: 0.42, ease: EASE_BORDA },
                      }
                }
                exit={
                  isVertical
                    ? {
                        width: 0,
                        transition: { duration: 0.34, ease: EASE_CLOSE },
                      }
                    : {
                        height: 0,
                        transition: { duration: 0.34, ease: EASE_CLOSE },
                      }
                }
                className="overflow-hidden rounded-[inherit]"
              >
                <motion.div
                  initial={{
                    opacity: 0,
                    x: panelSlideOrigin.x * 0.5,
                    y: panelSlideOrigin.y * 0.5,
                  }}
                  animate={{
                    opacity: 1,
                    x: 0,
                    y: 0,
                    transition: { duration: 0.26, ease: EASE_BORDA },
                  }}
                  exit={{
                    opacity: 0,
                    x: panelSlideOrigin.x * 0.35,
                    y: panelSlideOrigin.y * 0.35,
                    transition: { duration: 0.22, ease: EASE_CLOSE },
                  }}
                  className="rounded-[inherit]"
                >
                  {renderActivePanelBody()}
                </motion.div>
              </motion.div>
            </motion.div>
          )}
        </AnimatePresence>

        {/* Main Bar Surface (Pill or Full-Edge Docked; borderless when fused inside unified monolith) */}
        <div
          ref={barRef}
          style={barWeldedStyle}
          className={`relative overflow-visible shrink-0 z-10 ${
            isDocked
              ? `borda-docked-surface ${dockedSizeClass}`
              : fusePanelAndBar
                ? "bg-transparent"
                : "borda-surface"
          }`}
        >
          {mainStrip}
        </div>
      </motion.div>

      {/* ── Right-click Context Menu ── */}
      <AnimatePresence onExitComplete={syncRects}>
        {contextMenu && (
          <AppContextMenu
            menu={contextMenu}
            menuRef={contextMenuRef}
            edge={config.edge}
            isDocked={isDocked}
            onPin={(app) => {
              api.pinApp(app.name, app.exePath).then(setConfig).catch(() => {});
            }}
            onUnpin={(app) => {
              api.unpinApp(app.id).then(setConfig).catch(() => {});
            }}
            onLaunchNew={(app) => {
              api.launchApp(app.exePath, app.args).catch(() => {});
            }}
            onLaunchAdmin={(app) => {
              api.launchAppElevated(app.exePath, app.args).catch(() => {});
            }}
            onCloseAll={(app) => {
              app.windows.forEach((w) => api.closeWindow(w.hwnd).catch(() => {}));
            }}
            onOpenTrayApp={(item) => {
              setActivePanel(null);
              api
                .activateSystrayItem(item.pid, item.exePath)
                .catch(() => {});
            }}
            onOpenNativeTray={() => {
              setActivePanel(null);
              api.openNativeTrayOverflow().catch(() => {});
            }}
            onCloseTrayApp={(item) => {
              api
                .closeSystrayItem(item.pid, item.exePath)
                .then(() =>
                  window.setTimeout(
                    () =>
                      api
                        .getSystrayItems()
                        .then(setTrayItems)
                        .catch(() => {}),
                    350,
                  ),
                )
                .catch(() => {});
            }}
            onOpenSettings={() => {
              setContextMenu(null);
              api.openSettingsWindow().catch(() => {});
            }}
            onOpenTaskManager={() => {
              setContextMenu(null);
              api.openTaskManager().catch(() => {});
            }}
            onOpenWindowsSettings={() => {
              setContextMenu(null);
              api.openMsSettings("ms-settings:").catch(() => {});
            }}
            onToggleMode={() =>
              handleUpdateConfig({ mode: isDocked ? "pill" : "docked" })
            }
            onQuit={() => api.quitBorda().catch(() => {})}
            onDismiss={() => setContextMenu(null)}
          />
        )}
      </AnimatePresence>
    </div>
  );
}
