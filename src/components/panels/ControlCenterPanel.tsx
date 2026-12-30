import React, { useCallback, useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  AppWindow,
  ArrowCounterClockwise,
  ArrowDown,
  ArrowSquareOut,
  ArrowsClockwise,
  BatteryCharging,
  BatteryHigh,
  Bluetooth,
  BluetoothSlash,
  CaretDown,
  CaretUp,
  Check,
  Cpu,
  Headphones,
  Lightning,
  Lock,
  LockSimple,
  Memory,
  Moon,
  Network,
  Pause,
  Play,
  Power,
  SignOut,
  SkipBack,
  SkipForward,
  Sliders,
  SpeakerHigh,
  SpeakerLow,
  SpeakerSlash,
  Sun,
  WifiHigh,
  WifiLow,
  WifiMedium,
  WifiSlash,
  X,
} from "@phosphor-icons/react";
import { api } from "../../api";
import { AbyssBackdrop } from "../AbyssBackdrop";
import type {
  AudioState,
  BordaConfig,
  MediaState,
  NetworkState,
  SystemOverview,
  TrayItem,
  WifiNetwork,
} from "../../types";

const EASE_BORDA = [0.02, 0.72, 0.15, 0.99] as const;
const EASE_CLOSE = [0.43, 0.1, 0.43, 0.98] as const;

type ExpandedDrawer = null | "wifi" | "bluetooth" | "audio" | "tray" | "power";

interface ControlCenterPanelProps {
  config: BordaConfig;
  audio: AudioState | null;
  media: MediaState | null;
  network: NetworkState | null;
  system: SystemOverview | null;
  trayItems: TrayItem[];
  onMasterVolume: (vol: number) => void;
  onMasterMute: (muted: boolean) => void;
  onAppVolume: (pid: number, vol: number) => void;
  onAppMute: (pid: number, muted: boolean) => void;
  onSelectDevice: (deviceId: string) => void;
  onAudioDraggingChange: (dragging: boolean) => void;
  onMediaCommand: (cmd: "play_pause" | "next" | "previous") => void;
  onToggleRadio: (kind: "wifi" | "bluetooth") => void;
  onBrightnessChange: (level: number) => void;
  onBrightnessDraggingChange: (dragging: boolean) => void;
  onTrayClick: (
    item: TrayItem,
    button: "left" | "right",
    doubleClick?: boolean,
    coords?: { x: number; y: number },
  ) => void;
  onCloseTray: (item: TrayItem) => void;
  onRefreshTray: () => void;
  onOpenNativeTray: () => void;
  onOpenMsSettings: (uri: string) => void;
  onPowerAction: (action: "lock" | "sleep" | "restart" | "shutdown") => void;
  onOpenSettingsWindow: () => void;
  onClose: () => void;
  onQuitBorda: () => void;
}

function formatRate(bytesPerSec: number): string {
  if (bytesPerSec < 1024) return `${bytesPerSec} B/s`;
  const kb = bytesPerSec / 1024;
  if (kb < 1024) return `${kb.toFixed(0)} KB/s`;
  return `${(kb / 1024).toFixed(1)} MB/s`;
}

function formatSpeed(mbps: number): string {
  if (!mbps) return "—";
  if (mbps >= 1000) {
    return `${(mbps / 1000).toFixed(mbps % 1000 === 0 ? 0 : 1)} Gbps`;
  }
  return `${mbps} Mbps`;
}

/**
 * Zero-step collapsible drawer: spacing lives INSIDE the animated height container
 * so collapsing to height 0 leaves 0px behind (eliminating flex-gap unmount jumps).
 */
const CollapsibleDrawer: React.FC<{
  open: boolean;
  spacingClass?: string;
  children: React.ReactNode;
}> = ({ open, spacingClass = "pt-3", children }) => (
  <AnimatePresence initial={false}>
    {open && (
      <motion.div
        initial={{ height: 0, opacity: 0 }}
        animate={{
          height: "auto",
          opacity: 1,
          transition: {
            height: { duration: 0.36, ease: EASE_BORDA },
            opacity: { duration: 0.22, ease: EASE_BORDA },
          },
        }}
        exit={{
          height: 0,
          opacity: 0,
          transition: {
            height: { duration: 0.32, ease: EASE_CLOSE },
            opacity: { duration: 0.22, ease: EASE_CLOSE },
          },
        }}
        className="overflow-hidden"
      >
        <div className={spacingClass}>{children}</div>
      </motion.div>
    )}
  </AnimatePresence>
);

