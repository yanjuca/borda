import React from "react";
import {
  ArrowDownToLine,
  ArrowLeftToLine,
  ArrowRightToLine,
  ArrowUpToLine,
  Power,
} from "lucide-react";
import type { BarMode, BordaConfig, Edge, PillScale } from "../../types";

interface SettingsPanelProps {
  config: BordaConfig;
  onUpdate: (patch: Partial<BordaConfig>) => void;
  onQuit: () => void;
}

const EDGES: { id: Edge; label: string; Icon: React.FC<{ className?: string }> }[] = [
  { id: "top", label: "Topo", Icon: ArrowUpToLine },
  { id: "bottom", label: "Base", Icon: ArrowDownToLine },
  { id: "left", label: "Esq", Icon: ArrowLeftToLine },
  { id: "right", label: "Dir", Icon: ArrowRightToLine },
];

const ToggleRow: React.FC<{
  label: string;
  desc?: string;
  checked: boolean;
  onChange: (val: boolean) => void;
}> = ({ label, desc, checked, onChange }) => (
  <button
    type="button"
    onClick={() => onChange(!checked)}
    className="flex items-center justify-between gap-3 w-full py-1.5 px-1.5 rounded-lg hover:bg-white/[0.05] text-left cursor-pointer transition-colors"
  >
    <div className="min-w-0">
      <div className="text-[12px] text-zinc-200">{label}</div>
      {desc && <div className="text-[10.5px] text-zinc-500">{desc}</div>}
    </div>
    <div
      className={`w-8 h-[18px] rounded-full p-0.5 transition-colors shrink-0 ${
        checked ? "bg-white" : "bg-white/[0.15]"
      }`}
    >
      <div
        className={`w-3.5 h-3.5 rounded-full transition-transform ${
          checked ? "translate-x-3.5 bg-black" : "translate-x-0 bg-zinc-300"
        }`}
      />
    </div>
  </button>
);

export const SettingsPanel: React.FC<SettingsPanelProps> = ({
  config,
  onUpdate,
  onQuit,
}) => {
  return (
    <div className="w-[320px] p-3 flex flex-col gap-3 max-h-[370px] overflow-y-auto borda-scroll">
      <div className="flex items-center justify-between pb-1.5 border-b border-white/[0.08]">
        <div>
          <span className="text-[13px] font-semibold text-white tracking-tight">
            Borda
          </span>
          <span className="ml-1.5 text-[10px] text-zinc-500">v0.1</span>
        </div>
        <button
          type="button"
          onClick={onQuit}
          title="Fechar Borda e restaurar taskbar do Windows"
          className="flex items-center gap-1 px-2 py-1 rounded-lg bg-red-500/15 hover:bg-red-500/25 text-red-300 text-[11px] transition-colors cursor-pointer"
        >
          <Power className="w-3 h-3" />
          <span>Sair</span>
        </button>
      </div>

      {/* Edge picker */}
      <div className="flex flex-col gap-1.5">
        <span className="text-[10.5px] font-medium uppercase tracking-wider text-zinc-500">
          Posição na Tela
        </span>
        <div className="grid grid-cols-4 gap-1">
          {EDGES.map(({ id, label, Icon }) => {
            const active = config.edge === id;
            return (
              <button
                key={id}
                type="button"
                onClick={() => onUpdate({ edge: id })}
                className={`flex flex-col items-center justify-center gap-1 py-1.5 rounded-lg text-[11px] transition-colors cursor-pointer ${
                  active
                    ? "bg-white text-black font-semibold"
                    : "bg-white/[0.06] text-zinc-300 hover:bg-white/[0.11]"
                }`}
              >
                <Icon className="w-3.5 h-3.5" />
                <span>{label}</span>
              </button>
            );
          })}
        </div>
      </div>

      {/* Mode picker */}
      <div className="flex flex-col gap-1.5">
        <span className="text-[10.5px] font-medium uppercase tracking-wider text-zinc-500">
          Formato
        </span>
        <div className="grid grid-cols-2 gap-1">
          {(
            [
              { id: "pill", label: "Pílula Desacoplada" },
              { id: "docked", label: "Barra Colada" },
            ] as { id: BarMode; label: string }[]
          ).map((m) => (
            <button
              key={m.id}
              type="button"
              onClick={() => onUpdate({ mode: m.id })}
              className={`py-1.5 px-2 rounded-lg text-[11.5px] transition-colors cursor-pointer ${
                config.mode === m.id
                  ? "bg-white text-black font-semibold"
                  : "bg-white/[0.06] text-zinc-300 hover:bg-white/[0.11]"
              }`}
            >
              {m.label}
            </button>
          ))}
        </div>
      </div>

      {/* Scale & Magnification */}
      <div className="flex flex-col gap-2 pt-1.5 border-t border-white/[0.08]">
        <div className="flex items-center justify-between">
          <span className="text-[11.5px] text-zinc-300">Tamanho dos ícones</span>
          <div className="flex gap-1">
            {(
              [
                { id: "compact", label: "Compacto" },
                { id: "normal", label: "Normal" },
              ] as { id: PillScale; label: string }[]
            ).map((s) => (
              <button
                key={s.id}
                type="button"
                onClick={() => onUpdate({ pillScale: s.id })}
                className={`px-2 py-0.5 rounded-md text-[11px] cursor-pointer transition-colors ${
                  config.pillScale === s.id
                    ? "bg-white text-black font-medium"
                    : "bg-white/[0.06] text-zinc-400 hover:text-white"
                }`}
              >
                {s.label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex flex-col gap-1">
          <div className="flex items-center justify-between text-[11.5px]">
            <span className="text-zinc-300">Magnificação no hover</span>
            <span className="text-zinc-500 tabular-nums">
              {Math.round(config.magnification * 100)}%
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={100}
            value={Math.round(config.magnification * 100)}
            onChange={(e) =>
              onUpdate({ magnification: Number(e.target.value) / 100 })
            }
            className="borda-slider w-full"
          />
        </div>
      </div>

      {/* Toggles */}
      <div className="flex flex-col gap-0.5 pt-1.5 border-t border-white/[0.08]">
        <ToggleRow
          label="Intellihide (KDE Dodge)"
          desc="Esconde pílula ao maximizar janelas"
          checked={config.intellihide}
          onChange={(v) => onUpdate({ intellihide: v })}
        />
        <ToggleRow
          label="Ocultar em tela cheia"
          desc="Desativa a barra em jogos e vídeos"
          checked={config.hideInFullscreen}
          onChange={(v) => onUpdate({ hideInFullscreen: v })}
        />
        <ToggleRow
          label="Substituir taskbar do Windows"
          desc="Oculta a barra nativa enquanto o Borda roda"
          checked={config.hideNativeTaskbar}
          onChange={(v) => onUpdate({ hideNativeTaskbar: v })}
        />
        <ToggleRow
          label="Iniciar com o Windows"
          checked={config.autostart}
          onChange={(v) => onUpdate({ autostart: v })}
        />
      </div>
    </div>
  );
};
