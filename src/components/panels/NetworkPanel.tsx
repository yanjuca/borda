import React from "react";
import {
  ArrowDown,
  ArrowUp,
  ExternalLink,
  Network,
  Wifi,
  WifiOff,
} from "lucide-react";
import type { NetworkState } from "../../types";

interface NetworkPanelProps {
  network: NetworkState | null;
  onOpenSettings: () => void;
}

function formatRate(bytesPerSec: number): string {
  if (bytesPerSec < 1024) return `${bytesPerSec} B/s`;
  const kb = bytesPerSec / 1024;
  if (kb < 1024) return `${kb.toFixed(1)} KB/s`;
  const mb = kb / 1024;
  return `${mb.toFixed(2)} MB/s`;
}

function formatSpeed(mbps: number): string {
  if (!mbps) return "—";
  if (mbps >= 1000) return `${(mbps / 1000).toFixed(mbps % 1000 === 0 ? 0 : 1)} Gbps`;
  return `${mbps} Mbps`;
}

export const NetworkPanel: React.FC<NetworkPanelProps> = ({
  network,
  onOpenSettings,
}) => {
  if (!network) {
    return (
      <div className="w-[280px] p-3 text-[12px] text-zinc-400">
        Verificando rede...
      </div>
    );
  }

  const Icon = !network.connected
    ? WifiOff
    : network.connectionType === "wifi"
      ? Wifi
      : Network;

  return (
    <div className="w-[290px] p-3 flex flex-col gap-3">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2.5 min-w-0">
          <div
            className={`w-8 h-8 rounded-xl flex items-center justify-center shrink-0 ${
              network.connected
                ? "bg-emerald-500/15 text-emerald-400 ring-1 ring-emerald-500/25"
                : "bg-red-500/15 text-red-400 ring-1 ring-red-500/25"
            }`}
          >
            <Icon className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <span className="text-[13px] font-medium text-white truncate">
                {network.adapterName}
              </span>
              <span
                className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                  network.connected ? "bg-emerald-400" : "bg-red-400"
                }`}
              />
            </div>
            <p className="text-[11px] text-zinc-400 truncate">
              {network.description}
            </p>
          </div>
        </div>
      </div>

      {/* Details grid */}
      <div className="grid grid-cols-2 gap-1.5">
        <div className="px-2.5 py-2 rounded-xl bg-white/[0.04] border border-white/[0.06]">
          <span className="text-[10px] uppercase tracking-wider text-zinc-500 block">
            IPv4
          </span>
          <span className="text-[12px] text-zinc-100 font-medium tabular-nums">
            {network.ipv4}
          </span>
        </div>
        <div className="px-2.5 py-2 rounded-xl bg-white/[0.04] border border-white/[0.06]">
          <span className="text-[10px] uppercase tracking-wider text-zinc-500 block">
            Link
          </span>
          <span className="text-[12px] text-zinc-100 font-medium tabular-nums">
            {formatSpeed(network.linkSpeedMbps)}
          </span>
        </div>
      </div>

      {/* Live throughput */}
      <div className="flex items-center justify-between px-2.5 py-2 rounded-xl bg-white/[0.04] border border-white/[0.06]">
        <div className="flex items-center gap-1.5">
          <ArrowDown className="w-3.5 h-3.5 text-sky-400" />
          <span className="text-[11.5px] text-zinc-200 tabular-nums">
            {formatRate(network.rxBytesPerSec)}
          </span>
        </div>
        <div className="h-3 w-px bg-white/[0.08]" />
        <div className="flex items-center gap-1.5">
          <ArrowUp className="w-3.5 h-3.5 text-violet-400" />
          <span className="text-[11.5px] text-zinc-200 tabular-nums">
            {formatRate(network.txBytesPerSec)}
          </span>
        </div>
      </div>

      <button
        type="button"
        onClick={onOpenSettings}
        className="flex items-center justify-center gap-1.5 w-full py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] text-[12px] text-zinc-200 transition-colors cursor-pointer"
      >
        <span>Configurações de Rede</span>
        <ExternalLink className="w-3 h-3 text-zinc-400" />
      </button>
    </div>
  );
};
