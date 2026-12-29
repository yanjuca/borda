export type Edge = "top" | "bottom" | "left" | "right";
export type BarMode = "pill" | "docked";
export type PillScale = "compact" | "normal";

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
  pinnedApps: PinnedApp[];
}

export interface WindowInfo {
  hwnd: number;
  title: string;
  pid: number;
  exePath: string;
  appId: string;
  appName: string;
  isActive: boolean;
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

export interface TrayItem {
  id: string;
  name: string;
  tooltip: string;
  exePath: string;
  pid: number;
  iconDataUrl?: string | null;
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
  | { type: "windows"; appId: string }
  | { type: "volume" }
  | { type: "network" }
  | { type: "calendar" }
  | { type: "tray" }
  | { type: "settings" };
