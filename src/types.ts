export type Edge = "top" | "bottom" | "left" | "right";
export type BarMode = "pill" | "docked";
export type PillScale = "compact" | "normal" | "comfortable";
export type IndicatorStyle = "pill" | "dot" | "bar";
export type ControlCenterTabMode = "full" | "compact" | "none";

export interface PinnedApp {
  id: string;
  name: string;
  exePath: string;
  args?: string | null;
  iconDataUrl?: string | null;
}

export interface BordaConfig {
  edge: Edge;
  mode: BarMode;
  intellihide: boolean;
  hideInFullscreen: boolean;
  hideNativeTaskbar: boolean;
  magnification: number;
  pillScale: PillScale;
  autostart: boolean;
  overrideHotkeys: boolean;
  pinnedApps: PinnedApp[];

  // Appearance & Noctalia-inspired customization
  themePreset: string;
  accentColor: string;
  surfaceOpacity: number;
  cornerRadius: number;
  floatingMargin: number;
  showClockDate: boolean;
  clock24h: boolean;
  showClockSeconds: boolean;
  swapBarEnds: boolean;
  indicatorStyle: string;
  hoverPreviewDelayMs: number;
  controlCenterTabs: string;
  panelLayout: string;
  ccShowBrightness: boolean;
  ccShowBluetooth: boolean;
  ccShowBattery: boolean;
  ccShowTelemetry: boolean;
  ccShowPower: boolean;
  checkUpdatesOnStartup: boolean;
  launcherEnabled: boolean;
  launcherMode: "welded" | "floating";
  clipboardHistoryEnabled: boolean;
}

export const DEFAULT_CONFIG: BordaConfig = {
  edge: "bottom",
  mode: "pill",
  intellihide: true,
  hideInFullscreen: true,
  hideNativeTaskbar: true,
  magnification: 0.35,
  pillScale: "compact",
  autostart: true,
  overrideHotkeys: true,
  pinnedApps: [],

  themePreset: "abyss",
  accentColor: "#38bdf8",
  surfaceOpacity: 1.0,
  cornerRadius: 16,
  floatingMargin: 10,
  showClockDate: false,
  clock24h: true,
  showClockSeconds: false,
  swapBarEnds: true,
  indicatorStyle: "pill",
  hoverPreviewDelayMs: 500,
  controlCenterTabs: "compact",
  panelLayout: "auto",
  ccShowBrightness: true,
  ccShowBluetooth: true,
  ccShowBattery: true,
  ccShowTelemetry: true,
  ccShowPower: true,
  checkUpdatesOnStartup: true,
  launcherEnabled: true,
  launcherMode: "welded",
  clipboardHistoryEnabled: true,
};

export interface WindowInfo {
  hwnd: number;
  title: string;
  pid: number;
  exePath: string;
  appId: string;
  appName: string;
  isActive: boolean;
  isFlashing?: boolean;
  isMinimized: boolean;
  isMaximized: boolean;
  rect: [number, number, number, number];
  iconDataUrl?: string | null;
}

export interface WindowSnapshot {
  windows: WindowInfo[];
  isFullscreen: boolean;
  hasMaximized: boolean;
  foregroundHwnd: number;
}

export interface DockAppGroup {
  id: string;
  name: string;
  exePath: string;
  args?: string | null;
  iconDataUrl?: string | null;
  isPinned: boolean;
  windows: WindowInfo[];
  isActive: boolean;
  isFlashing?: boolean;
  isOpen: boolean;
}

export interface AudioDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface AppAudioSession {
  pid: number;
  name: string;
  exePath: string;
  volume: number;
  muted: boolean;
  iconDataUrl?: string | null;
}

export interface AudioState {
  masterVolume: number;
  masterMuted: boolean;
  defaultDeviceId: string;
  defaultDeviceName: string;
  devices: AudioDevice[];
  sessions: AppAudioSession[];
}

export interface NetworkState {
  connected: boolean;
  connectionType: "ethernet" | "wifi" | "disconnected";
  adapterName: string;
  description: string;
  ipv4: string;
  linkSpeedMbps: number;
  rxBytesPerSec: number;
  txBytesPerSec: number;
  totalRxBytes: number;
  totalTxBytes: number;
}

export interface WifiNetwork {
  ssid: string;
  signalQuality: number;
  secured: boolean;
  connected: boolean;
  hasProfile: boolean;
  profileName: string;
}

export interface TrayItem {
  id: string;
  name: string;
  tooltip: string;
  exePath: string;
  pid: number;
  iconDataUrl?: string | null;
  isLiveTray?: boolean;
}

export interface MediaState {
  available: boolean;
  isPlaying: boolean;
  title: string;
  artist: string;
  album: string;
  sourceApp: string;
  thumbnailDataUrl?: string | null;
  canPlayPause: boolean;
  canNext: boolean;
  canPrevious: boolean;
}

export interface NotificationItem {
  id: string;
  source: "toast" | "alert" | string;
  appName: string;
  title: string;
  body: string;
  hwnd?: number | null;
  toastId?: number | null;
  iconDataUrl?: string | null;
}

export interface NotificationsState {
  items: NotificationItem[];
  toastAccessGranted: boolean;
}

export interface HotkeyPayload {
  action:
    | "toggle-control-center"
    | "toggle-notifications"
    | "toggle-launcher"
    | "toggle-clipboard"
    | "activate-index"
    | string;
  index?: number | null;
}

export interface ClipboardItem {
  id: string;
  kind: "text" | "image" | string;
  text?: string | null;
  preview: string;
  imageThumbDataUrl?: string | null;
  imageWidth?: number | null;
  imageHeight?: number | null;
  pinned: boolean;
  timestampMs: number;
}

export interface LauncherApp {
  id: string;
  name: string;
  exePath: string;
  args?: string | null;
  iconDataUrl?: string | null;
  launchCount: number;
  lastUsedMs: number;
}

export interface BatteryState {
  hasBattery: boolean;
  percent: number;
  isCharging: boolean;
  isPluggedIn: boolean;
  remainingSeconds?: number | null;
}

export interface BrightnessState {
  supported: boolean;
  level: number;
  method: string;
}

export interface BluetoothDeviceInfo {
  name: string;
  address: string;
  connected: boolean;
  remembered: boolean;
}

export interface BluetoothState {
  available: boolean;
  enabled: boolean;
  devices: BluetoothDeviceInfo[];
}

export interface SystemTelemetry {
  userName: string;
  hostName: string;
  uptimeSeconds: number;
  cpuPercent: number;
  memPercent: number;
  memUsedGb: number;
  memTotalGb: number;
}

export interface SystemOverview {
  battery: BatteryState;
  brightness: BrightnessState;
  bluetooth: BluetoothState;
  wifiRadioOn?: boolean | null;
  telemetry: SystemTelemetry;
}

export interface RectF {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface VisibilityPayload {
  visible: boolean;
  reason: string;
}

export type ActivePanel =
  | null
  | { type: "calendar" }
  | { type: "control-center" }
  | { type: "launcher"; floating: boolean }
  | { type: "clipboard"; floating: boolean };
