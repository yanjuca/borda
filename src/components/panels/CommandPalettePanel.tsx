import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { motion } from "motion/react";
import {
  AppWindow,
  ArrowCounterClockwise,
  CalendarBlank,
  ClipboardText,
  GearSix,
  Lock,
  MagnifyingGlass,
  Moon,
  Power,
  Pulse,
  SignOut,
  Sliders,
  SlidersHorizontal,
  Stack,
  X,
} from "@phosphor-icons/react";
import { api } from "../../api";
import type { DockAppGroup, Edge, LauncherApp } from "../../types";

const EASE_BORDA = [0.02, 0.72, 0.15, 0.99] as const;
const EASE_CLOSE = [0.43, 0.1, 0.43, 0.98] as const;

export type LauncherCommandId =
  | "open-settings"
  | "open-control-center"
  | "open-calendar"
  | "open-clipboard"
  | "open-task-manager"
  | "open-windows-settings"
  | "toggle-bar-mode"
  | "power-lock"
  | "power-sleep"
  | "power-restart"
  | "power-shutdown"
  | "quit-borda";

interface LauncherCommandDef {
  id: LauncherCommandId;
  name: string;
  keywords: string;
  renderIcon: (active: boolean) => React.ReactNode;
}

const BUILTIN_COMMANDS: LauncherCommandDef[] = [
  {
    id: "open-settings",
    name: "Personalizar Borda",
    keywords: "settings configuracoes borda tema aparencia cor",
    renderIcon: (a) => <Sliders size={18} weight={a ? "bold" : "regular"} />,
  },
  {
    id: "open-control-center",
    name: "Central de Controle",
    keywords: "control center wifi bluetooth volume brilho audio midia",
    renderIcon: (a) => (
      <SlidersHorizontal size={18} weight={a ? "bold" : "regular"} />
    ),
  },
  {
    id: "open-calendar",
    name: "Calendário e Notificações",
    keywords: "calendar notifications agenda hora alertas",
    renderIcon: (a) => (
      <CalendarBlank size={18} weight={a ? "bold" : "regular"} />
    ),
  },
  {
    id: "open-clipboard",
    name: "Histórico do Clipboard",
    keywords: "clipboard area transferencia colar copiar historico win v",
    renderIcon: (a) => (
      <ClipboardText size={18} weight={a ? "bold" : "regular"} />
    ),
  },
  {
    id: "open-task-manager",
    name: "Gerenciador de Tarefas",
    keywords: "task manager processos cpu ram desempenho",
    renderIcon: (a) => <Pulse size={18} weight={a ? "bold" : "regular"} />,
  },
  {
    id: "open-windows-settings",
    name: "Configurações do Windows",
    keywords: "windows settings painel sistema",
    renderIcon: (a) => <GearSix size={18} weight={a ? "bold" : "regular"} />,
  },
  {
    id: "toggle-bar-mode",
    name: "Alternar Pílula / Barra Colada",
    keywords: "modo pill docked colada flutuante taskbar",
    renderIcon: (a) => <Stack size={18} weight={a ? "bold" : "regular"} />,
  },
  {
    id: "power-lock",
    name: "Bloquear Sessão",
    keywords: "lock screen travar tela bloquear",
    renderIcon: (a) => <Lock size={18} weight={a ? "bold" : "regular"} />,
  },
  {
    id: "power-sleep",
    name: "Suspender Computador",
    keywords: "sleep dormir suspender energia",
    renderIcon: (a) => <Moon size={18} weight={a ? "bold" : "regular"} />,
  },
  {
    id: "power-restart",
    name: "Reiniciar Computador",
    keywords: "restart reboot reiniciar energia",
    renderIcon: (a) => (
      <ArrowCounterClockwise size={18} weight={a ? "bold" : "regular"} />
    ),
  },
  {
    id: "power-shutdown",
    name: "Desligar Computador",
    keywords: "shutdown power off desligar energia",
    renderIcon: (a) => <Power size={18} weight={a ? "bold" : "regular"} />,
  },
  {
    id: "quit-borda",
    name: "Sair do Borda",
    keywords: "quit exit encerrar fechar borda",
    renderIcon: (a) => <SignOut size={18} weight={a ? "bold" : "regular"} />,
  },
];

