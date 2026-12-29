import React from "react";
import { motion } from "motion/react";
import { AppWindow, Plus, X } from "@phosphor-icons/react";
import type { DockAppGroup } from "../../types";

interface WindowListPanelProps {
  app: DockAppGroup;
  onSelectWindow: (hwnd: number) => void;
  onCloseWindow: (hwnd: number) => void;
  onLaunchNew: () => void;
}

export const WindowListPanel: React.FC<WindowListPanelProps> = ({
  app,
  onSelectWindow,
  onCloseWindow,
  onLaunchNew,
}) => {
  return (
    <div className="w-[308px] p-3 flex flex-col gap-2">
      <div className="flex items-center justify-between px-1">
        <div className="flex items-center gap-2 min-w-0">
          {app.iconDataUrl ? (
            <img
              src={app.iconDataUrl}
              alt={app.name}
              className="w-4 h-4 aspect-square object-contain shrink-0"
            />
          ) : (
            <AppWindow size={16} className="text-zinc-400 shrink-0" />
          )}
          <span className="font-display text-[18px] leading-none text-white truncate">
            {app.name}
          </span>
          <span className="text-[10.5px] px-1.5 py-0.5 rounded-md borda-card text-zinc-400 tabular-nums shrink-0">
            {app.windows.length}
          </span>
        </div>

        <button
          type="button"
          onClick={onLaunchNew}
          title="Abrir nova janela"
          className="flex items-center gap-1 px-2 py-1 rounded-lg text-[11px] text-zinc-300 hover:text-white hover:bg-white/[0.07] transition-colors cursor-pointer"
        >
          <Plus size={12} />
          <span>Nova</span>
        </button>
      </div>

      <div className="flex flex-col gap-1 max-h-[240px] overflow-y-auto borda-scroll">
        {app.windows.map((win) => (
          <motion.div
            key={win.hwnd}
            whileTap={{ scale: 0.985 }}
            onClick={() => onSelectWindow(win.hwnd)}
            className={`group flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl cursor-pointer transition-colors ${
              win.isActive
                ? "borda-accent-tile"
                : "borda-card-interactive text-zinc-200 hover:text-white"
            }`}
          >
            <div className="flex items-center gap-2 min-w-0">
              <span
                style={
                  win.isActive
                    ? { backgroundColor: "var(--borda-accent)" }
                    : undefined
                }
                className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                  win.isActive
                    ? ""
                    : win.isMinimized
                      ? "bg-zinc-700"
                      : "bg-zinc-500"
                }`}
              />
              <span className="text-[12px] truncate leading-snug">
                {win.title}
              </span>
            </div>

            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onCloseWindow(win.hwnd);
              }}
              title="Fechar janela"
              className="opacity-0 group-hover:opacity-100 p-1 rounded-md text-zinc-400 hover:text-red-300 hover:bg-red-500/20 transition-all cursor-pointer shrink-0"
            >
              <X size={12} />
            </button>
          </motion.div>
        ))}
      </div>
    </div>
  );
};
