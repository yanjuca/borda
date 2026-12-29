import React from "react";
import {
  Check,
  Headphones,
  Volume1,
  Volume2,
  VolumeX,
  AppWindow,
} from "lucide-react";
import type { AudioState } from "../../types";

interface VolumePanelProps {
  audio: AudioState | null;
  onMasterVolume: (vol: number) => void;
  onMasterMute: (muted: boolean) => void;
  onAppVolume: (pid: number, vol: number) => void;
  onAppMute: (pid: number, muted: boolean) => void;
  onSelectDevice: (deviceId: string) => void;
  onDraggingChange: (dragging: boolean) => void;
}

export const VolumePanel: React.FC<VolumePanelProps> = ({
  audio,
  onMasterVolume,
  onMasterMute,
  onAppVolume,
  onAppMute,
  onSelectDevice,
  onDraggingChange,
}) => {
  if (!audio) {
    return (
      <div className="w-[310px] p-3 text-[12px] text-zinc-400">
        Carregando áudio...
      </div>
    );
  }

  if (audio.devices.length === 0) {
    return (
      <div className="w-[310px] p-4 flex items-center gap-2.5 text-[12px] text-zinc-400">
        <VolumeX className="w-4 h-4 text-zinc-500 shrink-0" />
        <span>Nenhum dispositivo de saída de áudio conectado.</span>
      </div>
    );
  }

  const masterPct = Math.round(audio.masterVolume * 100);
  const MasterIcon =
    audio.masterMuted || masterPct === 0
      ? VolumeX
      : masterPct < 50
        ? Volume1
        : Volume2;

  return (
    <div className="w-[320px] max-h-[375px] overflow-y-auto borda-scroll p-3 flex flex-col gap-3">
      {/* Master volume */}
      <div className="flex flex-col gap-2">
        <div className="flex items-center justify-between">
          <span className="text-[11px] font-medium uppercase tracking-wider text-zinc-500">
            Volume Geral
          </span>
          <span className="text-[12px] font-medium text-zinc-200 tabular-nums">
            {audio.masterMuted ? "Mudo" : `${masterPct}%`}
          </span>
        </div>

        <div className="flex items-center gap-2.5">
          <button
            type="button"
            onClick={() => onMasterMute(!audio.masterMuted)}
            aria-label={audio.masterMuted ? "Desmutar" : "Mutar"}
            className={`p-1.5 rounded-lg transition-colors cursor-pointer ${
              audio.masterMuted
                ? "bg-red-500/20 text-red-300 hover:bg-red-500/30"
                : "bg-white/[0.08] text-zinc-100 hover:bg-white/[0.14]"
            }`}
          >
            <MasterIcon className="w-4 h-4" />
          </button>

          <input
            type="range"
            min={0}
            max={100}
            value={audio.masterMuted ? 0 : masterPct}
            onPointerDown={() => onDraggingChange(true)}
            onPointerUp={() => onDraggingChange(false)}
            onPointerCancel={() => onDraggingChange(false)}
            onChange={(e) => onMasterVolume(Number(e.target.value) / 100)}
            className="borda-slider flex-1"
          />
        </div>
      </div>

      {/* Output devices */}
      <div className="flex flex-col gap-1.5 pt-2 border-t border-white/[0.08]">
        <div className="flex items-center gap-1.5 text-[11px] font-medium uppercase tracking-wider text-zinc-500">
          <Headphones className="w-3 h-3" />
          <span>Saída de Áudio</span>
        </div>
        <div className="flex flex-col gap-0.5 max-h-[108px] overflow-y-auto borda-scroll">
          {audio.devices.map((dev) => (
            <button
              key={dev.id}
              type="button"
              onClick={() => onSelectDevice(dev.id)}
              className={`flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-left text-[12px] transition-colors cursor-pointer ${
                dev.isDefault
                  ? "bg-white/[0.12] text-white font-medium"
                  : "text-zinc-400 hover:bg-white/[0.06] hover:text-zinc-200"
              }`}
            >
              <span className="truncate">{dev.name}</span>
              {dev.isDefault && (
                <Check className="w-3.5 h-3.5 text-white shrink-0" />
              )}
            </button>
          ))}
        </div>
      </div>

      {/* Per-app audio mixer */}
      {audio.sessions.length > 0 && (
        <div className="flex flex-col gap-2 pt-2 border-t border-white/[0.08]">
          <span className="text-[11px] font-medium uppercase tracking-wider text-zinc-500">
            Mixer por Aplicativo
          </span>
          <div className="flex flex-col gap-2 max-h-[124px] overflow-y-auto borda-scroll pr-0.5">
            {audio.sessions.map((s) => {
              const pct = Math.round(s.volume * 100);
              return (
                <div key={s.pid} className="flex flex-col gap-1">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5 min-w-0">
                      {s.iconDataUrl ? (
                        <img
                          src={s.iconDataUrl}
                          alt={s.name}
                          className="w-3.5 h-3.5 object-contain shrink-0"
                        />
                      ) : (
                        <AppWindow className="w-3.5 h-3.5 text-zinc-400 shrink-0" />
                      )}
                      <span className="text-[11.5px] text-zinc-200 truncate">
                        {s.name}
                      </span>
                    </div>
                    <span className="text-[11px] text-zinc-500 tabular-nums shrink-0">
                      {s.muted ? "Mudo" : `${pct}%`}
                    </span>
                  </div>

                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => onAppMute(s.pid, !s.muted)}
                      className={`p-1 rounded-md transition-colors cursor-pointer ${
                        s.muted
                          ? "text-red-400 bg-red-500/15"
                          : "text-zinc-400 hover:text-white hover:bg-white/[0.08]"
                      }`}
                    >
                      {s.muted || pct === 0 ? (
                        <VolumeX className="w-3 h-3" />
                      ) : (
                        <Volume2 className="w-3 h-3" />
                      )}
                    </button>
                    <input
                      type="range"
                      min={0}
                      max={100}
                      value={s.muted ? 0 : pct}
                      onPointerDown={() => onDraggingChange(true)}
                      onPointerUp={() => onDraggingChange(false)}
                      onPointerCancel={() => onDraggingChange(false)}
                      onChange={(e) =>
                        onAppVolume(s.pid, Number(e.target.value) / 100)
                      }
                      className="borda-slider flex-1"
                    />
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
};
