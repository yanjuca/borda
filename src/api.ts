import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AudioState,
  BordaConfig,
  ClipboardItem,
  HotkeyPayload,
  LauncherApp,
  MediaState,
  NetworkState,
  NotificationsState,
  RectF,
  SystemOverview,
  TrayItem,
  VisibilityPayload,
  WifiNetwork,
  WindowSnapshot,
} from "./types";

export const api = {
  // Config
  getConfig: () => invoke<BordaConfig>("get_config"),
  getConfigPath: () => invoke<string>("get_config_path_str"),
  resetConfig: () => invoke<BordaConfig>("reset_config"),
  updateConfig: (newConfig: BordaConfig) =>
    invoke<BordaConfig>("update_config", { newConfig }),
  pinApp: (name: string, exePath: string) =>
    invoke<BordaConfig>("pin_app", { name, exePath }),
  unpinApp: (id: string) => invoke<BordaConfig>("unpin_app", { id }),
  reorderPinnedApps: (orderedIds: string[]) =>
    invoke<BordaConfig>("reorder_pinned_apps", { orderedIds }),

  // Dedicated Settings GUI Window
  openSettingsWindow: () => invoke<void>("open_settings_window"),

  // Layout & Hit-testing (atomic rects + panel open state)
  reportInteractiveRects: (rects: RectF[], hasOpenPanel: boolean) =>
    invoke<void>("report_interactive_rects", { rects, hasOpenPanel }),

  // Command Palette (Launcher)
  getLauncherItems: (forceRefresh = false) =>
    invoke<LauncherApp[]>("get_launcher_items", { forceRefresh }),
  getLauncherIcon: (exePath: string) =>
    invoke<string | null>("get_launcher_icon", { exePath }),
  recordAppUsage: (appId: string) =>
    invoke<void>("record_app_usage", { appId }),

  // Clipboard History (Win + V)
  getClipboardHistory: () => invoke<ClipboardItem[]>("get_clipboard_history"),
  pasteClipboardItem: (id: string, autoPaste: boolean) =>
    invoke<void>("paste_clipboard_item", { id, autoPaste }),
  togglePinClipboardItem: (id: string) =>
    invoke<ClipboardItem[]>("toggle_pin_clipboard_item", { id }),
  deleteClipboardItem: (id: string) =>
    invoke<ClipboardItem[]>("delete_clipboard_item", { id }),
  clearClipboardHistory: () =>
    invoke<ClipboardItem[]>("clear_clipboard_history"),
  setLauncherWindowMode: (
    focusable: boolean,
    floatingOverlay: boolean,
    restorePrevFocus = false,
  ) =>
    invoke<void>("set_launcher_window_mode", {
      focusable,
      floatingOverlay,
      restorePrevFocus,
    }),

  // Windows
  getWindowsSnapshot: () => invoke<WindowSnapshot>("get_windows_snapshot"),
  focusOrToggleWindow: (hwnd: number, allowMinimize: boolean) =>
    invoke<void>("focus_or_toggle_window", { hwnd, allowMinimize }),
  focusWindow: (hwnd: number) => invoke<void>("focus_window", { hwnd }),
  closeWindow: (hwnd: number) => invoke<void>("close_window", { hwnd }),
  launchApp: (exePath: string, args?: string | null) =>
    invoke<void>("launch_app", { exePath, args: args ?? null }),
  launchAppElevated: (exePath: string, args?: string | null) =>
    invoke<void>("launch_app_elevated", { exePath, args: args ?? null }),
  getWindowThumbnail: (hwnd: number) =>
    invoke<string | null>("get_window_thumbnail", { hwnd }),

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

  // Media Player (Windows SMTC)
  getMediaState: () => invoke<MediaState>("get_media_state"),
  mediaCommand: (cmd: "play_pause" | "next" | "previous") =>
    invoke<void>("media_command", { cmd }),

  // Notifications
  getNotifications: () => invoke<NotificationsState>("get_notifications"),
  dismissNotification: (
    id: string,
    hwnd?: number | null,
    toastId?: number | null,
  ) =>
    invoke<void>("dismiss_notification", {
      id,
      hwnd: hwnd ?? null,
      toastId: toastId ?? null,
    }),
  activateNotification: (
    id: string,
    hwnd?: number | null,
    toastId?: number | null,
  ) =>
    invoke<void>("activate_notification", {
      id,
      hwnd: hwnd ?? null,
      toastId: toastId ?? null,
    }),
  clearAllNotifications: () => invoke<void>("clear_all_notifications"),

  // Network
  getNetworkState: () => invoke<NetworkState>("get_network_state"),
  openNetworkSettings: () => invoke<void>("open_network_settings"),
  getWifiNetworks: (triggerScan = false) =>
    invoke<WifiNetwork[]>("get_wifi_networks", { triggerScan }),
  connectWifi: (
    ssid: string,
    profileName: string | null,
    password: string | null,
    secured: boolean,
  ) =>
    invoke<void>("connect_wifi", {
      ssid,
      profileName,
      password,
      secured,
    }),
  disconnectWifi: () => invoke<void>("disconnect_wifi"),

  // System Control Center
  getSystemOverview: () => invoke<SystemOverview>("get_system_overview"),
  setBrightness: (level: number) => invoke<void>("set_brightness", { level }),
  powerAction: (action: "lock" | "sleep" | "restart" | "shutdown") =>
    invoke<void>("power_action", { action }),
  openMsSettings: (uri: string) => invoke<void>("open_ms_settings", { uri }),
  openTaskManager: () => invoke<void>("open_task_manager"),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),
  getAppVersion: () => invoke<string>("get_app_version"),
  toggleRadio: (kind: "wifi" | "bluetooth") =>
    invoke<boolean>("toggle_radio", { kind }),

  // Real System Tray
  getSystrayItems: () => invoke<TrayItem[]>("get_systray_items"),
  clickSystrayItem: (
    id: string,
    button: "left" | "right",
    doubleClick: boolean,
    pid: number,
    exePath: string,
  ) =>
    invoke<boolean>("click_systray_item", {
      id,
      button,
      doubleClick,
      pid,
      exePath,
    }),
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
  onTray: (cb: (items: TrayItem[]) => void): Promise<UnlistenFn> =>
    listen<TrayItem[]>("borda://tray", (e) => cb(e.payload)),
  onClipboard: (cb: (items: ClipboardItem[]) => void): Promise<UnlistenFn> =>
    listen<ClipboardItem[]>("borda://clipboard", (e) => cb(e.payload)),
  onHotkey: (cb: (payload: HotkeyPayload) => void): Promise<UnlistenFn> =>
    listen<HotkeyPayload>("borda://hotkey", (e) => cb(e.payload)),
  onExternalDragHover: (
    cb: (payload: { x: number; y: number }) => void,
  ): Promise<UnlistenFn> =>
    listen<{ x: number; y: number }>("borda://external-drag-hover", (e) =>
      cb(e.payload),
    ),
};
