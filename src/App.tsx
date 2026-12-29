import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  Network,
  Settings,
  Volume1,
  Volume2,
  VolumeX,
  Wifi,
  WifiOff,
} from "lucide-react";
import { api } from "./api";
import { ClockButton } from "./components/ClockButton";
import { DockItem } from "./components/DockItem";
import {
  AppContextMenu,
  type ContextMenuState,
} from "./components/AppContextMenu";
import { WindowListPanel } from "./components/panels/WindowListPanel";
import { VolumePanel } from "./components/panels/VolumePanel";
import { NetworkPanel } from "./components/panels/NetworkPanel";
import { CalendarPanel } from "./components/panels/CalendarPanel";
import { TrayPanel } from "./components/panels/TrayPanel";
import { SettingsPanel } from "./components/panels/SettingsPanel";
import type {
  ActivePanel,
  AudioState,
  BordaConfig,
  DockAppGroup,
  Edge,
  NetworkState,
  RectF,
  TrayItem,
  WindowSnapshot,
} from "./types";

const DEFAULT_CONFIG: BordaConfig = {
  edge: "bottom",
  mode: "pill",
  intellihide: true,
  hideInFullscreen: true,
  hideNativeTaskbar: true,
  magnification: 0.35,
  pillScale: "compact",
  autostart: true,
  pinnedApps: [],
};