type PaletteRow =
  | {
      kind: "app";
      key: string;
      id: string;
      name: string;
      exePath: string;
      args?: string | null;
      iconDataUrl?: string | null;
      openHwnd: number | null;
      isOpen: boolean;
      score: number;
    }
  | {
      kind: "command";
      key: string;
      commandId: LauncherCommandId;
      name: string;
      renderIcon: (active: boolean) => React.ReactNode;
      score: number;
    };

function normalizeText(value: string): string {
  return value
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .trim();
}

function scoreMatch(targetRaw: string, query: string): number {
  if (!query) return 0;
  const target = normalizeText(targetRaw);
  if (!target) return 0;

  if (target === query) return 1000;
  if (target.startsWith(query)) {
    return 840 - Math.min(80, target.length - query.length);
  }

  const words = target.split(/[\s\-_./]+/).filter(Boolean);
  for (const w of words) {
    if (w.startsWith(query)) {
      return 680 - Math.min(60, target.length);
    }
  }

  if (words.length >= 2 && query.length >= 2 && query.length <= words.length) {
    const acronym = words.map((w) => w[0]).join("");
    if (acronym.startsWith(query)) {
      return 600;
    }
  }

  const subIdx = target.indexOf(query);
  if (subIdx !== -1) {
    return 500 - Math.min(120, subIdx * 4);
  }

  let qi = 0;
  let consecutive = 0;
  let maxConsecutive = 0;
  for (let i = 0; i < target.length && qi < query.length; i++) {
    if (target[i] === query[qi]) {
      qi++;
      consecutive++;
      if (consecutive > maxConsecutive) maxConsecutive = consecutive;
    } else {
      consecutive = 0;
    }
  }
  if (qi === query.length) {
    return 240 + maxConsecutive * 28 - Math.min(80, target.length);
  }

  return 0;
}

interface CommandPalettePanelProps {
  edge: Edge;
  floating: boolean;
  dockApps: DockAppGroup[];
  launcherApps: LauncherApp[];
  lastFocusedHwndByApp: Map<string, number>;
  onExecuteApp: (
    app: {
      id: string;
      exePath: string;
      args?: string | null;
      openHwnd: number | null;
    },
    modifiers: { shift: boolean; ctrl: boolean },
  ) => void;
  onExecuteCommand: (commandId: LauncherCommandId) => void;
  onDismiss: () => void;
}

