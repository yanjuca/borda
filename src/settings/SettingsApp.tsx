import React, { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ArrowCounterClockwise,
  ArrowLineDown,
  ArrowLineLeft,
  ArrowLineRight,
  ArrowLineUp,
  ArrowSquareOut,
  ArrowsClockwise,
  Check,
  Clock,
  DownloadSimple,
  Info,
  Minus,
  Palette,
  Power,
  Sliders,
  SlidersHorizontal,
  Stack,
  X,
} from "@phosphor-icons/react";
import { api } from "../api";
import { AbyssBackdrop } from "../components/AbyssBackdrop";
import { ACCENT_SWATCHES, THEME_PRESETS, applyThemeCssVars } from "../theme";
import {
  checkForBordaUpdate,
  type UpdateCheckResult,
} from "../utils/updates";
import {
  DEFAULT_CONFIG,
  type BarMode,
  type BordaConfig,
  type Edge,
  type PillScale,
} from "../types";

type SectionId =
  | "general"
  | "appearance"
  | "bar"
  | "control-center"
  | "about";

const SECTIONS: {
  id: SectionId;
  label: string;
  renderIcon: (active: boolean) => React.ReactNode;
}[] = [
  {
    id: "general",
    label: "Geral e Posição",
    renderIcon: (a) => <Stack size={16} weight={a ? "fill" : "regular"} />,
  },
  {
    id: "appearance",
    label: "Aparência e Tema",
    renderIcon: (a) => <Palette size={16} weight={a ? "fill" : "regular"} />,
  },
  {
    id: "bar",
    label: "Barra e Relógio",
    renderIcon: (a) => <Clock size={16} weight={a ? "fill" : "regular"} />,
  },
  {
    id: "control-center",
    label: "Control Center",
    renderIcon: (a) => (
      <SlidersHorizontal size={16} weight={a ? "fill" : "regular"} />
    ),
  },
  {
    id: "about",
    label: "Sistema e Sobre",
    renderIcon: (a) => <Info size={16} weight={a ? "fill" : "regular"} />,
  },
];

const EDGES: {
  id: Edge;
  label: string;
  renderIcon: () => React.ReactNode;
}[] = [
  { id: "top", label: "Topo", renderIcon: () => <ArrowLineUp size={15} /> },
  { id: "bottom", label: "Base", renderIcon: () => <ArrowLineDown size={15} /> },
  {
    id: "left",
    label: "Esquerda",
    renderIcon: () => <ArrowLineLeft size={15} />,
  },
  {
    id: "right",
    label: "Direita",
    renderIcon: () => <ArrowLineRight size={15} />,
  },
];

const ToggleCard: React.FC<{
  label: string;
  desc?: string;
  checked: boolean;
  onChange: (val: boolean) => void;
}> = ({ label, desc, checked, onChange }) => (
  <button
    type="button"
    onClick={() => onChange(!checked)}
    className="borda-card-interactive rounded-2xl px-4 py-3 flex items-center justify-between gap-4 w-full text-left cursor-pointer"
  >
    <div className="min-w-0">
      <div className="text-[14.5px] font-medium text-zinc-100">{label}</div>
      {desc && (
        <div className="text-[13px] text-zinc-400 mt-0.5 leading-snug">
          {desc}
        </div>
      )}
    </div>
    <div
      style={checked ? { backgroundColor: "var(--borda-accent)" } : undefined}
      className={`w-10 h-[22px] rounded-full p-0.5 transition-colors shrink-0 ${
        checked ? "" : "bg-[#1d1d22]"
      }`}
    >
      <div
        className={`w-[18px] h-[18px] rounded-full shadow-sm transition-transform ${
          checked
            ? "translate-x-[18px] bg-black"
            : "translate-x-0 bg-zinc-400"
        }`}
      />
    </div>
  </button>
);

const SliderCard: React.FC<{
  label: string;
  desc?: string;
  valueLabel: string;
  min: number;
  max: number;
  step?: number;
  value: number;
  onChange: (val: number) => void;
}> = ({ label, desc, valueLabel, min, max, step = 1, value, onChange }) => (
  <div className="borda-card rounded-2xl px-4 py-3 flex flex-col gap-2.5">
    <div className="flex items-center justify-between gap-3">
      <div>
        <div className="text-[14.5px] font-medium text-zinc-100">{label}</div>
        {desc && (
          <div className="text-[13px] text-zinc-400 mt-0.5">{desc}</div>
        )}
      </div>
      <span className="text-[13px] font-semibold text-white tabular-nums px-2.5 py-0.5 rounded-lg bg-black border border-[#1d1d22]">
        {valueLabel}
      </span>
    </div>
    <input
      type="range"
      min={min}
      max={max}
      step={step}
      value={value}
      onChange={(e) => onChange(Number(e.target.value))}
      className="borda-slider w-full"
    />
  </div>
);

