import React, { useEffect, useState } from "react";
import { motion } from "motion/react";
import { AppWindow, MinusSquare, Plus, X } from "@phosphor-icons/react";
import { api } from "../../api";
import { AbyssBackdrop } from "../AbyssBackdrop";
import type { DockAppGroup, WindowInfo } from "../../types";

interface WindowListPanelProps {
  app: DockAppGroup;
  onSelectWindow: (hwnd: number) => void;
  onCloseWindow: (hwnd: number) => void;
  onLaunchNew: () => void;
}

const WindowThumbCard: React.FC<{
  win: WindowInfo;
  appIcon?: string | null;
  onSelect: () => void;
  onClose: () => void;
}> = ({ win, appIcon, onSelect, onClose }) => {
  const [thumb, setThumb] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    let alive = true;
    if (win.isMinimized) {
      setThumb(null);
      setLoaded(true);
      return;
    }
    api
      .getWindowThumbnail(win.hwnd)
      .then((dataUrl) => {
        if (alive) {
          setThumb(dataUrl);
          setLoaded(true);
        }
      })
      .catch(() => {
        if (alive) setLoaded(true);
      });
    return () => {
      alive = false;
    };
  }, [win.hwnd, win.isMinimized]);

  return (
    <motion.div
      whileTap={{ scale: 0.975 }}
      onClick={onSelect}
      onMouseDown={(e) => {
        if (e.button === 1) e.preventDefault();
      }}
      onAuxClick={(e) => {
        if (e.button === 1) {
          e.preventDefault();
          e.stopPropagation();
          onClose();
        }
      }}
      className={`group w-[206px] flex flex-col gap-1.5 p-2 rounded-xl cursor-pointer transition-all ${
        win.isActive
          ? "border border-[rgba(var(--borda-accent-rgb),0.55)] bg-white/[0.03]"
          : "border border-white/[0.06] hover:border-white/[0.16] bg-white/[0.015]"
      }`}
    >
      {/* Card Header: Title + Close */}
      <div className="flex items-center justify-between gap-1.5 min-w-0">
        <div className="flex items-center gap-1.5 min-w-0">
          <span
            style={
              win.isActive
                ? { backgroundColor: "var(--borda-accent)" }
                : undefined
            }
            className={`w-1.5 h-1.5 rounded-full shrink-0 ${
              win.isActive
                ? "borda-indicator-glow"
                : win.isMinimized
                  ? "bg-zinc-700"
                  : "bg-zinc-500"
            }`}
          />
          <span
            className={`text-[11px] truncate leading-tight transition-colors ${
              win.isActive
                ? "text-white font-medium"
                : "text-zinc-300 group-hover:text-white"
            }`}
          >
            {win.title}
          </span>
        </div>

        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            onClose();
          }}
          aria-label="Fechar janela"
          className="opacity-0 group-hover:opacity-100 text-zinc-500 hover:text-red-400 active:scale-90 transition-all cursor-pointer shrink-0"
        >
          <X size={12} weight="bold" />
        </button>
      </div>

      {/* Live Window Thumbnail Frame */}
      <div className="relative w-full aspect-[16/10] rounded-lg overflow-hidden bg-black/80 border border-white/[0.05] flex items-center justify-center">
        {thumb ? (
          <img
            src={thumb}
            alt={win.title}
            draggable={false}
            className="w-full h-full object-cover object-top transition-transform duration-300 group-hover:scale-[1.03]"
          />
        ) : (
          <div className="flex flex-col items-center justify-center gap-1.5 text-zinc-600">
            {appIcon ? (
              <img
                src={appIcon}
                alt=""
                className="w-7 h-7 aspect-square object-contain opacity-60"
              />
            ) : win.isMinimized ? (
              <MinusSquare size={20} weight="bold" />
            ) : (
              <AppWindow size={20} weight="bold" />
            )}
            <span className="text-[10px] text-zinc-500">
              {win.isMinimized
                ? "Minimizada"
                : loaded
                  ? "Prévia indisponível"
                  : "Carregando..."}
            </span>
          </div>
        )}
      </div>
    </motion.div>
  );
};

export const WindowListPanel: React.FC<WindowListPanelProps> = ({
  app,
  onSelectWindow,
  onCloseWindow,
  onLaunchNew,
}) => {
  return (
    <div className="relative borda-abyss-bg rounded-[inherit] p-3 flex flex-col gap-2.5 max-w-[calc(100vw-32px)]">
      <AbyssBackdrop intensity="subtle" />
      <div className="flex items-center justify-between gap-4 px-0.5">
        <div className="flex items-center gap-2 min-w-0">
          {app.iconDataUrl ? (
            <img
              src={app.iconDataUrl}
              alt={app.name}
              className="w-4 h-4 aspect-square object-contain shrink-0"
            />
          ) : (
            <AppWindow size={15} weight="bold" className="text-zinc-400 shrink-0" />
          )}
          <span className="font-display font-medium text-[14.5px] leading-none text-white truncate">
            {app.name}
          </span>
          <span className="text-[11px] text-zinc-500 tabular-nums shrink-0">
            {app.windows.length}
          </span>
        </div>

        <button
          type="button"
          onClick={onLaunchNew}
          aria-label="Abrir nova janela"
          className="flex items-center gap-1 text-[11px] font-medium text-zinc-400 hover:text-white active:scale-95 transition-all cursor-pointer shrink-0"
        >
          <Plus size={12} weight="bold" />
          <span>Nova</span>
        </button>
      </div>

      <div className="flex flex-wrap gap-2 max-w-[654px] max-h-[340px] overflow-y-auto borda-scroll">
        {app.windows.map((win) => (
          <WindowThumbCard
            key={win.hwnd}
            win={win}
            appIcon={app.iconDataUrl}
            onSelect={() => onSelectWindow(win.hwnd)}
            onClose={() => onCloseWindow(win.hwnd)}
          />
        ))}
      </div>
    </div>
  );
};