export const ControlCenterPanel: React.FC<ControlCenterPanelProps> = ({
  config,
  audio,
  media,
  network,
  system,
  trayItems,
  onMasterVolume,
  onMasterMute,
  onAppVolume,
  onAppMute,
  onSelectDevice,
  onAudioDraggingChange,
  onMediaCommand,
  onToggleRadio,
  onBrightnessChange,
  onBrightnessDraggingChange,
  onTrayClick,
  onCloseTray,
  onRefreshTray,
  onOpenNativeTray,
  onOpenMsSettings,
  onPowerAction,
  onOpenSettingsWindow,
  onClose,
  onQuitBorda,
}) => {
  const [drawer, setDrawer] = useState<ExpandedDrawer>(null);
  const [confirmPower, setConfirmPower] = useState<
    null | "restart" | "shutdown"
  >(null);
  const [togglingRadio, setTogglingRadio] = useState<
    null | "wifi" | "bluetooth"
  >(null);
  const [hoveredTrayLabel, setHoveredTrayLabel] = useState<string | null>(null);
  const [wifiNetworks, setWifiNetworks] = useState<WifiNetwork[]>([]);
  const [scanningWifi, setScanningWifi] = useState(false);
  const [connectingSsid, setConnectingSsid] = useState<string | null>(null);
  const [wifiError, setWifiError] = useState<string | null>(null);

  const loadWifiNetworks = useCallback((triggerScan: boolean) => {
    setScanningWifi(true);
    setWifiError(null);
    api
      .getWifiNetworks(triggerScan)
      .then((list) => setWifiNetworks(list))
      .catch(() => {})
      .finally(() => setScanningWifi(false));

    if (triggerScan) {
      window.setTimeout(() => {
        api
          .getWifiNetworks(false)
          .then((list) => setWifiNetworks(list))
          .catch(() => {});
      }, 1800);
    }
  }, []);

  // Load current Wi-Fi SSID on mount & rescan whenever Wi-Fi drawer opens
  useEffect(() => {
    api
      .getWifiNetworks(false)
      .then(setWifiNetworks)
      .catch(() => {});
  }, []);

  useEffect(() => {
    if (drawer === "wifi") {
      loadWifiNetworks(true);
    }
  }, [drawer, loadWifiNetworks]);

  const handleWifiSelect = (net: WifiNetwork) => {
    setWifiError(null);
    if (net.connected) {
      setConnectingSsid(net.ssid);
      api
        .disconnectWifi()
        .then(() => {
          window.setTimeout(() => loadWifiNetworks(false), 600);
        })
        .catch((err) =>
          setWifiError(typeof err === "string" ? err : "Falha ao desconectar"),
        )
        .finally(() => {
          window.setTimeout(() => setConnectingSsid(null), 650);
        });
      return;
    }

    // New secured network without a saved Windows profile -> open native Wi-Fi flyout/settings for password entry
    if (net.secured && !net.hasProfile) {
      onOpenMsSettings("ms-settings:network-wifi");
      return;
    }

    setConnectingSsid(net.ssid);
    api
      .connectWifi(
        net.ssid,
        net.hasProfile ? net.profileName || net.ssid : null,
        null,
        net.secured,
      )
      .then(() => {
        window.setTimeout(() => loadWifiNetworks(false), 1200);
        window.setTimeout(() => loadWifiNetworks(false), 3000);
      })
      .catch((err) =>
        setWifiError(typeof err === "string" ? err : "Falha ao conectar"),
      )
      .finally(() => {
        window.setTimeout(() => setConnectingSsid(null), 1300);
      });
  };

  const connectedWifiSsid = wifiNetworks.find((n) => n.connected)?.ssid;

  const toggleDrawer = (target: Exclude<ExpandedDrawer, null>) => {
    setConfirmPower(null);
    setDrawer((cur) => (cur === target ? null : target));
  };

  const handleRadioIconClick = (
    e: React.MouseEvent,
    kind: "wifi" | "bluetooth",
  ) => {
    e.stopPropagation();
    setTogglingRadio(kind);
    onToggleRadio(kind);
    window.setTimeout(() => setTogglingRadio(null), 900);
  };

  const masterPct = audio ? Math.round(audio.masterVolume * 100) : 50;
  const renderMasterVolIcon = (size = 16) =>
    !audio || audio.masterMuted || masterPct === 0 ? (
      <SpeakerSlash size={size} weight="bold" />
    ) : masterPct < 50 ? (
      <SpeakerLow size={size} weight="bold" />
    ) : (
      <SpeakerHigh size={size} weight="bold" />
    );

  const wifiOn =
    system?.wifiRadioOn !== null && system?.wifiRadioOn !== undefined
      ? system.wifiRadioOn
      : Boolean(network?.connected);

  const wifiActive = wifiOn || Boolean(network?.connected);
  const renderNetIcon = (size = 17) =>
    !wifiActive ? (
      <WifiSlash size={size} weight="bold" />
    ) : network?.connectionType === "ethernet" ? (
      <Network size={size} weight="bold" />
    ) : (
      <WifiHigh size={size} weight="bold" />
    );

  const bt = system?.bluetooth;
  const btOn = Boolean(bt?.enabled);
  const btConnectedCount = bt ? bt.devices.filter((d) => d.connected).length : 0;
  const battery = system?.battery;
  const brightness = system?.brightness;
  const telemetry = system?.telemetry;

  return (
    <div className="relative borda-abyss-bg rounded-[inherit] w-full min-w-[364px] max-w-[calc(100vw-32px)] px-4 pt-4 pb-3.5 flex flex-col">
      <AbyssBackdrop weldEdge={config.edge} />
      {/* ── 1. Flat Media Player right at the top (collapses cleanly with 0px gap jump) ── */}
      <CollapsibleDrawer open={Boolean(media?.available)} spacingClass="pb-4">
        {media && (
          <div className="flex items-center gap-3">
            {media.thumbnailDataUrl && (
              <img
                src={media.thumbnailDataUrl}
                alt={media.title}
                className="w-11 h-11 rounded-lg object-cover shrink-0"
              />
            )}

            <div className="min-w-0 flex-1">
              <div className="font-display font-medium text-[17.5px] leading-tight text-white truncate">
                {media.title || "Sem título"}
              </div>
              <div className="text-[13px] text-zinc-400 truncate mt-0.5">
                {media.artist || media.sourceApp}
              </div>
            </div>

            <div className="flex items-center gap-2.5 shrink-0">
              <button
                type="button"
                disabled={!media.canPrevious}
                onClick={() => onMediaCommand("previous")}
                aria-label="Anterior"
                className="text-zinc-500 hover:text-white active:scale-90 disabled:opacity-25 cursor-pointer transition-all"
              >
                <SkipBack size={15} weight="fill" />
              </button>
              <button
                type="button"
                onClick={() => onMediaCommand("play_pause")}
                aria-label={media.isPlaying ? "Pausar" : "Reproduzir"}
                className="text-white hover:opacity-80 active:scale-90 cursor-pointer transition-all"
              >
                {media.isPlaying ? (
                  <Pause size={18} weight="fill" />
                ) : (
                  <Play size={18} weight="fill" />
                )}
              </button>
              <button
                type="button"
                disabled={!media.canNext}
                onClick={() => onMediaCommand("next")}
                aria-label="Próxima"
                className="text-zinc-500 hover:text-white active:scale-90 disabled:opacity-25 cursor-pointer transition-all"
              >
                <SkipForward size={15} weight="fill" />
              </button>
            </div>
          </div>
        )}
      </CollapsibleDrawer>

      {/* ── 2. TimeSpot Total-Inversion Split-Action Toggles: Wi-Fi | Bluetooth ── */}
      <div className="flex flex-col">
        <div
          className={`grid gap-2 ${
            config.ccShowBluetooth ? "grid-cols-2" : "grid-cols-1"
          }`}
        >
          {/* Wi-Fi Tile: inverted white when ON, subtle dark when OFF */}
          <div
            role="button"
            tabIndex={0}
            onClick={() => toggleDrawer("wifi")}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                toggleDrawer("wifi");
              }
            }}
            className={`rounded-2xl px-3 py-2.5 flex items-center gap-2.5 cursor-pointer transition-colors ${
              wifiActive
                ? "bg-[#f4f4f5] text-black"
                : "bg-[#0e0e11] text-zinc-400 hover:bg-[#141419]"
            }`}
          >
            <button
              type="button"
              onClick={(e) => handleRadioIconClick(e, "wifi")}
              aria-label={wifiActive ? "Desligar Wi-Fi" : "Ligar Wi-Fi"}
              className={`p-0.5 shrink-0 cursor-pointer active:scale-90 transition-transform ${
                togglingRadio === "wifi" ? "opacity-40" : ""
              } ${wifiActive ? "text-black" : "text-zinc-400 hover:text-white"}`}
            >
              {renderNetIcon(18)}
            </button>
            <div className="min-w-0 flex-1">
              <div
                className={`text-[14px] font-semibold truncate leading-tight ${
                  wifiActive ? "text-black" : "text-zinc-200"
                }`}
              >
                {network?.connectionType === "ethernet" ? "Ethernet" : "Wi-Fi"}
              </div>
              <div
                className={`text-[12px] truncate mt-0.5 ${
                  wifiActive ? "text-black/65" : "text-zinc-400"
                }`}
              >
                {connectedWifiSsid
                  ? connectedWifiSsid
                  : network?.connected
                    ? network.adapterName
                    : wifiActive
                      ? "Ativo"
                      : "Desligado"}
              </div>
            </div>
            <CaretDown
              size={12}
              weight="bold"
              className={`shrink-0 transition-transform duration-200 ${
                drawer === "wifi" ? "rotate-180" : ""
              } ${wifiActive ? "text-black/50" : "text-zinc-600"}`}
            />
          </div>

          {/* Bluetooth Tile: inverted white when ON, subtle dark when OFF */}
          {config.ccShowBluetooth && (
            <div
              role="button"
              tabIndex={0}
              onClick={() => toggleDrawer("bluetooth")}
              onKeyDown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  toggleDrawer("bluetooth");
                }
              }}
              className={`rounded-2xl px-3 py-2.5 flex items-center gap-2.5 cursor-pointer transition-colors ${
                btOn
                  ? "bg-[#f4f4f5] text-black"
                  : "bg-[#0e0e11] text-zinc-400 hover:bg-[#141419]"
              }`}
            >
              <button
                type="button"
                onClick={(e) => handleRadioIconClick(e, "bluetooth")}
                aria-label={btOn ? "Desligar Bluetooth" : "Ligar Bluetooth"}
                className={`p-0.5 shrink-0 cursor-pointer active:scale-90 transition-transform ${
                  togglingRadio === "bluetooth" ? "opacity-40" : ""
                } ${btOn ? "text-black" : "text-zinc-400 hover:text-white"}`}
              >
                {btOn ? (
                  <Bluetooth size={18} weight="bold" />
                ) : (
                  <BluetoothSlash size={18} weight="bold" />
                )}
              </button>
              <div className="min-w-0 flex-1">
                <div
                  className={`text-[14px] font-semibold truncate leading-tight ${
                    btOn ? "text-black" : "text-zinc-200"
                  }`}
                >
                  Bluetooth
                </div>
                <div
                  className={`text-[12px] truncate mt-0.5 ${
                    btOn ? "text-black/65" : "text-zinc-400"
                  }`}
                >
                  {!bt?.available
                    ? "Indisponível"
                    : !btOn
                      ? "Desligado"
                      : btConnectedCount > 0
                        ? `${btConnectedCount} ativo${btConnectedCount > 1 ? "s" : ""}`
                        : "Ativo"}
                </div>
              </div>
              <CaretDown
                size={12}
                weight="bold"
                className={`shrink-0 transition-transform duration-200 ${
                  drawer === "bluetooth" ? "rotate-180" : ""
                } ${btOn ? "text-black/50" : "text-zinc-600"}`}
              />
            </div>
          )}
        </div>

        {/* Inline Accordion Drawers for Wi-Fi OR Bluetooth (0px unmount step!) */}
        <CollapsibleDrawer open={drawer === "wifi"} spacingClass="pt-2">
          <div className="rounded-2xl bg-[#0a0a0d] p-3 flex flex-col gap-2.5">
            <div className="flex items-center justify-between gap-2 text-[12px] tabular-nums text-zinc-400">
              <div className="flex items-center gap-2 min-w-0 truncate">
                <span className="text-zinc-200">{network?.ipv4 ?? "—"}</span>
                {network && network.linkSpeedMbps > 0 && (
                  <span className="text-zinc-500">
                    {formatSpeed(network.linkSpeedMbps)}
                  </span>
                )}
                <span className="text-zinc-500">
                  ↑ {network ? formatRate(network.txBytesPerSec) : "0 B/s"}
                </span>
              </div>
              <div className="flex items-center gap-2.5 shrink-0">
                <button
                  type="button"
                  onClick={() => loadWifiNetworks(true)}
                  aria-label="Atualizar redes Wi-Fi"
                  className="text-zinc-400 hover:text-white active:scale-90 cursor-pointer transition-all"
                >
                  <ArrowsClockwise
                    size={14}
                    weight="bold"
                    className={scanningWifi ? "animate-spin" : ""}
                  />
                </button>
                <button
                  type="button"
                  onClick={() => onOpenMsSettings("ms-settings:network-wifi")}
                  aria-label="Abrir configurações de rede"
                  className="text-zinc-400 hover:text-white active:scale-90 cursor-pointer transition-all"
                >
                  <ArrowSquareOut size={14} weight="bold" />
                </button>
              </div>
            </div>

            {wifiError && (
              <div className="text-[12px] text-amber-300 px-1">
                {wifiError}
              </div>
            )}

            {wifiNetworks.length > 0 ? (
              <div className="flex flex-col gap-1 max-h-[156px] overflow-y-auto borda-scroll pr-0.5">
                {wifiNetworks.map((net) => {
                  const isBusy = connectingSsid === net.ssid;
                  const SignalIcon =
                    net.signalQuality >= 65
                      ? WifiHigh
                      : net.signalQuality >= 35
                        ? WifiMedium
                        : WifiLow;
                  return (
                    <button
                      key={net.ssid}
                      type="button"
                      disabled={isBusy}
                      onClick={() => handleWifiSelect(net)}
                      className="group flex items-center justify-between gap-2 py-1.5 px-1.5 rounded-xl hover:bg-white/[0.04] text-left cursor-pointer transition-colors disabled:opacity-50"
                    >
                      <div className="flex items-center gap-2 min-w-0">
                        <SignalIcon
                          size={14}
                          weight="bold"
                          className={
                            net.connected
                              ? "text-white shrink-0"
                              : "text-zinc-500 group-hover:text-zinc-200 shrink-0"
                          }
                        />
                        <span
                          className={`text-[13.5px] truncate transition-colors ${
                            net.connected
                              ? "text-white font-medium"
                              : "text-zinc-300 group-hover:text-white"
                          }`}
                        >
                          {net.ssid}
                        </span>
                        {net.secured && !net.hasProfile && (
                          <LockSimple
                            size={11}
                            weight="bold"
                            className="text-zinc-600 shrink-0"
                          />
                        )}
                      </div>

                      <span
                        className={`text-[12px] shrink-0 transition-colors ${
                          isBusy
                            ? "text-zinc-400"
                            : net.connected
                              ? "text-emerald-400 group-hover:text-red-300"
                              : net.hasProfile
                                ? "text-zinc-400 group-hover:text-white"
                                : "text-zinc-500 group-hover:text-zinc-200"
                        }`}
                      >
                        {isBusy
                          ? net.connected
                            ? "Saindo..."
                            : "Conectando..."
                          : net.connected
                            ? "Conectado"
                            : net.hasProfile
                              ? "Conectar"
                              : net.secured
                                ? "Senha ↗"
                                : "Aberta"}
                      </span>
                    </button>
                  );
                })}
              </div>
            ) : (
              <div className="py-1 text-[12.5px] text-zinc-500">
                {scanningWifi
                  ? "Procurando redes Wi-Fi..."
                  : wifiActive
                    ? "Nenhuma rede Wi-Fi encontrada."
                    : "Wi-Fi desligado."}
              </div>
            )}
          </div>
        </CollapsibleDrawer>

        <CollapsibleDrawer open={drawer === "bluetooth"} spacingClass="pt-2">
          <div className="rounded-2xl bg-[#0a0a0d] p-3 flex flex-col gap-2">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[12.5px] text-zinc-400">
                Dispositivos ({bt?.devices.length ?? 0})
              </span>
              <button
                type="button"
                onClick={() => onOpenMsSettings("ms-settings:bluetooth")}
                aria-label="Abrir configurações Bluetooth"
                className="text-zinc-400 hover:text-white active:scale-90 cursor-pointer transition-all"
              >
                <ArrowSquareOut size={15} weight="bold" />
              </button>
            </div>
            {bt && bt.devices.length > 0 ? (
              <div className="flex flex-col gap-1 max-h-[132px] overflow-y-auto borda-scroll">
                {bt.devices.map((dev) => (
                  <button
                    key={dev.address}
                    type="button"
                    onClick={() => onOpenMsSettings("ms-settings:bluetooth")}
                    className="flex items-center justify-between gap-2 py-1 text-left cursor-pointer group"
                  >
                    <span
                      className={`text-[13.5px] truncate transition-colors ${
                        dev.connected
                          ? "text-white font-medium"
                          : "text-zinc-400 group-hover:text-zinc-200"
                      }`}
                    >
                      {dev.name}
                    </span>
                    <span
                      className={`text-[12px] shrink-0 ${
                        dev.connected ? "text-emerald-400" : "text-zinc-500"
                      }`}
                    >
                      {dev.connected ? "Conectado" : "Pareado"}
                    </span>
                  </button>
                ))}
              </div>
            ) : (
              <div className="py-1 text-[12.5px] text-zinc-500">
                Nenhum dispositivo pareado.
              </div>
            )}
          </div>
        </CollapsibleDrawer>
      </div>

      {/* ── 4. Borderless Full-Width Sliders (Volume + inline Mixer & Brightness, scroll-wheel ready) ── */}
      <div className="mt-4 flex flex-col">
        <div
          onWheel={(e) => {
            if (!audio || e.deltaY === 0) return;
            e.stopPropagation();
            const step = e.deltaY < 0 ? 0.05 : -0.05;
            const base = audio.masterMuted ? 0 : audio.masterVolume;
            const next = Math.max(
              0,
              Math.min(1, Math.round((base + step) * 100) / 100),
            );
            onMasterVolume(next);
          }}
          className="flex items-center gap-3 py-0.5"
        >
          <button
            type="button"
            onClick={() => audio && onMasterMute(!audio.masterMuted)}
            aria-label={audio?.masterMuted ? "Desmutar" : "Mutar"}
            className={`active:scale-90 cursor-pointer transition-all shrink-0 ${
              audio?.masterMuted
                ? "text-red-400"
                : "text-zinc-400 hover:text-white"
            }`}
          >
            {renderMasterVolIcon(16)}
          </button>
          <input
            type="range"
            min={0}
            max={100}
            value={audio?.masterMuted ? 0 : masterPct}
            onPointerDown={() => onAudioDraggingChange(true)}
            onPointerUp={() => onAudioDraggingChange(false)}
            onPointerCancel={() => onAudioDraggingChange(false)}
            onChange={(e) => onMasterVolume(Number(e.target.value) / 100)}
            className="borda-slider flex-1"
          />
          <span className="text-[13px] text-zinc-300 tabular-nums w-10 text-right shrink-0">
            {audio?.masterMuted ? "—" : `${masterPct}%`}
          </span>
          <button
            type="button"
            onClick={() => toggleDrawer("audio")}
            aria-label="Saídas de áudio e mixer"
            className={`active:scale-90 cursor-pointer transition-all shrink-0 ${
              drawer === "audio"
                ? "text-white"
                : "text-zinc-600 hover:text-white"
            }`}
          >
            <Headphones size={15} weight="bold" />
          </button>
        </div>

        <CollapsibleDrawer
          open={drawer === "audio" && Boolean(audio)}
          spacingClass="pt-2.5"
        >
          {audio && (
            <div className="rounded-2xl bg-[#0a0a0d] p-3 flex flex-col gap-2.5 max-h-[190px] overflow-y-auto borda-scroll">
              {audio.devices.length > 0 && (
                <div className="flex flex-col gap-1">
                  <span className="text-[12px] text-zinc-400">
                    Saída de Áudio
                  </span>
                  {audio.devices.map((dev) => (
                    <button
                      key={dev.id}
                      type="button"
                      onClick={() => onSelectDevice(dev.id)}
                      className={`flex items-center justify-between gap-2 py-1 text-left text-[13px] cursor-pointer transition-colors ${
                        dev.isDefault
                          ? "text-white font-medium"
                          : "text-zinc-400 hover:text-zinc-200"
                      }`}
                    >
                      <span className="truncate">{dev.name}</span>
                      {dev.isDefault && (
                        <Check size={13} weight="bold" className="shrink-0" />
                      )}
                    </button>
                  ))}
                </div>
              )}

              {audio.sessions.length > 0 && (
                <div className="flex flex-col gap-2 pt-1">
                  <span className="text-[12px] text-zinc-400">
                    Mixer por Aplicativo
                  </span>
                  {audio.sessions.map((s) => {
                    const pct = Math.round(s.volume * 100);
                    return (
                      <div key={s.pid} className="flex items-center gap-2">
                        {s.iconDataUrl ? (
                          <img
                            src={s.iconDataUrl}
                            alt={s.name}
                            className="w-3.5 h-3.5 aspect-square object-contain shrink-0"
                          />
                        ) : (
                          <AppWindow
                            size={13}
                            weight="bold"
                            className="text-zinc-500 shrink-0"
                          />
                        )}
                        <span className="text-[12.5px] text-zinc-300 truncate w-[94px] shrink-0">
                          {s.name}
                        </span>
                        <input
                          type="range"
                          min={0}
                          max={100}
                          value={s.muted ? 0 : pct}
                          onPointerDown={() => onAudioDraggingChange(true)}
                          onPointerUp={() => onAudioDraggingChange(false)}
                          onPointerCancel={() => onAudioDraggingChange(false)}
                          onWheel={(e) => {
                            if (e.deltaY === 0) return;
                            e.stopPropagation();
                            const step = e.deltaY < 0 ? 0.05 : -0.05;
                            const base = s.muted ? 0 : s.volume;
                            const next = Math.max(
                              0,
                              Math.min(1, Math.round((base + step) * 100) / 100),
                            );
                            onAppVolume(s.pid, next);
                          }}
                          onChange={(e) =>
                            onAppVolume(s.pid, Number(e.target.value) / 100)
                          }
                          className="borda-slider flex-1"
                        />
                        <button
                          type="button"
                          onClick={() => onAppMute(s.pid, !s.muted)}
                          aria-label={s.muted ? `Desmutar ${s.name}` : `Mutar ${s.name}`}
                          className={`cursor-pointer transition-colors ${
                            s.muted
                              ? "text-red-400"
                              : "text-zinc-500 hover:text-white"
                          }`}
                        >
                          {s.muted || pct === 0 ? (
                            <SpeakerSlash size={13} weight="bold" />
                          ) : (
                            <SpeakerHigh size={13} weight="bold" />
                          )}
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}
        </CollapsibleDrawer>

        {config.ccShowBrightness && (
          <div
            onWheel={(e) => {
              if (!brightness?.supported || e.deltaY === 0) return;
              e.stopPropagation();
              const step = e.deltaY < 0 ? 5 : -5;
              const next = Math.max(
                5,
                Math.min(100, brightness.level + step),
              );
              onBrightnessChange(next);
            }}
            className="mt-2.5 flex items-center gap-3 py-0.5"
          >
            <button
              type="button"
              onClick={() => onOpenMsSettings("ms-settings:display")}
              aria-label="Configurações de Tela"
              className="text-zinc-400 hover:text-white active:scale-90 cursor-pointer transition-all shrink-0"
            >
              <Sun size={16} weight="bold" />
            </button>
            {brightness?.supported ? (
              <>
                <input
                  type="range"
                  min={5}
                  max={100}
                  value={brightness.level}
                  onPointerDown={() => onBrightnessDraggingChange(true)}
                  onPointerUp={() => onBrightnessDraggingChange(false)}
                  onPointerCancel={() => onBrightnessDraggingChange(false)}
                  onChange={(e) => onBrightnessChange(Number(e.target.value))}
                  className="borda-slider flex-1"
                />
                <span className="text-[13px] text-zinc-300 tabular-nums w-10 text-right shrink-0">
                  {brightness.level}%
                </span>
                <span className="w-[15px] shrink-0" />
              </>
            ) : (
              <span className="text-[12.5px] text-zinc-500 truncate">
                Brilho indisponível neste monitor
              </span>
            )}
          </div>
        )}
      </div>

      {/* ── 5. Single-Line Flat Telemetry Strip (CPU · RAM · Net · Battery) ── */}
      {(config.ccShowTelemetry || config.ccShowBattery) && (
        <div className="mt-4 flex items-center justify-between gap-2 text-[12.5px] text-zinc-300 tabular-nums">
          {config.ccShowTelemetry && telemetry && (
            <>
              <span className="flex items-center gap-1">
                <Cpu size={13} weight="bold" className="text-zinc-600" />
                <span>{telemetry.cpuPercent}%</span>
              </span>
              <span className="flex items-center gap-1">
                <Memory size={13} weight="bold" className="text-zinc-600" />
                <span>{telemetry.memUsedGb.toFixed(1)}G</span>
              </span>
              <span className="flex items-center gap-1">
                <ArrowDown size={12} weight="bold" className="text-zinc-600" />
                <span>
                  {network ? formatRate(network.rxBytesPerSec) : "0 B/s"}
                </span>
              </span>
            </>
          )}
          {config.ccShowBattery && (
            <button
              type="button"
              onClick={() =>
                onOpenMsSettings(
                  battery?.hasBattery
                    ? "ms-settings:batterysaver"
                    : "ms-settings:powersleep",
                )
              }
              aria-label="Configurações de bateria"
              className="flex items-center gap-1 text-zinc-300 hover:text-white cursor-pointer transition-colors"
            >
              {!battery?.hasBattery ? (
                <Lightning size={13} weight="bold" className="text-zinc-500" />
              ) : battery.isCharging ? (
                <BatteryCharging
                  size={14}
                  weight="bold"
                  className="text-emerald-400"
                />
              ) : (
                <BatteryHigh size={14} weight="bold" className="text-zinc-500" />
              )}
              <span>{battery?.hasBattery ? `${battery.percent}%` : "AC"}</span>
            </button>
          )}
        </div>
      )}

      {/* Inline Drawers Above Footer: Hidden System Tray OR Power Actions (0px unmount step!) */}
      <CollapsibleDrawer open={drawer === "tray"} spacingClass="pt-3.5">
        <div className="rounded-2xl bg-[#0a0a0d] p-2.5 flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2 px-0.5">
            <span className="text-[12px] text-zinc-400 truncate">
              {hoveredTrayLabel ?? "Esq. abre · Dir. menu nativo"}
            </span>
            <div className="flex items-center gap-2.5 shrink-0">
              <button
                type="button"
                onClick={onRefreshTray}
                aria-label="Atualizar bandeja"
                className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all"
              >
                <ArrowsClockwise size={13} weight="bold" />
              </button>
              <button
                type="button"
                onClick={onOpenNativeTray}
                aria-label="Bandeja nativa"
                className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all"
              >
                <ArrowSquareOut size={13} weight="bold" />
              </button>
            </div>
          </div>

          {trayItems.length === 0 ? (
            <div className="py-2 text-center text-[12.5px] text-zinc-500">
              Nenhum ícone oculto ativo.
            </div>
          ) : (
            <div className="flex flex-wrap gap-2 max-h-[132px] overflow-y-auto borda-scroll px-0.5 py-0.5">
              {trayItems.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  onMouseEnter={() =>
                    setHoveredTrayLabel(item.tooltip || item.name)
                  }
                  onMouseLeave={() => setHoveredTrayLabel(null)}
                  onClick={() => onTrayClick(item, "left", false)}
                  onDoubleClick={() => onTrayClick(item, "left", true)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    onTrayClick(item, "right", false, {
                      x: e.clientX,
                      y: e.clientY,
                    });
                  }}
                  aria-label={item.tooltip || item.name}
                  className="group relative w-7 h-7 flex items-center justify-center cursor-pointer transition-transform hover:scale-110 active:scale-95"
                >
                  {item.iconDataUrl ? (
                    <img
                      src={item.iconDataUrl}
                      alt={item.name}
                      className="w-[18px] h-[18px] aspect-square object-contain"
                    />
                  ) : (
                    <AppWindow
                      size={16}
                      weight="bold"
                      className="text-zinc-400"
                    />
                  )}
                  <span
                    onClick={(e) => {
                      e.stopPropagation();
                      onCloseTray(item);
                    }}
                    aria-label={`Encerrar ${item.name}`}
                    className="opacity-0 group-hover:opacity-100 absolute -top-1 -right-1 w-3.5 h-3.5 rounded-full bg-black text-zinc-400 hover:text-red-400 flex items-center justify-center transition-opacity"
                  >
                    <X size={9} weight="bold" />
                  </span>
                </button>
              ))}
            </div>
          )}
        </div>
      </CollapsibleDrawer>

      <CollapsibleDrawer open={drawer === "power"} spacingClass="pt-3.5">
        <div className="rounded-2xl bg-[#0a0a0d] p-3 flex flex-col gap-2.5">
          <div className="flex items-center justify-between px-0.5">
            <button
              type="button"
              onClick={() => {
                setDrawer(null);
                onPowerAction("lock");
              }}
              className="flex flex-col items-center gap-1 text-zinc-400 hover:text-white active:scale-90 cursor-pointer transition-all"
            >
              <Lock size={16} weight="bold" />
              <span className="text-[11.5px]">Bloquear</span>
            </button>
            <button
              type="button"
              onClick={() => {
                setDrawer(null);
                onPowerAction("sleep");
              }}
              className="flex flex-col items-center gap-1 text-zinc-400 hover:text-white active:scale-90 cursor-pointer transition-all"
            >
              <Moon size={16} weight="bold" />
              <span className="text-[11.5px]">Suspender</span>
            </button>
            <button
              type="button"
              onClick={() => setConfirmPower("restart")}
              className={`flex flex-col items-center gap-1 active:scale-90 cursor-pointer transition-all ${
                confirmPower === "restart"
                  ? "text-amber-300"
                  : "text-zinc-400 hover:text-white"
              }`}
            >
              <ArrowCounterClockwise size={16} weight="bold" />
              <span className="text-[11.5px]">Reiniciar</span>
            </button>
            <button
              type="button"
              onClick={() => setConfirmPower("shutdown")}
              className={`flex flex-col items-center gap-1 active:scale-90 cursor-pointer transition-all ${
                confirmPower === "shutdown"
                  ? "text-red-400"
                  : "text-red-400/80 hover:text-red-300"
              }`}
            >
              <Power size={16} weight="bold" />
              <span className="text-[11.5px]">Desligar</span>
            </button>
            <button
              type="button"
              onClick={onQuitBorda}
              aria-label="Sair do Borda e restaurar taskbar"
              className="flex flex-col items-center gap-1 text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all"
            >
              <SignOut size={16} weight="bold" />
              <span className="text-[11.5px]">Sair</span>
            </button>
          </div>

          {confirmPower && (
            <div className="flex items-center justify-between gap-2 px-2 pt-1">
              <span className="text-[12.5px] text-red-300">
                {confirmPower === "restart"
                  ? "Confirmar reinício?"
                  : "Confirmar desligamento?"}
              </span>
              <div className="flex items-center gap-3 text-[12.5px]">
                <button
                  type="button"
                  onClick={() => setConfirmPower(null)}
                  className="text-zinc-500 hover:text-white cursor-pointer"
                >
                  Não
                </button>
                <button
                  type="button"
                  onClick={() => {
                    const act = confirmPower;
                    setConfirmPower(null);
                    setDrawer(null);
                    onPowerAction(act);
                  }}
                  className="text-red-400 hover:text-red-300 font-semibold cursor-pointer"
                >
                  Sim
                </button>
              </div>
            </div>
          )}
        </div>
      </CollapsibleDrawer>

      {/* ── 6. Footer: Loose Bold Icons (ZERO boxes, ZERO hover backgrounds!) ── */}
      <div className="mt-4 flex items-center justify-between pt-0.5">
        <button
          type="button"
          onClick={() => toggleDrawer("tray")}
          aria-label="Ícones ocultos da bandeja"
          className={`flex items-center gap-1.5 active:scale-95 cursor-pointer transition-all ${
            drawer === "tray"
              ? "text-white"
              : "text-zinc-500 hover:text-white"
          }`}
        >
          <CaretUp
            size={15}
            weight="bold"
            className={`transition-transform duration-200 ${
              drawer === "tray" ? "rotate-180" : ""
            }`}
          />
          <span className="text-[13px] font-medium tabular-nums">
            {trayItems.length}
          </span>
        </button>

        <div className="flex items-center gap-4">
          <button
            type="button"
            onClick={onOpenSettingsWindow}
            aria-label="Personalizar Borda"
            className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all"
          >
            <Sliders size={16} weight="bold" />
          </button>

          {config.ccShowPower && (
            <button
              type="button"
              onClick={() => toggleDrawer("power")}
              aria-label="Energia e Sessão"
              className={`active:scale-90 cursor-pointer transition-all ${
                drawer === "power"
                  ? "text-red-400"
                  : "text-zinc-500 hover:text-white"
              }`}
            >
              <Power size={16} weight="bold" />
            </button>
          )}

          <button
            type="button"
            onClick={onClose}
            aria-label="Fechar"
            className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all"
          >
            <X size={16} weight="bold" />
          </button>
        </div>
      </div>
    </div>
  );
};
