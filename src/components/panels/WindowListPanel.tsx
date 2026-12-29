import React from "react";
import { motion } from "motion/react";
import { AppWindow, Plus, X } from "lucide-react";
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
    <div className="w-[300px] p-2.5 flex flex-col gap-1.5">
      <div className="flex items-center justify-between px-1.5 pb-1 border-b border-white/[0.08]">
        <div className="flex items-center gap-2 min-w-0">
          {app.iconDataUrl ? (
            <img
              src={app.iconDataUrl}
              alt={app.name}
              className="w-4 h-4 object-contain shrink-0"
            />
          ) : (
            <AppWindow className="w-4 h-4 text-zinc-400 shrink-0" />
          )}
          <span className="text-[12px] font-medium text-zinc-100 truncate">
            {app.name}
          </span>
          <span className="text-[10px] text-zinc-500 tabular-nums shrink-0">
            {app.windows.length}
          </span>
        </div>

        <button
          type="button"
          onClick={onLaunchNew}
          title="Abrir nova janela"
          className="flex items-center gap-1 px-1.5 py-0.5 rounded-md text-[11px] text-zinc-400 hover:text-white hover:bg-white/[0.08] transition-colors cursor-pointer"
        >
          <Plus className="w-3 h-3" />
          <span>Nova</span>
        </button>
      </div>

      <div className="flex flex-col gap-0.5 max-h-[220px] overflow-y-auto borda-scroll">
        {app.windows.map((win) => (
          <motion.div
            key={win.hwnd}
            layout
            whileTap={{ scale: 0.985 }}
            onClick={() => onSelectWindow(win.hwnd)}
            className={`group flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg cursor-pointer transition-colors ${
              win.isActive
                ? "bg-white/[0.11] text-white"
                : "text-zinc-300 hover:bg-white/[0.07] hover:text-white"
            }`}
          >
            <div className="flex items-center gap-2 min-w-0">
              <span
                className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                  win.isActive
                    ? "bg-white shadow-[0_0_6px_rgba(255,255,255,0.75)]"
                    : win.isMinimized
                      ? "bg-zinc-600"
                      : "bg-zinc-400"
                }`}
              />
              <span className="text-[12px] truncate leading-tight">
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
              className="opacity-0 group-hover:opacity-100 p-1 rounded-md text-zinc-400 hover:text-red-400 hover:bg-red-500/15 transition-all cursor-pointer shrink-0"
            >
              <X className="w-3 h-3" />
            </button>
          </motion.div>
        ))}
      </div>
    </div>
  );
};
