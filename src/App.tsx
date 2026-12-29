import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { List } from "@phosphor-icons/react";
import { api } from "./api";
import { applyThemeCssVars } from "./theme";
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
import {
  DEFAULT_CONFIG,
  type ActivePanel,
  type AudioState,
  type BordaConfig,
  type DockAppGroup,
  type Edge,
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
  const [calendarNow, setCalendarNow] = useState(() => new Date());

  const [mouseLocalAxis, setMouseLocalAxis] = useState<number | null>(null);
  const [draggingAppId, setDraggingAppId] = useState<string | null>(null);
  const [barExtent, setBarExtent] = useState<number>(0);
  const [panelExtent, setPanelExtent] = useState<number>(344);
  const [panelExiting, setPanelExiting] = useState<boolean>(false);

  // Inertial mouse axis smoothing for silky wave magnification
  const targetMouseAxisRef = useRef<number | null>(null);
  const smoothMouseAxisRef = useRef<number | null>(null);
  const mouseRafRef = useRef<number | null>(null);

  // Refs for race-free rect reporting, focus history, hover bridge, and slider throttling
  const barRef = useRef<HTMLDivElement | null>(null);
  const panelPopoverRef = useRef<HTMLDivElement | null>(null);
  const hoverPopoverRef = useRef<HTMLDivElement | null>(null);
  const contextMenuRef = useRef<HTMLDivElement | null>(null);
  const appsRowRef = useRef<HTMLDivElement | null>(null);

  const activePanelRef = useRef<ActivePanel>(null);
  const contextMenuStateRef = useRef<ContextMenuState>(null);
  const hoverWindowRef = useRef<HoverWindowState | null>(null);
  const visibleRef = useRef<boolean>(true);
  const dockAppsRef = useRef<DockAppGroup[]>([]);
  const handleDockAppClickRef = useRef<(app: DockAppGroup) => void>(() => {});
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

  const isVertical = config.edge === "left" || config.edge === "right";
  const isDocked = config.mode === "docked";

  // Apply live Noctalia theme CSS variables whenever config updates
  useEffect(() => {
    applyThemeCssVars(config);
  }, [config]);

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
              setActivePanel(null);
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
          api.onHotkey((payload) => {
            if (!mounted) return;
            if (payload.action === "toggle-control-center") {
              setVisible(true);
              setHoverWindow(null);
              setContextMenu(null);
              setActivePanel((cur) =>
                cur?.type === "control-center"
                  ? null
                  : { type: "control-center" },
              );
            } else if (payload.action === "toggle-notifications") {
              setVisible(true);
              setHoverWindow(null);
              setContextMenu(null);
              setActivePanel((cur) =>
                cur?.type === "calendar" ? null : { type: "calendar" },
              );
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
      if (!calOpen) {
        refreshNotifications();
      }
    }, 6000);

    return () => {
      if (fastId !== null) window.clearInterval(fastId);
      window.clearInterval(slowId);
    };
  }, [activePanel?.type]);

  // ── Pixel-accurate interactive rect sync (zero ghost dead zones!) ──────────
  const syncRects = useCallback(() => {
    if (!visibleRef.current) return;
    const rects: RectF[] = [];
    const pushEl = (el: HTMLElement | null) => {
      if (!el) return;
      const r = el.getBoundingClientRect();
      if (r.width > 1 && r.height > 1) {
        rects.push({ x: r.left, y: r.top, width: r.width, height: r.height });
      }
    };

    pushEl(barRef.current);
    if (activePanelRef.current !== null) {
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

  useEffect(() => {
    if (!visible) return;
    const measureExtents = () => {
      if (barRef.current) {
        const nextBar = isVertical
          ? barRef.current.offsetHeight
          : barRef.current.offsetWidth;
        if (nextBar > 0) {
          setBarExtent((prev) => (Math.abs(prev - nextBar) > 1 ? nextBar : prev));
        }
      }
      if (panelPopoverRef.current) {
        const nextPanel = isVertical
          ? panelPopoverRef.current.offsetHeight
          : panelPopoverRef.current.offsetWidth;
        if (nextPanel > 0) {
          setPanelExtent((prev) =>
            Math.abs(prev - nextPanel) > 1 ? nextPanel : prev,
          );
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
    if (hoverWindow && hoverPopoverRef.current) {
      ro.observe(hoverPopoverRef.current);
    }
    if (contextMenu && contextMenuRef.current) {
      ro.observe(contextMenuRef.current);
    }

    measureExtents();
    syncRects();
    const start = performance.now();
    let rafId = 0;
    const pump = () => {
      measureExtents();
      syncRects();
      if (performance.now() - start < 820) {
        rafId = requestAnimationFrame(pump);
      }
    };
    rafId = requestAnimationFrame(pump);

    return () => {
      ro.disconnect();
      cancelAnimationFrame(rafId);
    };
  }, [
    syncRects,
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
        ? 60
        : Math.max(80, config.hoverPreviewDelayMs || 220);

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
      setActivePanel((cur) => {
        if (!next || !cur) return next;
        return cur.type === next.type ? null : next;
      });
    },
    [clearHoverTimers],
  );

  // Clicking ANY running app ALWAYS brings it directly to foreground (even if grouped!)
  const handleDockAppClick = useCallback(
    (app: DockAppGroup) => {
      clearHoverTimers();
      setHoverWindow(null);
      setContextMenu(null);
      setActivePanel(null);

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

      // 2+ grouped windows: bring to foreground immediately (restore last focused or cycle if already active)
      const activeIdx = app.windows.findIndex(
        (w) => w.isActive && !w.isMinimized,
      );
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

  const draggingApp = dockApps.find((a) => a.id === draggingAppId);

  // Pinned order is persisted in config; open unpinned apps keep a session-only order
  const handleDropOnApp = (targetId: string) => {
    if (!draggingApp || draggingApp.id === targetId) return;
    const ids = draggingApp.isPinned
      ? config.pinnedApps.map((p) => p.id.toLowerCase())
      : [...unpinnedOrder];
    const fromIdx = ids.indexOf(draggingApp.id);
    const toIdx = ids.indexOf(targetId);
    if (fromIdx === -1 || toIdx === -1) return;
    ids.splice(toIdx, 0, ...ids.splice(fromIdx, 1));
    if (draggingApp.isPinned) {
      api
        .reorderPinnedApps(ids)
        .then(setConfig)
        .catch((err) => console.error("Erro ao reordenar apps:", err));
    } else {
      setUnpinnedOrder(ids);
    }
  };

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
        if (Math.abs(delta) < 0.35) {
          smoothMouseAxisRef.current = target;
          setMouseLocalAxis(target);
          mouseRafRef.current = null;
          return;
        }
        const next = current + delta * 0.24;
        smoothMouseAxisRef.current = next;
        setMouseLocalAxis(next);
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

  const controlCenterTrigger = (
    <motion.button
      whileTap={{ scale: 0.92 }}
      type="button"
      aria-label="Abrir Central de Controle"
      onClick={() => togglePanel({ type: "control-center" })}
      className={`relative flex items-center justify-center rounded-xl transition-colors cursor-pointer shrink-0 ${
        isVertical ? "w-9 h-9" : "w-9 h-8"
      } ${
        activePanel?.type === "control-center"
          ? "text-white"
          : "text-zinc-400 hover:text-white"
      }`}
    >
      <List size={18} weight="bold" />
      {(audio?.masterMuted || (network && !network.connected)) && (
        <span className="absolute top-1.5 right-1.5 w-1.5 h-1.5 rounded-full bg-red-400" />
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
      className={`flex items-center ${isVertical ? "flex-col" : "flex-row"} ${
        isDocked
          ? isVertical
            ? "h-full w-full justify-between py-2.5 px-1.5 gap-2"
            : "w-full h-full justify-between px-3 gap-2"
          : isVertical
            ? "py-2 px-1.5 gap-2"
            : "px-2 py-1.5 gap-2"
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
              suppressTooltip={suppressTooltip}
              onClick={() => handleDockAppClick(app)}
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
              acceptDrop={draggingApp?.isPinned === app.isPinned}
              onDragStartApp={(id) => {
                clearHoverTimers();
                setHoverWindow(null);
                setDraggingAppId(id);
              }}
              onDragEndApp={() => {
                setDraggingAppId(null);
                handleAppsMouseLeave();
              }}
              onDropOnApp={handleDropOnApp}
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

  // Hover Window List positioning (anchored directly to hovered icon)
  const hoverPopoverStyle = useMemo<React.CSSProperties>(() => {
    if (!hoverWindow) return {};
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const popW = 300;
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
  }, [hoverWindow, config.edge, config.floatingMargin, isDocked]);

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

  // ── Welded Notch Pixel geometry (fixed 344px panel + concave inverted border-radius!) ─
  const effectivePanelExtent =
    panelExtent > 0 ? panelExtent : isVertical ? 360 : 344;
  const barWiderThanPanel =
    isDocked || barExtent > effectivePanelExtent + 28;
  const panelWiderThanBar =
    !isDocked && barExtent > 0 && effectivePanelExtent > barExtent + 28;
  const weldedSameExtent =
    !isDocked && activePanel !== null && !barWiderThanPanel && !panelWiderThanBar;

  const isStartPanel =
    (activePanel?.type === "calendar" && !config.swapBarEnds) ||
    (activePanel?.type === "control-center" && config.swapBarEnds);

  const outerR = Math.max(18, (config.cornerRadius || 16) + 2);
  const barR = isDocked ? 0 : config.cornerRadius || 16;

  // Panel welded border-radius & overlap into bar
  const panelWeldedStyle: React.CSSProperties = (() => {
    const baseBg: React.CSSProperties = {
      background:
        "rgba(var(--borda-surface-rgb), var(--borda-surface-opacity))",
      borderColor: "var(--borda-border)",
      borderStyle: "solid",
    };

    if (panelWiderThanBar) {
      // Panel is wider than the narrow pill below it: full rounded card on top
      return {
        ...baseBg,
        borderWidth: "1px",
        borderRadius: `${outerR}px`,
      };
    }

    // Bar is wider (Docked or wide Pill) OR same width: panel welds flush into bar edge (0 seam!)
    if (config.edge === "bottom") {
      return {
        ...baseBg,
        borderTopWidth: "1px",
        borderLeftWidth: "1px",
        borderRightWidth: "1px",
        borderBottomWidth: "0px",
        borderRadius: `${outerR}px ${outerR}px 0 0`,
        marginBottom: "-1px",
        minWidth: weldedSameExtent ? `${barExtent}px` : undefined,
      };
    }
    if (config.edge === "top") {
      return {
        ...baseBg,
        borderBottomWidth: "1px",
        borderLeftWidth: "1px",
        borderRightWidth: "1px",
        borderTopWidth: "0px",
        borderRadius: `0 0 ${outerR}px ${outerR}px`,
        marginTop: "-1px",
        minWidth: weldedSameExtent ? `${barExtent}px` : undefined,
      };
    }
    if (config.edge === "left") {
      return {
        ...baseBg,
        borderTopWidth: "1px",
        borderRightWidth: "1px",
        borderBottomWidth: "1px",
        borderLeftWidth: "0px",
        borderRadius: `0 ${outerR}px ${outerR}px 0`,
        marginLeft: "-1px",
        minHeight: weldedSameExtent ? `${barExtent}px` : undefined,
      };
    }
    return {
      ...baseBg,
      borderTopWidth: "1px",
      borderLeftWidth: "1px",
      borderBottomWidth: "1px",
      borderRightWidth: "0px",
      borderRadius: `${outerR}px 0 0 ${outerR}px`,
      marginRight: "-1px",
      minHeight: weldedSameExtent ? `${barExtent}px` : undefined,
    };
  })();

  // Track welded state through exit animation so bar corners never snap early
  useEffect(() => {
    if (activePanel !== null) {
      setPanelExiting(true);
    }
  }, [activePanel]);

  const panelWeldedVisual = activePanel !== null || panelExiting;

  // Bar welded border-radius & overlap when a wider panel sits above/beside a narrow pill
  const barWeldedStyle: React.CSSProperties = (() => {
    if (isDocked || !panelWeldedVisual) {
      return { borderRadius: isDocked ? 0 : `${barR}px` };
    }
    if (barWiderThanPanel) {
      return { borderRadius: `${barR}px` };
    }
    // Panel is wider OR same width: weld bar flush into the panel with 0 seam
    if (config.edge === "bottom") {
      return {
        borderRadius: `0 0 ${barR}px ${barR}px`,
        borderTopWidth: "0px",
        marginTop: panelWiderThanBar ? "-1px" : undefined,
      };
    }
    if (config.edge === "top") {
      return {
        borderRadius: `${barR}px ${barR}px 0 0`,
        borderBottomWidth: "0px",
        marginBottom: panelWiderThanBar ? "-1px" : undefined,
      };
    }
    if (config.edge === "left") {
      return {
        borderRadius: `${barR}px 0 0 ${barR}px`,
        borderRightWidth: "0px",
        marginRight: panelWiderThanBar ? "-1px" : undefined,
      };
    }
    return {
      borderRadius: `0 ${barR}px ${barR}px 0`,
      borderLeftWidth: "0px",
      marginLeft: panelWiderThanBar ? "-1px" : undefined,
    };
  })();

  const dockedPanelAlignClass = !isDocked
    ? ""
    : isVertical
      ? isStartPanel
        ? "self-start mt-5"
        : "self-end mb-5"
      : isStartPanel
        ? "self-start ml-5"
        : "self-end mr-5";

  // ── Render active panel content ────────────────────────────────────────────
  const renderActivePanelBody = () => {
    if (!activePanel) return null;
    if (activePanel.type === "calendar") {
      return (
        <CalendarPanel
          now={calendarNow}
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
          api
            .mediaCommand(cmd)
            .then(() =>
              setTimeout(
                () => api.getMediaState().then(setMedia).catch(() => {}),
                180,
              ),
            )
            .catch(() => {});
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
        onTrayClick={(item, button, doubleClick = false) => {
          api
            .clickSystrayItem(
              item.id,
              button,
              doubleClick,
              item.pid,
              item.exePath,
            )
            .catch(() => {});
          if (button === "left") {
            setActivePanel(null);
          }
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
          setActivePanel(null);
          setContextMenu(null);
          setHoverWindow(null);
        }
      }}
    >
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

      {/* ── Unified Welded Notch Assembly (Fixed-size Panel + Concave Inverted Corners + Bar) ── */}
      <motion.div
        key={`assembly-${config.edge}-${config.mode}`}
        initial={false}
        animate={
          visible
            ? { x: 0, y: 0, opacity: 1 }
            : { x: hiddenOffset.x, y: hiddenOffset.y, opacity: 0 }
        }
        transition={visible ? TRANSITION_OPEN : TRANSITION_CLOSE}
        onAnimationComplete={syncRects}
        style={pillMarginStyle}
        className={`flex ${dockFlexDir} ${
          isDocked
            ? isVertical
              ? "h-full items-stretch"
              : "w-full items-stretch"
            : "items-center"
        }`}
      >
        {/* Welded Fixed-Size Panel: true height/width retraction into the bar edge (ZERO step, ZERO ghost fade!) */}
        <AnimatePresence
          mode="wait"
          initial={false}
          onExitComplete={() => {
            setPanelExiting(false);
            syncRects();
          }}
        >
          {activePanel && (
            <motion.div
              ref={panelPopoverRef}
              key={`welded-panel-${activePanel.type}`}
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
                className="overflow-hidden"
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
                >
                  {renderActivePanelBody()}
                </motion.div>
              </motion.div>
            </motion.div>
          )}
        </AnimatePresence>

        {/* Main Bar Surface (Pill or Full-Edge Docked) */}
        <div
          ref={barRef}
          style={barWeldedStyle}
          className={`relative overflow-visible shrink-0 ${
            panelWiderThanBar ? "z-20" : "z-10"
          } ${
            isDocked
              ? `borda-docked-surface ${dockedSizeClass}`
              : "borda-surface"
          }`}
        >
          {/* Concave inverted-radius ears when the fixed 344px panel is wider than a short pill */}
          {panelWeldedVisual && panelWiderThanBar && config.edge === "bottom" && (
            <>
              <InvertedCorner
                quadrant="tr"
                className="absolute top-0 right-full"
              />
              <InvertedCorner
                quadrant="tl"
                className="absolute top-0 left-full"
              />
            </>
          )}
          {panelWeldedVisual && panelWiderThanBar && config.edge === "top" && (
            <>
              <InvertedCorner
                quadrant="br"
                className="absolute bottom-0 right-full"
              />
              <InvertedCorner
                quadrant="bl"
                className="absolute bottom-0 left-full"
              />
            </>
          )}
          {panelWeldedVisual && panelWiderThanBar && config.edge === "left" && (
            <>
              <InvertedCorner
                quadrant="br"
                className="absolute right-0 bottom-full"
              />
              <InvertedCorner
                quadrant="tr"
                className="absolute right-0 top-full"
              />
            </>
          )}
          {panelWeldedVisual && panelWiderThanBar && config.edge === "right" && (
            <>
              <InvertedCorner
                quadrant="bl"
                className="absolute left-0 bottom-full"
              />
              <InvertedCorner
                quadrant="tl"
                className="absolute left-0 top-full"
              />
            </>
          )}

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
            onCloseAll={(app) => {
              app.windows.forEach((w) => api.closeWindow(w.hwnd).catch(() => {}));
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