const SPRING_ELASTIC = {
  type: "spring" as const,
  stiffness: 460,
  damping: 35,
  mass: 0.72,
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

  const [audio, setAudio] = useState<AudioState | null>(null);
  const [network, setNetwork] = useState<NetworkState | null>(null);
  const [trayItems, setTrayItems] = useState<TrayItem[]>([]);
  const [calendarNow, setCalendarNow] = useState(() => new Date());

  const [mouseLocalAxis, setMouseLocalAxis] = useState<number | null>(null);
  const [draggingPinId, setDraggingPinId] = useState<string | null>(null);

  // Refs for race-free rect reporting, slider throttling, and debounced config writes
  const islandRef = useRef<HTMLDivElement | null>(null);
  const dockedPopoverRef = useRef<HTMLDivElement | null>(null);
  const contextMenuRef = useRef<HTMLDivElement | null>(null);
  const appsRowRef = useRef<HTMLDivElement | null>(null);

  const activePanelRef = useRef<ActivePanel>(null);
  const contextMenuStateRef = useRef<ContextMenuState>(null);
  const visibleRef = useRef<boolean>(true);
  const isDraggingAudioRef = useRef<boolean>(false);
  const configSaveTimerRef = useRef<number | null>(null);
  const volumeThrottleRef = useRef<number>(0);

  activePanelRef.current = activePanel;
  contextMenuStateRef.current = contextMenu;
  visibleRef.current = visible;

  const isVertical = config.edge === "left" || config.edge === "right";
  const isDocked = config.mode === "docked";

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
      try {
        const [cfg, winSnap, aud, net, tray] = await Promise.all([
          api.getConfig(),
          api.getWindowsSnapshot(),
          api.getAudioState().catch(() => null),
          api.getNetworkState().catch(() => null),
          api.getSystrayItems().catch(() => []),
        ]);
        if (!mounted) return;
        setConfig(cfg);
        setSnapshot(winSnap);
        if (aud) setAudio(aud);
        if (net) setNetwork(net);
        setTrayItems(tray);
      } catch (err) {
        console.error("Erro ao inicializar Borda:", err);
      }

      await Promise.all([
        register(api.onWindows((snap) => mounted && setSnapshot(snap))),
        register(
          api.onVisibility((vis) => {
            if (!mounted) return;
            setVisible(vis.visible);
            if (!vis.visible) {
              setActivePanel(null);
              setContextMenu(null);
            }
          }),
        ),
        register(
          api.onConfig((cfg) => {
            if (!mounted) return;
            // Don't clobber local slider drag while a debounced config write is pending
            if (configSaveTimerRef.current === null) {
              setConfig(cfg);
            }
          }),
        ),
        register(
          api.onDismiss(() => {
            if (!mounted) return;
            setActivePanel(null);
            setContextMenu(null);
          }),
        ),
      ]);
    })();

    return () => {
      mounted = false;
      unlisteners.forEach((u) => u());
      if (configSaveTimerRef.current !== null) {
        window.clearTimeout(configSaveTimerRef.current);
      }
    };
  }, []);

  // Keep unpinned app insertion order in React state (StrictMode-pure, NEVER reorders on click)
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

  // Only tick calendar clock when the calendar panel is open
  useEffect(() => {
    if (activePanel?.type !== "calendar") return;
    setCalendarNow(new Date());
    const id = window.setInterval(() => setCalendarNow(new Date()), 1000);
    return () => window.clearInterval(id);
  }, [activePanel?.type]);

  // ── Non-overlapping system polling (never double-polls or clobbers slider drag) ─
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
    const refreshNetwork = () =>
      api
        .getNetworkState()
        .then(setNetwork)
        .catch(() => {});
    const refreshTray = () =>
      api
        .getSystrayItems()
        .then(setTrayItems)
        .catch(() => {});

    if (activePanel?.type === "volume") refreshAudio();
    if (activePanel?.type === "network") refreshNetwork();
    if (activePanel?.type === "tray") refreshTray();

    const activePanelType = activePanel?.type;
    const fastId =
      activePanelType === "volume" ||
      activePanelType === "network" ||
      activePanelType === "tray"
        ? window.setInterval(() => {
            if (activePanelType === "volume") refreshAudio();
            if (activePanelType === "network") refreshNetwork();
            if (activePanelType === "tray") refreshTray();
          }, 1200)
        : null;

    const slowId = window.setInterval(() => {
      if (activePanelType !== "volume") refreshAudio();
      if (activePanelType !== "network") refreshNetwork();
    }, 5000);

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

    pushEl(islandRef.current);
    // Only include popover/context-menu rects when their state is actually OPEN
    // (prevents stale exiting AnimatePresence rects from leaving dead zones!)
    if (activePanelRef.current !== null) {
      pushEl(dockedPopoverRef.current);
    }
    if (contextMenuStateRef.current !== null) {
      pushEl(contextMenuRef.current);
    }

    const hasOpen =
      activePanelRef.current !== null || contextMenuStateRef.current !== null;
    if (rects.length > 0) {
      api.reportInteractiveRects(rects, hasOpen).catch(() => {});
    }
  }, []);

  useEffect(() => {
    if (!visible) return;
    const ro = new ResizeObserver(() => syncRects());
    if (islandRef.current) ro.observe(islandRef.current);
    if (activePanel && dockedPopoverRef.current) {
      ro.observe(dockedPopoverRef.current);
    }
    if (contextMenu && contextMenuRef.current) {
      ro.observe(contextMenuRef.current);
    }

    syncRects();
    // Time-based RAF pump (~520ms) so high-refresh monitors (144Hz/240Hz) never stop mid-spring
    const start = performance.now();
    let rafId = 0;
    const pump = () => {
      syncRects();
      if (performance.now() - start < 520) {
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
    config.edge,
    config.mode,
    config.pillScale,
    config.pinnedApps.length,
    activePanel,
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
    // Include any brand-new unpinned app on the very first render before effect commits
    for (const [id, g] of map.entries()) {
      if (!emitted.has(id)) {
        ordered.push(g);
      }
    }

    return ordered;
  }, [config.pinnedApps, snapshot.windows, unpinnedOrder]);

  const activeWindowsApp = useMemo(() => {
    if (activePanel?.type !== "windows") return null;
    return dockApps.find((a) => a.id === activePanel.appId) ?? null;
  }, [activePanel, dockApps]);

  useEffect(() => {
    if (
      activePanel?.type === "windows" &&
      (!activeWindowsApp || activeWindowsApp.windows.length === 0)
    ) {
      setActivePanel(null);
    }
  }, [activePanel, activeWindowsApp]);

  // ── Actions ────────────────────────────────────────────────────────────────
  const togglePanel = useCallback((next: ActivePanel) => {
    setContextMenu(null);
    setActivePanel((cur) => {
      if (!next || !cur) return next;
      if (cur.type !== next.type) return next;
      if (cur.type === "windows" && next.type === "windows") {
        return cur.appId === next.appId ? null : next;
      }
      return null;
    });
  }, []);

  const handleDockAppClick = useCallback(
    (app: DockAppGroup) => {
      setContextMenu(null);
      if (app.windows.length === 0) {
        api.launchApp(app.exePath, app.args).catch(() => {});
        setActivePanel(null);
      } else if (app.windows.length === 1) {
        api.focusOrToggleWindow(app.windows[0].hwnd, true).catch(() => {});
        setActivePanel(null);
      } else {
        togglePanel({ type: "windows", appId: app.id });
      }
    },
    [togglePanel],
  );

  const handleUpdateConfig = useCallback((patch: Partial<BordaConfig>) => {
    const isMagnificationOnly =
      Object.keys(patch).length === 1 && "magnification" in patch;

    setConfig((prev) => {
      const next = { ...prev, ...patch };
      if (configSaveTimerRef.current !== null) {
        window.clearTimeout(configSaveTimerRef.current);
        configSaveTimerRef.current = null;
      }
      if (isMagnificationOnly) {
        // Debounce magnification slider persistence so dragging never spams disk writes
        configSaveTimerRef.current = window.setTimeout(() => {
          configSaveTimerRef.current = null;
          api.updateConfig(next).catch(() => {});
        }, 160);
      } else {
        api
          .updateConfig(next)
          .then((saved) => setConfig(saved))
          .catch((err) => console.error("Erro ao atualizar config:", err));
      }
      return next;
    });
  }, []);

  const handleDropPinned = useCallback(
    (targetId: string) => {
      if (!draggingPinId || draggingPinId === targetId) return;
      const ids = config.pinnedApps.map((p) => p.id.toLowerCase());
      const fromIdx = ids.indexOf(draggingPinId.toLowerCase());
      const toIdx = ids.indexOf(targetId.toLowerCase());
      if (fromIdx === -1 || toIdx === -1) return;
      const reordered = [...ids];
      const [moved] = reordered.splice(fromIdx, 1);
      reordered.splice(toIdx, 0, moved);
      setDraggingPinId(null);
      api.reorderPinnedApps(reordered).then(setConfig).catch(() => {});
    },
    [draggingPinId, config.pinnedApps],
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

  const handleVolumeWheel = (e: React.WheelEvent) => {
    if (!audio || audio.devices.length === 0) return;
    e.preventDefault();
    const delta = e.deltaY < 0 ? 0.04 : -0.04;
    const next = Math.max(0, Math.min(1, audio.masterVolume + delta));
    throttledMasterVolume(next);
  };

  const handleAppsMouseMove = (e: React.MouseEvent) => {
    if (!appsRowRef.current) return;
    const rect = appsRowRef.current.getBoundingClientRect();
    setMouseLocalAxis(isVertical ? e.clientY - rect.top : e.clientX - rect.left);
  };

  // ── Icons ──────────────────────────────────────────────────────────────────
  const volPct = audio ? Math.round(audio.masterVolume * 100) : 50;
  const VolumeIcon =
    !audio || audio.devices.length === 0 || audio.masterMuted || volPct === 0
      ? VolumeX
      : volPct < 50
        ? Volume1
        : Volume2;

  const NetIcon =
    !network || !network.connected
      ? WifiOff
      : network.connectionType === "wifi"
        ? Wifi
        : Network;

  const TrayChevron =
    activePanel?.type === "tray"
      ? config.edge === "top"
        ? ChevronUp
        : config.edge === "left"
          ? ChevronLeft
          : config.edge === "right"
            ? ChevronRight
            : ChevronDown
      : config.edge === "top"
        ? ChevronDown
        : config.edge === "left"
          ? ChevronRight
          : config.edge === "right"
            ? ChevronLeft
            : ChevronUp;

  const hasAnyPanelOpen = activePanel !== null || contextMenu !== null;
  const needsAppsOverflow = dockApps.length > 14;

  // ── Expanded panel renderer ────────────────────────────────────────────────
  const renderPanelContent = () => {
    if (!activePanel) return null;
    switch (activePanel.type) {
      case "windows":
        if (!activeWindowsApp) return null;
        return (
          <WindowListPanel
            app={activeWindowsApp}
            onSelectWindow={(hwnd) => {
              api.focusWindow(hwnd).catch(() => {});
              setActivePanel(null);
            }}
            onCloseWindow={(hwnd) => {
              api.closeWindow(hwnd).catch(() => {});
            }}
            onLaunchNew={() => {
              api
                .launchApp(activeWindowsApp.exePath, activeWindowsApp.args)
                .catch(() => {});
              setActivePanel(null);
            }}
          />
        );
      case "volume":
        return (
          <VolumePanel
            audio={audio}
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
            onDraggingChange={(dragging) => {
              isDraggingAudioRef.current = dragging;
            }}
          />
        );
      case "network":
        return (
          <NetworkPanel
            network={network}
            onOpenSettings={() => {
              api.openNetworkSettings().catch(() => {});
              setActivePanel(null);
            }}
          />
        );
      case "calendar":
        return <CalendarPanel now={calendarNow} />;
      case "tray":
        return (
          <TrayPanel
            items={trayItems}
            onActivate={(item) => {
              api.activateSystrayItem(item.pid, item.exePath).catch(() => {});
              setActivePanel(null);
            }}
            onClose={(item) => {
              api
                .closeSystrayItem(item.pid, item.exePath)
                .then(() =>
                  setTimeout(
                    () =>
                      api.getSystrayItems().then(setTrayItems).catch(() => {}),
                    350,
                  ),
                )
                .catch(() => {});
            }}
            onRefresh={() => {
              api.getSystrayItems().then(setTrayItems).catch(() => {});
            }}
            onOpenNativeOverflow={() => {
              api.openNativeTrayOverflow().catch(() => {});
              setActivePanel(null);
            }}
          />
        );
      case "settings":
        return (
          <SettingsPanel
            config={config}
            onUpdate={handleUpdateConfig}
            onQuit={() => api.quitBorda().catch(() => {})}
          />
        );
    }
  };

  // ── Main strip ─────────────────────────────────────────────────────────────
  const mainStrip = (
    <div
      onContextMenu={(e) => {
        e.preventDefault();
        setActivePanel(null);
        setContextMenu({ kind: "bar", x: e.clientX, y: e.clientY });
      }}
      className={`flex items-center ${isVertical ? "flex-col" : "flex-row"} ${
        isDocked
          ? isVertical
            ? "h-full w-full justify-between py-2 px-1"
            : "w-full h-full justify-between px-2.5"
          : isVertical
            ? "py-2 px-1.5 gap-1"
            : "px-2 py-1.5 gap-1"
      }`}
    >
      {/* Apps row — overflow visible by default (zero clipping & zero scrollbars); hidden-scrollbar fallback only at 15+ apps */}
      <div
        ref={appsRowRef}
        onMouseMove={handleAppsMouseMove}
        onMouseLeave={() => setMouseLocalAxis(null)}
        className={`relative flex items-center ${
          isVertical ? "flex-col gap-1" : "flex-row gap-1"
        } ${
          needsAppsOverflow
            ? isVertical
              ? "max-h-[calc(100vh-220px)] overflow-y-auto borda-no-scrollbar"
              : "max-w-[calc(100vw-240px)] overflow-x-auto borda-no-scrollbar"
            : ""
        }`}
      >
        {dockApps.map((app) => (
          <DockItem
            key={app.id}
            app={app}
            edge={config.edge}
            scaleMode={config.pillScale}
            magnification={config.magnification}
            mouseLocalAxis={mouseLocalAxis}
            isSelectedForPanel={
              activePanel?.type === "windows" && activePanel.appId === app.id
            }
            hasAnyPanelOpen={hasAnyPanelOpen}
            onClick={() => handleDockAppClick(app)}
            onMiddleClick={() =>
              api.launchApp(app.exePath, app.args).catch(() => {})
            }
            onContextMenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              setActivePanel(null);
              setContextMenu({ kind: "app", x: e.clientX, y: e.clientY, app });
            }}
            onDragStartApp={(id) => setDraggingPinId(id)}
            onDragEndApp={() => setDraggingPinId(null)}
            onDropOnApp={handleDropPinned}
          />
        ))}
      </div>

      {!isDocked && (
        <div
          className={`shrink-0 bg-white/[0.12] ${
            isVertical ? "w-5 h-px my-0.5" : "h-5 w-px mx-1"
          }`}
        />
      )}

      {/* System modules */}
      <div
        className={`flex items-center shrink-0 ${
          isVertical ? "flex-col gap-1" : "flex-row gap-0.5"
        }`}
      >
        <motion.button
          whileTap={{ scale: 0.9 }}
          type="button"
          aria-label="Ícones ocultos"
          onClick={() => togglePanel({ type: "tray" })}
          className={`relative flex items-center justify-center w-7 h-7 rounded-lg transition-colors cursor-pointer ${
            activePanel?.type === "tray"
              ? "bg-white/[0.15] text-white"
              : "text-zinc-400 hover:text-white hover:bg-white/[0.08]"
          }`}
        >
          <TrayChevron className="w-3.5 h-3.5" />
          {trayItems.length > 0 && (
            <span className="absolute top-1 right-1 w-1 h-1 rounded-full bg-zinc-400" />
          )}
        </motion.button>

        <motion.button
          whileTap={{ scale: 0.9 }}
          type="button"
          aria-label="Rede"
          onClick={() => togglePanel({ type: "network" })}
          className={`flex items-center justify-center w-7 h-7 rounded-lg transition-colors cursor-pointer ${
            activePanel?.type === "network"
              ? "bg-white/[0.15] text-white"
              : network?.connected
                ? "text-zinc-300 hover:text-white hover:bg-white/[0.08]"
                : "text-red-400 hover:bg-red-500/15"
          }`}
        >
          <NetIcon className="w-3.5 h-3.5" />
        </motion.button>

        <motion.button
          whileTap={{ scale: 0.9 }}
          type="button"
          aria-label="Volume"
          onClick={() => togglePanel({ type: "volume" })}
          onWheel={handleVolumeWheel}
          className={`flex items-center justify-center w-7 h-7 rounded-lg transition-colors cursor-pointer ${
            activePanel?.type === "volume"
              ? "bg-white/[0.15] text-white"
              : audio?.masterMuted
                ? "text-red-400 hover:bg-red-500/15"
                : "text-zinc-300 hover:text-white hover:bg-white/[0.08]"
          }`}
        >
          <VolumeIcon className="w-3.5 h-3.5" />
        </motion.button>

        <ClockButton
          isVertical={isVertical}
          isActive={activePanel?.type === "calendar"}
          onClick={() => togglePanel({ type: "calendar" })}
        />

        <motion.button
          whileTap={{ scale: 0.9 }}
          type="button"
          aria-label="Configurações"
          onClick={() => togglePanel({ type: "settings" })}
          className={`flex items-center justify-center w-6 h-7 rounded-lg transition-colors cursor-pointer ${
            activePanel?.type === "settings"
              ? "bg-white/[0.15] text-white"
              : "text-zinc-500 hover:text-zinc-200 hover:bg-white/[0.08]"
          }`}
        >
          <Settings className="w-3 h-3" />
        </motion.button>
      </div>
    </div>
  );

  // ── Alignment & geometry classes ───────────────────────────────────────────
  const canvasAlignClass =
    config.edge === "bottom"
      ? "items-end justify-center"
      : config.edge === "top"
        ? "items-start justify-center"
        : config.edge === "left"
          ? "items-center justify-start"
          : "items-center justify-end";

  const pillMarginClass =
    config.edge === "bottom"
      ? "mb-2.5"
      : config.edge === "top"
        ? "mt-2.5"
        : config.edge === "left"
          ? "ml-2.5"
          : "mr-2.5";

  const pillFlexDir =
    config.edge === "bottom"
      ? "flex-col"
      : config.edge === "top"
        ? "flex-col-reverse"
        : config.edge === "left"
          ? "flex-row-reverse"
          : "flex-row";

  const dockedBorderClass =
    config.edge === "bottom"
      ? "border-t w-full h-[46px]"
      : config.edge === "top"
        ? "border-b w-full h-[46px]"
        : config.edge === "left"
          ? "border-r h-full w-[50px]"
          : "border-l h-full w-[50px]";

  const dockedPopoverAlign = (() => {
    const isWindowPanel = activePanel?.type === "windows";
    if (config.edge === "bottom") {
      return isWindowPanel ? "bottom-[54px] left-3" : "bottom-[54px] right-3";
    }
    if (config.edge === "top") {
      return isWindowPanel ? "top-[54px] left-3" : "top-[54px] right-3";
    }
    if (config.edge === "left") {
      return isWindowPanel ? "left-[58px] top-3" : "left-[58px] bottom-3";
    }
    return isWindowPanel ? "right-[58px] top-3" : "right-[58px] bottom-3";
  })();

  const hiddenOffset = getHiddenOffset(config.edge);

  return (
    <div
      className={`relative w-full h-full flex ${canvasAlignClass}`}
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          setActivePanel(null);
          setContextMenu(null);
        }
      }}
    >
      {/* ── PILL MODE ── */}
      {!isDocked && (
        <motion.div
          initial={false}
          animate={
            visible
              ? { x: 0, y: 0, opacity: 1 }
              : { x: hiddenOffset.x, y: hiddenOffset.y, opacity: 0 }
          }
          transition={SPRING_ELASTIC}
          onAnimationComplete={syncRects}
          className={pillMarginClass}
        >
          <motion.div
            ref={islandRef}
            layout
            transition={SPRING_ELASTIC}
            onLayoutAnimationComplete={syncRects}
            className={`borda-surface flex ${pillFlexDir} items-center ${
              activePanel ? "rounded-[22px] overflow-hidden" : "rounded-[18px]"
            }`}
          >
            <AnimatePresence
              mode="popLayout"
              initial={false}
              onExitComplete={syncRects}
            >
              {activePanel && (
                <motion.div
                  key={
                    activePanel.type === "windows"
                      ? `win-${activePanel.appId}`
                      : activePanel.type
                  }
                  initial={{ opacity: 0, scale: 0.95 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.95 }}
                  transition={SPRING_ELASTIC}
                  className={`w-full flex justify-center ${
                    config.edge === "bottom"
                      ? "border-b border-white/[0.08]"
                      : config.edge === "top"
                        ? "border-t border-white/[0.08]"
                        : config.edge === "left"
                          ? "border-l border-white/[0.08]"
                          : "border-r border-white/[0.08]"
                  }`}
                >
                  {renderPanelContent()}
                </motion.div>
              )}
            </AnimatePresence>

            <div className="shrink-0">{mainStrip}</div>
          </motion.div>
        </motion.div>
      )}

      {/* ── DOCKED MODE ── */}
      {isDocked && (
        <>
          <AnimatePresence mode="wait" onExitComplete={syncRects}>
            {visible && activePanel && (
              <motion.div
                ref={dockedPopoverRef}
                key={
                  activePanel.type === "windows"
                    ? `dock-win-${activePanel.appId}`
                    : `dock-${activePanel.type}`
                }
                initial={{
                  opacity: 0,
                  scale: 0.93,
                  y:
                    config.edge === "top"
                      ? -10
                      : config.edge === "bottom"
                        ? 10
                        : 0,
                  x:
                    config.edge === "left"
                      ? -10
                      : config.edge === "right"
                        ? 10
                        : 0,
                }}
                animate={{ opacity: 1, scale: 1, x: 0, y: 0 }}
                exit={{
                  opacity: 0,
                  scale: 0.93,
                  y:
                    config.edge === "top"
                      ? -8
                      : config.edge === "bottom"
                        ? 8
                        : 0,
                  x:
                    config.edge === "left"
                      ? -8
                      : config.edge === "right"
                        ? 8
                        : 0,
                }}
                transition={SPRING_ELASTIC}
                onAnimationComplete={syncRects}
                className={`fixed z-40 ${dockedPopoverAlign} borda-surface rounded-[18px] overflow-hidden`}
              >
                {renderPanelContent()}
              </motion.div>
            )}
          </AnimatePresence>

          <motion.div
            ref={islandRef}
            initial={false}
            animate={
              visible
                ? { x: 0, y: 0, opacity: 1 }
                : { x: hiddenOffset.x, y: hiddenOffset.y, opacity: 0 }
            }
            transition={SPRING_ELASTIC}
            onAnimationComplete={syncRects}
            className={`borda-docked-surface ${dockedBorderClass}`}
          >
            {mainStrip}
          </motion.div>
        </>
      )}

      {/* ── Right-click Context Menu (always positioned away from bar) ── */}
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
            onOpenSettings={() => setActivePanel({ type: "settings" })}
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
