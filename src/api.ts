import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AudioState,
  BordaConfig,
  NetworkState,
  RectF,
  TrayItem,
  VisibilityPayload,
  WindowSnapshot,
} from "./types";

export const api = {
  // Config
  getConfig: () => invoke<BordaConfig>("get_config"),
  updateConfig: (newConfig: BordaConfig) =>
    invoke<BordaConfig>("update_config", { newConfig }),
  pinApp: (name: string, exePath: string) =>
    invoke<BordaConfig>("pin_app", { name, exePath }),
  unpinApp: (id: string) => invoke<BordaConfig>("unpin_app", { id }),
  reorderPinnedApps: (orderedIds: string[]) =>
    invoke<BordaConfig>("reorder_pinned_apps", { orderedIds }),

  // Layout & Hit-testing (atomic rects + panel open state)
  reportInteractiveRects: (rects: RectF[], hasOpenPanel: boolean) =>
    invoke<void>("report_interactive_rects", { rects, hasOpenPanel }),

  // Windows
  getWindowsSnapshot: () => invoke<WindowSnapshot>("get_windows_snapshot"),
  focusOrToggleWindow: (hwnd: number, allowMinimize: boolean) =>
    invoke<void>("focus_or_toggle_window", { hwnd, allowMinimize }),
  focusWindow: (hwnd: number) => invoke<void>("focus_window", { hwnd }),
  closeWindow: (hwnd: number) => invoke<void>("close_window", { hwnd }),
  launchApp: (exePath: string, args?: string | null) =>
    invoke<void>("launch_app", { exePath, args: args ?? null }),

  // Audio
  getAudioState: () => invoke<AudioState>("get_audio_state"),
  setMasterVolume: (volume: number) =>
    invoke<void>("set_master_volume", { volume }),
  setMasterMute: (muted: boolean) => invoke<void>("set_master_mute", { muted }),
  setAppVolume: (pid: number, volume: number) =>
    invoke<void>("set_app_volume", { pid, volume }),
  setAppMute: (pid: number, muted: boolean) =>
    invoke<void>("set_app_mute", { pid, muted }),
  setDefaultAudioDevice: (deviceId: string) =>
    invoke<void>("set_default_audio_device", { deviceId }),

  // Network
  getNetworkState: () => invoke<NetworkState>("get_network_state"),
  openNetworkSettings: () => invoke<void>("open_network_settings"),

  // System Tray
  getSystrayItems: () => invoke<TrayItem[]>("get_systray_items"),
  activateSystrayItem: (pid: number, exePath: string) =>
    invoke<void>("activate_systray_item", { pid, exePath }),
  closeSystrayItem: (pid: number, exePath: string) =>
    invoke<void>("close_systray_item", { pid, exePath }),
  openNativeTrayOverflow: () => invoke<void>("open_native_tray_overflow"),

  // Lifecycle
  quitBorda: () => invoke<void>("quit_borda"),

  // Events
  onWindows: (cb: (snap: WindowSnapshot) => void): Promise<UnlistenFn> =>
    listen<WindowSnapshot>("borda://windows", (e) => cb(e.payload)),
  onVisibility: (cb: (vis: VisibilityPayload) => void): Promise<UnlistenFn> =>
    listen<VisibilityPayload>("borda://visibility", (e) => cb(e.payload)),
  onConfig: (cb: (cfg: BordaConfig) => void): Promise<UnlistenFn> =>
    listen<BordaConfig>("borda://config", (e) => cb(e.payload)),
  onDismiss: (cb: () => void): Promise<UnlistenFn> =>
    listen<void>("borda://dismiss", () => cb()),
};