export const SettingsApp: React.FC = () => {
  const [config, setConfig] = useState<BordaConfig>(DEFAULT_CONFIG);
  const [activeSection, setActiveSection] = useState<SectionId>("general");
  const [configPath, setConfigPath] = useState<string>("");
  const [appVersion, setAppVersion] = useState<string>("0.1.1");
  const [savedPulse, setSavedPulse] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(
    null,
  );

  const saveTimerRef = useRef<number | null>(null);
  const pulseTimerRef = useRef<number | null>(null);

  const handleCheckUpdate = useCallback(
    async (ver?: string) => {
      setCheckingUpdate(true);
      try {
        const current =
          ver ?? (await api.getAppVersion().catch(() => appVersion));
        const res = await checkForBordaUpdate(current);
        setUpdateResult(res);
      } finally {
        setCheckingUpdate(false);
      }
    },
    [appVersion],
  );

  useEffect(() => {
    document.body.style.background = "rgb(var(--borda-surface-rgb))";
    let mounted = true;
    let unlisten: (() => void) | null = null;

    (async () => {
      unlisten = await api.onConfig((cfg) => {
        if (!mounted) return;
        if (saveTimerRef.current === null) {
          setConfig(cfg);
        }
      });

      api
        .getConfig()
        .then((cfg) => {
          if (!mounted) return;
          setConfig(cfg);
          api
            .getAppVersion()
            .then((ver) => {
              if (!mounted) return;
              setAppVersion(ver);
              if (cfg.checkUpdatesOnStartup) {
                checkForBordaUpdate(ver)
                  .then((res) => mounted && setUpdateResult(res))
                  .catch(() => {});
              }
            })
            .catch(() => {});
        })
        .catch(() => {});
      api
        .getConfigPath()
        .then((p) => mounted && setConfigPath(p))
        .catch(() => {});
    })();

    return () => {
      mounted = false;
      unlisten?.();
      if (saveTimerRef.current !== null) window.clearTimeout(saveTimerRef.current);
      if (pulseTimerRef.current !== null) window.clearTimeout(pulseTimerRef.current);
    };
  }, []);

  useEffect(() => {
    applyThemeCssVars(config);
  }, [config]);

  const flashSaved = useCallback(() => {
    setSavedPulse(true);
    if (pulseTimerRef.current !== null) {
      window.clearTimeout(pulseTimerRef.current);
    }
    pulseTimerRef.current = window.setTimeout(() => {
      setSavedPulse(false);
    }, 1200);
  }, []);

  const update = useCallback(
    (patch: Partial<BordaConfig>, debounce = false) => {
      setConfig((prev) => {
        const next = { ...prev, ...patch };
        if (saveTimerRef.current !== null) {
          window.clearTimeout(saveTimerRef.current);
          saveTimerRef.current = null;
        }
        if (debounce) {
          saveTimerRef.current = window.setTimeout(() => {
            saveTimerRef.current = null;
            api
              .updateConfig(next)
              .then(() => flashSaved())
              .catch(() => {});
          }, 120);
        } else {
          api
            .updateConfig(next)
            .then((saved) => {
              setConfig(saved);
              flashSaved();
            })
            .catch(() => {});
        }
        return next;
      });
    },
    [flashSaved],
  );

  return (
    <div
      style={{
        background: "rgb(var(--borda-surface-rgb))",
        border: "1px solid var(--borda-border)",
      }}
      className="relative borda-abyss-bg w-full h-full flex flex-col text-zinc-100 select-none overflow-hidden"
    >
      <AbyssBackdrop />
      {/* ── Custom Draggable Titlebar ── */}
      <div
        data-tauri-drag-region
        style={{
          background: "rgb(var(--borda-sidebar-rgb))",
        }}
        className="h-12 px-4 flex items-center justify-between shrink-0"
      >
        <div
          data-tauri-drag-region
          className="flex items-center gap-2.5 pointer-events-none"
        >
          <div className="w-6 h-6 rounded-lg borda-accent-solid flex items-center justify-center">
            <Sliders size={14} weight="bold" />
          </div>
          <span className="font-display text-[22px] leading-none text-white">
            Borda
          </span>
          <span className="text-[13px] text-zinc-400">Personalização</span>
        </div>

        <div className="flex items-center gap-2">
          <span
            className={`text-[12.5px] px-2.5 py-0.5 rounded-full transition-opacity duration-200 ${
              savedPulse
                ? "opacity-100 bg-emerald-500/15 text-emerald-300"
                : "opacity-0"
            }`}
          >
            Aplicado ao vivo
          </span>

          <button
            type="button"
            onClick={() => getCurrentWindow().minimize().catch(() => {})}
            aria-label="Minimizar"
            className="w-8 h-7 rounded-lg flex items-center justify-center text-zinc-400 hover:text-white hover:bg-white/[0.06] cursor-pointer transition-colors"
          >
            <Minus size={14} />
          </button>
          <button
            type="button"
            onClick={() => getCurrentWindow().close().catch(() => {})}
            aria-label="Fechar"
            className="w-8 h-7 rounded-lg flex items-center justify-center text-zinc-400 hover:text-white hover:bg-red-500/80 cursor-pointer transition-colors"
          >
            <X size={14} />
          </button>
        </div>
      </div>

      {/* ── Main Split Workspace ── */}
      <div className="flex-1 flex min-h-0">
        <aside
          style={{
            background: "rgb(var(--borda-sidebar-rgb))",
          }}
          className="w-[218px] shrink-0 p-3 flex flex-col justify-between gap-4"
        >
          <nav className="flex flex-col gap-1">
            {SECTIONS.map(({ id, label, renderIcon }) => {
              const active = activeSection === id;
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => setActiveSection(id)}
                  className={`flex items-center gap-2.5 px-3 py-2.5 rounded-xl text-[14px] font-medium transition-colors cursor-pointer text-left ${
                    active
                      ? "borda-accent-solid"
                      : "text-zinc-400 hover:text-white hover:bg-white/[0.05]"
                  }`}
                >
                  {renderIcon(active)}
                  <span className="truncate">{label}</span>
                </button>
              );
            })}
          </nav>

          <div className="borda-card rounded-2xl p-3 flex flex-col gap-2">
            <div className="flex items-center justify-between text-[12.5px] text-zinc-400 px-0.5">
              <span>Formato ativo</span>
              <span className="text-zinc-200 font-medium">
                {config.mode === "pill" ? "Pílula" : "Barra Colada"}
              </span>
            </div>
            <button
              type="button"
              onClick={() =>
                update({ mode: config.mode === "pill" ? "docked" : "pill" })
              }
              className="w-full py-2 px-2.5 rounded-xl bg-black border border-[#1f1f25] hover:border-[#32323c] text-[13px] font-medium text-zinc-100 cursor-pointer transition-colors"
            >
              Alternar para {config.mode === "pill" ? "Barra Colada" : "Pílula"}
            </button>
          </div>
        </aside>

        <main className="flex-1 min-w-0 overflow-y-auto borda-scroll px-7 py-6">
          <div className="max-w-[580px] flex flex-col gap-5">
            {activeSection === "general" && (
              <>
                <div>
                  <h1 className="font-display text-[30px] leading-none text-white">
                    Geral e Posição
                  </h1>
                  <p className="text-[14px] text-zinc-400 mt-1.5">
                    Defina onde o Borda fica ancorado e como ele substitui a
                    taskbar e os atalhos do Windows.
                  </p>
                </div>

                <div className="borda-card rounded-2xl p-4 flex flex-col gap-3">
                  <div className="text-[14.5px] font-medium text-zinc-100">
                    Borda da Tela
                  </div>

                  <div className="relative h-[132px] rounded-2xl bg-black border border-[#19191e] overflow-hidden flex items-center justify-center">
                    <div className="text-[12.5px] text-zinc-500">
                      Prévia de ancoragem (
                      {config.mode === "pill" ? "Pílula" : "Barra Colada"})
                    </div>
                    <div
                      style={{
                        background: "var(--borda-accent)",
                        borderRadius: config.mode === "pill" ? "999px" : "2px",
                      }}
                      className={`absolute transition-all duration-200 ${
                        config.edge === "bottom"
                          ? config.mode === "pill"
                            ? "bottom-2.5 left-1/2 -translate-x-1/2 w-40 h-3"
                            : "bottom-0 left-0 right-0 h-3"
                          : config.edge === "top"
                            ? config.mode === "pill"
                              ? "top-2.5 left-1/2 -translate-x-1/2 w-40 h-3"
                              : "top-0 left-0 right-0 h-3"
                            : config.edge === "left"
                              ? config.mode === "pill"
                                ? "left-2.5 top-1/2 -translate-y-1/2 h-20 w-3"
                                : "left-0 top-0 bottom-0 w-3"
                              : config.mode === "pill"
                                ? "right-2.5 top-1/2 -translate-y-1/2 h-20 w-3"
                                : "right-0 top-0 bottom-0 w-3"
                      }`}
                    />
                  </div>

                  <div className="grid grid-cols-4 gap-2">
                    {EDGES.map(({ id, label, renderIcon }) => {
                      const active = config.edge === id;
                      return (
                        <button
                          key={id}
                          type="button"
                          onClick={() => update({ edge: id })}
                          className={`flex items-center justify-center gap-1.5 py-2 px-3 rounded-xl text-[13.5px] font-medium transition-colors cursor-pointer ${
                            active
                              ? "borda-accent-solid"
                              : "bg-black border border-[#1d1d22] text-zinc-300 hover:border-[#2e2e36] hover:text-white"
                          }`}
                        >
                          {renderIcon()}
                          <span>{label}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="borda-card rounded-2xl p-4 flex flex-col gap-3">
                  <div className="text-[14.5px] font-medium text-zinc-100">
                    Formato da Barra
                  </div>
                  <div className="grid grid-cols-2 gap-2.5">
                    {(
                      [
                        {
                          id: "pill",
                          title: "Pílula Desacoplada",
                          desc: "Ilha flutuante compacta com Intellihide automático.",
                        },
                        {
                          id: "docked",
                          title: "Barra Colada",
                          desc: "Ponta a ponta na borda reservando área de trabalho.",
                        },
                      ] as { id: BarMode; title: string; desc: string }[]
                    ).map((m) => {
                      const active = config.mode === m.id;
                      return (
                        <button
                          key={m.id}
                          type="button"
                          onClick={() => update({ mode: m.id })}
                          className={`p-3.5 rounded-2xl text-left transition-colors cursor-pointer ${
                            active
                              ? "borda-accent-tile"
                              : "bg-black border border-[#19191e] hover:border-[#2a2a32]"
                          }`}
                        >
                          <div className="text-[14.5px] font-semibold text-white">
                            {m.title}
                          </div>
                          <div className="text-[13px] text-zinc-400 mt-1 leading-snug">
                            {m.desc}
                          </div>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="flex flex-col gap-2">
                  <ToggleCard
                    label="Intellihide (KDE Dodge)"
                    desc="Oculta a pílula quando uma janela encosta na borda ou maximiza"
                    checked={config.intellihide}
                    onChange={(v) => update({ intellihide: v })}
                  />
                  <ToggleCard
                    label="Ocultar em tela cheia"
                    desc="Some automaticamente em jogos e vídeos em tela cheia"
                    checked={config.hideInFullscreen}
                    onChange={(v) => update({ hideInFullscreen: v })}
                  />
                  <ToggleCard
                    label="Substituir taskbar do Windows"
                    desc="Suprime a taskbar nativa em 0 ms, registra AppBar oficial e assume a bandeja"
                    checked={config.hideNativeTaskbar}
                    onChange={(v) => update({ hideNativeTaskbar: v })}
                  />
                  <ToggleCard
                    label="Command Palette na tecla Win"
                    desc="Abre o lançador do Borda ao tocar Win isolado (mantém Win+E, Win+D, Win+Shift+S e demais atalhos intactos)"
                    checked={config.launcherEnabled}
                    onChange={(v) => update({ launcherEnabled: v })}
                  />
                  {config.launcherEnabled && (
                    <div className="borda-card rounded-2xl p-4 flex flex-col gap-2.5">
                      <div className="text-[14.5px] font-medium text-zinc-100">
                        Estilo da Command Palette
                      </div>
                      <div className="grid grid-cols-2 gap-2">
                        {(
                          [
                            {
                              id: "welded",
                              title: "Soldada na barra",
                              desc: "Nasce grudada no Borda e flutua no centro quando a barra estiver oculta.",
                            },
                            {
                              id: "floating",
                              title: "Flutuante no centro",
                              desc: "Abre sempre centralizada na tela, estilo Raycast.",
                            },
                          ] as const
                        ).map((opt) => {
                          const active = config.launcherMode === opt.id;
                          return (
                            <button
                              key={opt.id}
                              type="button"
                              onClick={() => update({ launcherMode: opt.id })}
                              className={`p-3 rounded-xl text-left transition-colors cursor-pointer ${
                                active
                                  ? "borda-accent-tile"
                                  : "bg-black border border-[#19191e] hover:border-[#2a2a32]"
                              }`}
                            >
                              <div className="text-[14px] font-semibold text-white">
                                {opt.title}
                              </div>
                              <div className="text-[12.5px] text-zinc-400 mt-0.5 leading-snug">
                                {opt.desc}
                              </div>
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  )}
                  <ToggleCard
                    label="Histórico do Clipboard (Win+V)"
                    desc="Salva textos e imagens copiadas (ignora senhas automaticamente) e cola com Enter ao pressionar Win+V"
                    checked={config.clipboardHistoryEnabled}
                    onChange={(v) => update({ clipboardHistoryEnabled: v })}
                  />
                  <ToggleCard
                    label="Substituir atalhos nativos (Win+A, Win+N, Win+1..9)"
                    desc="Abre Control Center com Win+A, Notificações com Win+N e foca apps com Win+1..9"
                    checked={config.overrideHotkeys}
                    onChange={(v) => update({ overrideHotkeys: v })}
                  />
                  <ToggleCard
                    label="Iniciar com o Windows"
                    desc="Registra o Borda na inicialização da sua conta"
                    checked={config.autostart}
                    onChange={(v) => update({ autostart: v })}
                  />
                </div>

                <SliderCard
                  label="Atraso das miniaturas no hover"
                  desc="Tempo com o mouse sobre um app agrupado antes de exibir as prévias"
                  valueLabel={`${config.hoverPreviewDelayMs} ms`}
                  min={150}
                  max={1000}
                  step={25}
                  value={config.hoverPreviewDelayMs}
                  onChange={(v) => update({ hoverPreviewDelayMs: v }, true)}
                />
              </>
            )}

            {activeSection === "appearance" && (
              <>
                <div>
                  <h1 className="font-display text-[30px] leading-none text-white">
                    Aparência e Tema
                  </h1>
                  <p className="text-[12.5px] text-zinc-400 mt-1.5">
                    OLED puro por padrão com tipografia Rubik &amp;
                    Instrument Sans e ícones Phosphor.
                  </p>
                </div>

                <div className="flex flex-col gap-2.5">
                  <div className="text-[13px] font-medium text-zinc-200">
                    Paleta de Superfície
                  </div>
                  <div className="grid grid-cols-2 gap-2.5">
                    {THEME_PRESETS.map((preset) => {
                      const active = config.themePreset === preset.id;
                      return (
                        <button
                          key={preset.id}
                          type="button"
                          onClick={() =>
                            update({
                              themePreset: preset.id,
                              accentColor: preset.defaultAccent,
                            })
                          }
                          className={`p-3.5 rounded-2xl text-left flex flex-col gap-2 cursor-pointer transition-colors ${
                            active
                              ? "borda-accent-tile"
                              : "borda-card-interactive"
                          }`}
                        >
                          <div className="flex items-center justify-between gap-2">
                            <span className="font-display text-[19px] leading-none text-white">
                              {preset.name}
                            </span>
                            <div className="flex items-center gap-1">
                              {preset.previewSwatches.map((hex, i) => (
                                <span
                                  key={i}
                                  style={{ backgroundColor: hex }}
                                  className="w-3.5 h-3.5 rounded-full border border-white/20"
                                />
                              ))}
                            </div>
                          </div>
                          <span className="text-[12.5px] text-zinc-400 leading-snug">
                            {preset.description}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="borda-card rounded-2xl p-4 flex flex-col gap-3">
                  <div className="flex items-center justify-between">
                    <div>
                      <div className="text-[14.5px] font-medium text-zinc-100">
                        Cor de Destaque
                      </div>
                      <div className="text-[13px] text-zinc-400 mt-0.5">
                        Usada em estados ativos, sliders, seleção e indicadores
                      </div>
                    </div>
                    <label className="flex items-center gap-2 px-2.5 py-1.5 rounded-xl bg-black border border-[#1f1f25] hover:border-[#32323c] cursor-pointer text-[13px] tabular-nums">
                      <span
                        style={{ backgroundColor: config.accentColor }}
                        className="w-3.5 h-3.5 rounded-full border border-white/20"
                      />
                      <span>{config.accentColor.toUpperCase()}</span>
                      <input
                        type="color"
                        value={config.accentColor}
                        onChange={(e) =>
                          update({ accentColor: e.target.value }, true)
                        }
                        className="sr-only"
                      />
                    </label>
                  </div>

                  <div className="flex items-center gap-2 flex-wrap">
                    {ACCENT_SWATCHES.map((sw) => {
                      const active =
                        config.accentColor.toLowerCase() ===
                        sw.hex.toLowerCase();
                      return (
                        <button
                          key={sw.hex}
                          type="button"
                          title={sw.name}
                          onClick={() => update({ accentColor: sw.hex })}
                          style={{ backgroundColor: sw.hex }}
                          className={`w-7 h-7 rounded-full flex items-center justify-center cursor-pointer transition-transform hover:scale-110 ${
                            active
                              ? "ring-2 ring-white ring-offset-2 ring-offset-black"
                              : ""
                          }`}
                        >
                          {active && <Check size={13} className="text-black" />}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="borda-card rounded-2xl p-4 flex flex-col gap-3">
                  <div className="text-[14.5px] font-medium text-zinc-100">
                    Tamanho dos Ícones
                  </div>
                  <div className="grid grid-cols-3 gap-2">
                    {(
                      [
                        { id: "compact", label: "Compacto" },
                        { id: "normal", label: "Normal" },
                        { id: "comfortable", label: "Confortável" },
                      ] as { id: PillScale; label: string }[]
                    ).map((s) => (
                      <button
                        key={s.id}
                        type="button"
                        onClick={() => update({ pillScale: s.id })}
                        className={`py-2 px-3 rounded-xl text-[13.5px] font-medium cursor-pointer transition-colors ${
                          config.pillScale === s.id
                            ? "borda-accent-solid"
                            : "bg-black border border-[#1d1d22] text-zinc-300 hover:border-[#2e2e36]"
                        }`}
                      >
                        {s.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="flex flex-col gap-2.5">
                  <SliderCard
                    label="Opacidade da Superfície"
                    valueLabel={`${Math.round(config.surfaceOpacity * 100)}%`}
                    min={65}
                    max={100}
                    value={Math.round(config.surfaceOpacity * 100)}
                    onChange={(v) => update({ surfaceOpacity: v / 100 }, true)}
                  />
                  <SliderCard
                    label="Arredondamento dos Cantos"
                    valueLabel={`${config.cornerRadius} px`}
                    min={8}
                    max={28}
                    value={config.cornerRadius}
                    onChange={(v) => update({ cornerRadius: v }, true)}
                  />
                  <SliderCard
                    label="Margem Flutuante (Modo Pílula)"
                    valueLabel={`${config.floatingMargin} px`}
                    min={4}
                    max={24}
                    value={config.floatingMargin}
                    onChange={(v) => update({ floatingMargin: v }, true)}
                  />
                  <SliderCard
                    label="Magnificação no Hover"
                    desc="Onda suave de ampliação ao deslizar pelos ícones"
                    valueLabel={`${Math.round(config.magnification * 100)}%`}
                    min={0}
                    max={100}
                    value={Math.round(config.magnification * 100)}
                    onChange={(v) => update({ magnification: v / 100 }, true)}
                  />
                </div>
              </>
            )}

            {activeSection === "bar" && (
              <>
                <div>
                  <h1 className="font-display text-[30px] leading-none text-white">
                    Barra e Relógio
                  </h1>
                  <p className="text-[14px] text-zinc-400 mt-1.5">
                    Configure as extremidades da barra, o formato do relógio e o
                    indicador de apps abertos.
                  </p>
                </div>

                <div className="flex flex-col gap-2">
                  <ToggleCard
                    label="Inverter extremidades da barra"
                    desc="Troca a posição do botão de Data/Hora com o botão do Control Center"
                    checked={config.swapBarEnds}
                    onChange={(v) => update({ swapBarEnds: v })}
                  />
                  <ToggleCard
                    label="Exibir data junto ao relógio"
                    desc="Mostra dia da semana e data compacta no botão de relógio"
                    checked={config.showClockDate}
                    onChange={(v) => update({ showClockDate: v })}
                  />
                  <ToggleCard
                    label="Relógio em formato 24 horas"
                    desc="Desative para usar AM/PM"
                    checked={config.clock24h}
                    onChange={(v) => update({ clock24h: v })}
                  />
                  <ToggleCard
                    label="Mostrar segundos no relógio"
                    desc="Exibe segundos quando a barra estiver na horizontal"
                    checked={config.showClockSeconds}
                    onChange={(v) => update({ showClockSeconds: v })}
                  />
                </div>

                <div className="borda-card rounded-2xl p-4 flex flex-col gap-3">
                  <div className="text-[14.5px] font-medium text-zinc-100">
                    Estilo do Indicador de App Aberto
                  </div>
                  <div className="grid grid-cols-3 gap-2">
                    {[
                      { id: "pill", label: "Pílula" },
                      { id: "dot", label: "Ponto" },
                      { id: "bar", label: "Barra Fina" },
                    ].map((st) => (
                      <button
                        key={st.id}
                        type="button"
                        onClick={() => update({ indicatorStyle: st.id })}
                        className={`py-2.5 px-3 rounded-xl text-[13.5px] font-medium cursor-pointer transition-colors ${
                          config.indicatorStyle === st.id
                            ? "borda-accent-solid"
                            : "bg-black border border-[#1d1d22] text-zinc-300 hover:border-[#2e2e36]"
                        }`}
                      >
                        {st.label}
                      </button>
                    ))}
                  </div>
                </div>
              </>
            )}

            {activeSection === "control-center" && (
              <>
                <div>
                  <h1 className="font-display text-[30px] leading-none text-white">
                    Control Center
                  </h1>
                  <p className="text-[14px] text-zinc-400 mt-1.5">
                    Personalize a navegação por abas e quais controles rápidos
                    aparecem no painel (Win + A).
                  </p>
                </div>

                <div className="borda-card rounded-2xl p-4 flex flex-col gap-3">
                  <div className="text-[14.5px] font-medium text-zinc-100">
                    Orientação dos Painéis
                  </div>
                  <div className="grid grid-cols-3 gap-2">
                    {[
                      { id: "auto", label: "Automático" },
                      { id: "horizontal", label: "Horizontal" },
                      { id: "vertical", label: "Vertical" },
                    ].map((m) => (
                      <button
                        key={m.id}
                        type="button"
                        onClick={() => update({ panelLayout: m.id })}
                        className={`py-2 px-3 rounded-xl text-[13.5px] font-medium cursor-pointer transition-colors ${
                          (config.panelLayout || "auto") === m.id
                            ? "borda-accent-solid"
                            : "bg-black border border-[#1d1d22] text-zinc-300 hover:border-[#2e2e36]"
                        }`}
                      >
                        {m.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="borda-card rounded-2xl p-4 flex flex-col gap-3">
                  <div className="text-[14.5px] font-medium text-zinc-100">
                    Modo da Barra de Abas
                  </div>
                  <div className="grid grid-cols-3 gap-2">
                    {[
                      { id: "compact", label: "Compacto" },
                      { id: "full", label: "Completo" },
                      { id: "none", label: "Oculto" },
                    ].map((m) => (
                      <button
                        key={m.id}
                        type="button"
                        onClick={() => update({ controlCenterTabs: m.id })}
                        className={`py-2 px-3 rounded-xl text-[13.5px] font-medium cursor-pointer transition-colors ${
                          config.controlCenterTabs === m.id
                            ? "borda-accent-solid"
                            : "bg-black border border-[#1d1d22] text-zinc-300 hover:border-[#2e2e36]"
                        }`}
                      >
                        {m.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="flex flex-col gap-2">
                  <ToggleCard
                    label="Brilho da Tela"
                    desc="Controle direto via LCD (notebook) ou DDC/CI (monitor externo)"
                    checked={config.ccShowBrightness}
                    onChange={(v) => update({ ccShowBrightness: v })}
                  />
                  <ToggleCard
                    label="Bluetooth"
                    desc="Bloco rápido e aba dedicada de dispositivos pareados/conectados"
                    checked={config.ccShowBluetooth}
                    onChange={(v) => update({ ccShowBluetooth: v })}
                  />
                  <ToggleCard
                    label="Bateria e Energia"
                    desc="Porcentagem, status de carregamento ou alimentação AC"
                    checked={config.ccShowBattery}
                    onChange={(v) => update({ ccShowBattery: v })}
                  />
                  <ToggleCard
                    label="Telemetria do Sistema"
                    desc="Faixa ao vivo com CPU, memória RAM e tráfego de rede"
                    checked={config.ccShowTelemetry}
                    onChange={(v) => update({ ccShowTelemetry: v })}
                  />
                  <ToggleCard
                    label="Botão de Desligamento e Sessão"
                    desc="Bloquear, suspender, reiniciar, desligar e sair do Borda"
                    checked={config.ccShowPower}
                    onChange={(v) => update({ ccShowPower: v })}
                  />
                </div>
              </>
            )}

            {activeSection === "about" && (
              <>
                <div>
                  <h1 className="font-display text-[30px] leading-none text-white">
                    Sistema e Sobre
                  </h1>
                  <p className="text-[14px] text-zinc-400 mt-1.5">
                    Atualizações do Borda, arquivo de configuração e restauração
                    segura da taskbar do Windows.
                  </p>
                </div>

                <div className="borda-card rounded-2xl p-4 flex flex-col gap-3">
                  <div className="flex items-center justify-between gap-3">
                    <div>
                      <div className="font-display text-[23px] leading-none text-white">
                        Borda Shell
                      </div>
                      <div className="text-[13.5px] text-zinc-400 mt-1 tabular-nums">
                        v{appVersion} · Tauri v2 + Rust Win32 + React
                      </div>
                    </div>

                    <button
                      type="button"
                      disabled={checkingUpdate}
                      onClick={() => handleCheckUpdate(appVersion)}
                      className="px-3.5 py-2 rounded-xl bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.1] flex items-center gap-2 text-[13.5px] font-medium text-zinc-100 cursor-pointer disabled:opacity-50 transition-colors shrink-0"
                    >
                      <ArrowsClockwise
                        size={14}
                        weight="bold"
                        className={checkingUpdate ? "animate-spin" : ""}
                      />
                      <span>
                        {checkingUpdate
                          ? "Verificando..."
                          : "Verificar atualizações"}
                      </span>
                    </button>
                  </div>

                  {updateResult && (
                    <div
                      className={`px-3 py-2.5 rounded-xl border text-[12px] flex flex-col gap-2 ${
                        updateResult.status === "update-available"
                          ? "borda-accent-tile"
                          : updateResult.status === "error"
                            ? "bg-amber-500/10 border-amber-400/25 text-amber-200"
                            : "bg-black/60 border-[#19191e] text-zinc-300"
                      }`}
                    >
                      {updateResult.status === "update-available" ? (
                        <>
                          <div className="flex items-center justify-between gap-2">
                            <span className="font-medium text-white">
                              Nova versão disponível: v{updateResult.latestVersion}
                            </span>
                            <span className="text-[11px] text-zinc-400 tabular-nums">
                              Atual: v{updateResult.currentVersion}
                            </span>
                          </div>
                          <div className="flex items-center gap-2">
                            <button
                              type="button"
                              onClick={() =>
                                api
                                  .openExternalUrl(
                                    updateResult.setupDownloadUrl ??
                                      updateResult.releaseUrl,
                                  )
                                  .catch(() => {})
                              }
                              className="px-3 py-1.5 rounded-lg borda-accent-solid flex items-center gap-1.5 text-[11.5px] font-semibold cursor-pointer"
                            >
                              <DownloadSimple size={14} weight="bold" />
                              <span>Baixar instalador</span>
                            </button>
                            <button
                              type="button"
                              onClick={() =>
                                api
                                  .openExternalUrl(updateResult.releaseUrl)
                                  .catch(() => {})
                              }
                              className="px-2.5 py-1.5 rounded-lg text-[11.5px] text-zinc-300 hover:text-white flex items-center gap-1 cursor-pointer transition-colors"
                            >
                              <span>Ver release</span>
                              <ArrowSquareOut size={13} weight="bold" />
                            </button>
                          </div>
                        </>
                      ) : updateResult.status === "error" ? (
                        <span>
                          Não foi possível verificar atualizações (
                          {updateResult.errorMessage ?? "erro de rede"}).
                        </span>
                      ) : (
                        <span className="flex items-center gap-1.5">
                          <Check size={14} weight="bold" className="text-emerald-400" />
                          <span>
                            Você já está usando a versão mais recente (v
                            {updateResult.currentVersion}).
                          </span>
                        </span>
                      )}
                    </div>
                  )}

                  {configPath && (
                    <div className="px-3 py-2 rounded-xl bg-black border border-[#19191e] text-[11.5px] text-zinc-300 font-mono break-all">
                      {configPath}
                    </div>
                  )}
                </div>

                <ToggleCard
                  label="Verificar atualizações ao iniciar"
                  desc="Checa silenciosamente novos releases no GitHub sempre que o Borda iniciar com o Windows"
                  checked={config.checkUpdatesOnStartup}
                  onChange={(v) => update({ checkUpdatesOnStartup: v })}
                />

                <div className="grid grid-cols-2 gap-3">
                  <button
                    type="button"
                    onClick={() => {
                      api
                        .resetConfig()
                        .then((saved) => {
                          setConfig(saved);
                          flashSaved();
                        })
                        .catch(() => {});
                    }}
                    className="borda-card-interactive rounded-2xl p-3.5 flex items-center justify-center gap-2 text-[12.5px] font-medium text-zinc-100 cursor-pointer"
                  >
                    <ArrowCounterClockwise size={16} className="text-zinc-400" />
                    <span>Restaurar padrões</span>
                  </button>

                  <button
                    type="button"
                    onClick={() => api.quitBorda().catch(() => {})}
                    className="rounded-2xl p-3.5 bg-red-500/15 hover:bg-red-500/25 border border-red-500/30 flex items-center justify-center gap-2 text-[12.5px] font-medium text-red-200 cursor-pointer transition-colors"
                  >
                    <Power size={16} />
                    <span>Sair e restaurar taskbar</span>
                  </button>
                </div>
              </>
            )}
          </div>
        </main>
      </div>
    </div>
  );
};