export const CommandPalettePanel: React.FC<CommandPalettePanelProps> = ({
  edge,
  floating,
  dockApps,
  launcherApps,
  lastFocusedHwndByApp,
  onExecuteApp,
  onExecuteCommand,
  onDismiss,
}) => {
  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [lazyIcons, setLazyIcons] = useState<Record<string, string>>({});
  const [resultsHeight, setResultsHeight] = useState(0);

  const inputRef = useRef<HTMLInputElement | null>(null);
  const resultsInnerRef = useRef<HTMLDivElement | null>(null);
  const requestedIconsRef = useRef<Set<string>>(new Set());

  const inputAtBottom = !floating && edge === "bottom";
  const hasQuery = normalizeText(query).length > 0;

  useEffect(() => {
    const focusInput = () => {
      inputRef.current?.focus();
    };
    focusInput();
    const raf = requestAnimationFrame(focusInput);
    const t1 = window.setTimeout(focusInput, 45);
    const t2 = window.setTimeout(focusInput, 120);
    return () => {
      cancelAnimationFrame(raf);
      window.clearTimeout(t1);
      window.clearTimeout(t2);
    };
  }, []);

  const mergedApps = useMemo(() => {
    const map = new Map<
      string,
      {
        id: string;
        name: string;
        exePath: string;
        args?: string | null;
        iconDataUrl?: string | null;
        launchCount: number;
        lastUsedMs: number;
        isOpen: boolean;
        openHwnd: number | null;
        windowTitles: string;
      }
    >();

    for (const app of launcherApps) {
      const id = app.id.toLowerCase();
      map.set(id, {
        id,
        name: app.name,
        exePath: app.exePath,
        args: app.args,
        iconDataUrl: app.iconDataUrl,
        launchCount: app.launchCount,
        lastUsedMs: app.lastUsedMs,
        isOpen: false,
        openHwnd: null,
        windowTitles: "",
      });
    }

    for (const dock of dockApps) {
      const id = dock.id.toLowerCase();
      const lastHwnd = lastFocusedHwndByApp.get(id);
      const preferredWin =
        (lastHwnd && dock.windows.find((w) => w.hwnd === lastHwnd)) ||
        dock.windows.find((w) => !w.isMinimized) ||
        dock.windows[0] ||
        null;
      const windowTitles = dock.windows.map((w) => w.title).join(" ");

      const existing = map.get(id);
      if (existing) {
        existing.isOpen = dock.isOpen;
        existing.openHwnd = preferredWin?.hwnd ?? null;
        existing.windowTitles = windowTitles;
        if (!existing.iconDataUrl && dock.iconDataUrl) {
          existing.iconDataUrl = dock.iconDataUrl;
        }
      } else {
        map.set(id, {
          id,
          name: dock.name,
          exePath: dock.exePath,
          args: dock.args,
          iconDataUrl: dock.iconDataUrl,
          launchCount: 0,
          lastUsedMs: 0,
          isOpen: dock.isOpen,
          openHwnd: preferredWin?.hwnd ?? null,
          windowTitles,
        });
      }
    }

    return Array.from(map.values());
  }, [launcherApps, dockApps, lastFocusedHwndByApp]);

  // Suggestions appear ONLY when the user types (clean empty search bar by default!)
  const rows = useMemo<PaletteRow[]>(() => {
    const q = normalizeText(query);
    if (!q) return [];

    const candidates: PaletteRow[] = [];

    for (const app of mergedApps) {
      let best = scoreMatch(app.name, q);
      if (app.windowTitles) {
        const titleScore = Math.round(scoreMatch(app.windowTitles, q) * 0.72);
        if (titleScore > best) best = titleScore;
      }
      if (best <= 0) continue;

      const freqBoost = Math.min(120, app.launchCount * 8);
      const openBoost = app.isOpen ? 45 : 0;

      candidates.push({
        kind: "app",
        key: `app:${app.id}`,
        id: app.id,
        name: app.name,
        exePath: app.exePath,
        args: app.args,
        iconDataUrl: app.iconDataUrl ?? lazyIcons[app.exePath] ?? null,
        openHwnd: app.openHwnd,
        isOpen: app.isOpen,
        score: best + freqBoost + openBoost,
      });
    }

    for (const cmd of BUILTIN_COMMANDS) {
      const nameScore = scoreMatch(cmd.name, q);
      const kwScore = Math.round(scoreMatch(cmd.keywords, q) * 0.76);
      const best = Math.max(nameScore, kwScore);
      if (best <= 0) continue;

      candidates.push({
        kind: "command",
        key: `cmd:${cmd.id}`,
        commandId: cmd.id,
        name: cmd.name,
        renderIcon: cmd.renderIcon,
        score: best,
      });
    }

    candidates.sort((a, b) => b.score - a.score || a.name.localeCompare(b.name));
    return candidates.slice(0, 7);
  }, [query, mergedApps, lazyIcons]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  useEffect(() => {
    if (selectedIndex >= rows.length && rows.length > 0) {
      setSelectedIndex(rows.length - 1);
    }
  }, [rows.length, selectedIndex]);

  useEffect(() => {
    let active = true;
    const missing: string[] = [];
    for (const row of rows) {
      if (
        row.kind === "app" &&
        !row.iconDataUrl &&
        row.exePath &&
        !requestedIconsRef.current.has(row.exePath)
      ) {
        requestedIconsRef.current.add(row.exePath);
        missing.push(row.exePath);
      }
    }
    if (missing.length === 0) return;

    missing.forEach((exePath) => {
      api
        .getLauncherIcon(exePath)
        .then((url) => {
          if (active && url) {
            setLazyIcons((prev) =>
              prev[exePath] ? prev : { ...prev, [exePath]: url },
            );
          }
        })
        .catch(() => {});
    });

    return () => {
      active = false;
    };
  }, [rows]);

  const runRow = useCallback(
    (row: PaletteRow, modifiers: { shift: boolean; ctrl: boolean }) => {
      if (row.kind === "command") {
        onExecuteCommand(row.commandId);
      } else {
        onExecuteApp(
          {
            id: row.id,
            exePath: row.exePath,
            args: row.args,
            openHwnd: row.openHwnd,
          },
          modifiers,
        );
      }
    },
    [onExecuteApp, onExecuteCommand],
  );

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onDismiss();
      return;
    }

    if (rows.length === 0) return;

    if (e.key === "ArrowUp") {
      e.preventDefault();
      setSelectedIndex((prev) =>
        inputAtBottom
          ? (prev + 1) % rows.length
          : (prev - 1 + rows.length) % rows.length,
      );
      return;
    }

    if (e.key === "ArrowDown") {
      e.preventDefault();
      setSelectedIndex((prev) =>
        inputAtBottom
          ? (prev - 1 + rows.length) % rows.length
          : (prev + 1) % rows.length,
      );
      return;
    }

    if (e.key === "Tab") {
      e.preventDefault();
      setSelectedIndex((prev) =>
        e.shiftKey
          ? (prev - 1 + rows.length) % rows.length
          : (prev + 1) % rows.length,
      );
      return;
    }

    if (e.key === "Enter") {
      e.preventDefault();
      const target = rows[selectedIndex] ?? rows[0];
      if (target) {
        runRow(target, { shift: e.shiftKey, ctrl: e.ctrlKey });
      }
    }
  };

  const searchInputBlock = (
    <div className="flex items-center gap-3 px-4 py-3.5">
      <MagnifyingGlass
        size={19}
        weight="bold"
        className="text-zinc-500 shrink-0"
      />
      <input
        ref={inputRef}
        type="text"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder="Buscar aplicativo ou ação..."
        spellCheck={false}
        autoComplete="off"
        className="flex-1 min-w-0 bg-transparent text-[16px] font-medium text-white placeholder:text-zinc-600 outline-none select-text"
      />
      {query.length > 0 && (
        <button
          type="button"
          onClick={() => {
            setQuery("");
            inputRef.current?.focus();
          }}
          aria-label="Limpar busca"
          className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all shrink-0"
        >
          <X size={15} weight="bold" />
        </button>
      )}
    </div>
  );

  // Continuously track the exact natural height of the results list so EVERY resize
  // (0 -> 6, 6 -> 2, 2 -> 7, 7 -> 0) animates smoothly instead of snapping!
  useLayoutEffect(() => {
    if (!hasQuery) {
      setResultsHeight(0);
      return;
    }
    const el = resultsInnerRef.current;
    if (!el) return;

    const measure = () => {
      const next = Math.ceil(el.scrollHeight);
      setResultsHeight((prev) => (prev === next ? prev : next));
    };

    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [hasQuery, rows.length]);

  const resultsListBlock = (
    <motion.div
      initial={false}
      animate={{
        height: hasQuery ? resultsHeight : 0,
        opacity: hasQuery ? 1 : 0,
      }}
      transition={{
        height: {
          duration: hasQuery ? 0.3 : 0.24,
          ease: hasQuery ? EASE_BORDA : EASE_CLOSE,
        },
        opacity: {
          duration: hasQuery ? 0.2 : 0.16,
          ease: hasQuery ? EASE_BORDA : EASE_CLOSE,
        },
      }}
      className="overflow-hidden"
    >
      <div
        ref={resultsInnerRef}
        className={`px-2.5 ${inputAtBottom ? "pt-2.5 pb-1" : "pt-1 pb-2.5"} flex ${
          inputAtBottom ? "flex-col-reverse" : "flex-col"
        } gap-0.5`}
      >
        {hasQuery &&
          (rows.length === 0 ? (
            <div className="px-3 py-3 text-center text-[13.5px] text-zinc-500">
              Nenhum aplicativo ou ação encontrado.
            </div>
          ) : (
            rows.map((row, idx) => {
              const active = idx === selectedIndex;
              return (
                <button
                  key={row.key}
                  type="button"
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={(e) =>
                    runRow(row, { shift: e.shiftKey, ctrl: e.ctrlKey })
                  }
                  style={
                    active
                      ? {
                          backgroundColor:
                            "rgba(var(--borda-accent-rgb), 0.12)",
                        }
                      : undefined
                  }
                  className="group relative flex items-center gap-3 px-3 py-2.5 rounded-xl text-left cursor-pointer transition-colors"
                >
                  <span
                    style={
                      active
                        ? { backgroundColor: "var(--borda-accent)" }
                        : undefined
                    }
                    className={`w-[2.5px] h-4 rounded-full shrink-0 transition-opacity ${
                      active
                        ? "opacity-100 borda-indicator-glow"
                        : "opacity-0"
                    }`}
                  />

                  <span
                    className={`w-5 h-5 flex items-center justify-center shrink-0 transition-colors ${
                      active
                        ? "text-white"
                        : "text-zinc-400 group-hover:text-white"
                    }`}
                  >
                    {row.kind === "app" ? (
                      row.iconDataUrl ? (
                        <img
                          src={row.iconDataUrl}
                          alt={row.name}
                          draggable={false}
                          className="w-5 h-5 aspect-square object-contain"
                        />
                      ) : (
                        <AppWindow
                          size={18}
                          weight={active ? "bold" : "regular"}
                        />
                      )
                    ) : (
                      row.renderIcon(active)
                    )}
                  </span>

                  <span
                    className={`flex-1 min-w-0 truncate text-[14.5px] transition-colors ${
                      active
                        ? "text-white font-medium"
                        : "text-zinc-300 group-hover:text-white"
                    }`}
                  >
                    {row.name}
                  </span>

                  {row.kind === "app" && row.isOpen && (
                    <span
                      style={
                        active ? { color: "var(--borda-accent)" } : undefined
                      }
                      className={`text-[12px] shrink-0 transition-colors ${
                        active ? "font-medium" : "text-zinc-500"
                      }`}
                    >
                      Aberto
                    </span>
                  )}
                  {row.kind === "command" && (
                    <span
                      className={`text-[12px] shrink-0 transition-colors ${
                        active ? "text-zinc-300" : "text-zinc-600"
                      }`}
                    >
                      Ação
                    </span>
                  )}
                </button>
              );
            })
          ))}
      </div>
    </motion.div>
  );

  // Pure OLED black (#000000) without Abyss mist for maximum focus & contrast
  return (
    <div
      onKeyDown={handleKeyDown}
      className={`relative bg-black rounded-[inherit] max-w-[calc(100vw-32px)] flex flex-col ${
        floating ? "w-[520px]" : "w-full min-w-0"
      }`}
    >
      {inputAtBottom ? (
        <>
          {resultsListBlock}
          {searchInputBlock}
        </>
      ) : (
        <>
          {searchInputBlock}
          {resultsListBlock}
        </>
      )}
    </div>
  );
};
