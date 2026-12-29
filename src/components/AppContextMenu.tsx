import React from "react";
import { motion } from "motion/react";
import { Pin, PinOff, Plus, Settings, X, Power, Layers } from "lucide-react";
import type { DockAppGroup } from "../types";

export type ContextMenuState =
  | null
  | {
      kind: "app";
      x: number;
      y: number;
      app: DockAppGroup;
    }
  | {
      kind: "bar";
      x: number;
      y: number;
    };

interface AppContextMenuProps {
  menu: ContextMenuState;
  menuRef: React.RefObject<HTMLDivElement | null>;
  isDocked: boolean;
  onPin: (app: DockAppGroup) => void;
  onUnpin: (app: DockAppGroup) => void;
  onLaunchNew: (app: DockAppGroup) => void;
  onCloseAll: (app: DockAppGroup) => void;
  onOpenSettings: () => void;
  onToggleMode: () => void;
  onQuit: () => void;
  onDismiss: () => void;
}

export const AppContextMenu: React.FC<AppContextMenuProps> = ({
  menu,
  menuRef,
  isDocked,
  onPin,
  onUnpin,
  onLaunchNew,
  onCloseAll,
  onOpenSettings,
  onToggleMode,
  onQuit,
  onDismiss,
}) => {
  if (!menu) return null;

  // Keep menu comfortably inside viewport bounds
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const approxW = 200;
  const approxH = 155;
  const left = Math.max(8, Math.min(menu.x, vw - approxW - 8));
  const top = Math.max(8, Math.min(menu.y - approxH / 2, vh - approxH - 8));

  return (
    <motion.div
      ref={menuRef}
      initial={{ opacity: 0, scale: 0.94, y: 4 }}
      animate={{ opacity: 1, scale: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.94, y: 4 }}
      transition={{ type: "spring", stiffness: 540, damping: 32 }}
      style={{ left, top }}
      className="fixed z-50 w-[196px] p-1.5 rounded-xl borda-surface flex flex-col gap-0.5"
      onContextMenu={(e) => e.preventDefault()}
    >
      {menu.kind === "app" ? (
        <>
          <div className="px-2 py-1 text-[11px] font-medium text-zinc-400 truncate border-b border-white/[0.07] mb-0.5">
            {menu.app.name}
          </div>

          <button
            type="button"
            onClick={() => {
              if (menu.app.isPinned) onUnpin(menu.app);
              else onPin(menu.app);
              onDismiss();
            }}
            className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12px] text-zinc-200 hover:bg-white/[0.09] hover:text-white cursor-pointer transition-colors"
          >
            {menu.app.isPinned ? (
              <>
                <PinOff className="w-3.5 h-3.5 text-zinc-400" />
                <span>Desafixar da Borda</span>
              </>
            ) : (
              <>
                <Pin className="w-3.5 h-3.5 text-zinc-400" />
                <span>Fixar na Borda</span>
              </>
            )}
          </button>

          <button
            type="button"
            onClick={() => {
              onLaunchNew(menu.app);
              onDismiss();
            }}
            className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12px] text-zinc-200 hover:bg-white/[0.09] hover:text-white cursor-pointer transition-colors"
          >
            <Plus className="w-3.5 h-3.5 text-zinc-400" />
            <span>Abrir nova janela</span>
          </button>

          {menu.app.isOpen && (
            <button
              type="button"
              onClick={() => {
                onCloseAll(menu.app);
                onDismiss();
              }}
              className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12px] text-red-300 hover:bg-red-500/15 hover:text-red-200 cursor-pointer transition-colors"
            >
              <X className="w-3.5 h-3.5" />
              <span>
                {menu.app.windows.length > 1
                  ? `Fechar ${menu.app.windows.length} janelas`
                  : "Fechar janela"}
              </span>
            </button>
          )}
        </>
      ) : (
        <>
          <button
            type="button"
            onClick={() => {
              onToggleMode();
              onDismiss();
            }}
            className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12px] text-zinc-200 hover:bg-white/[0.09] hover:text-white cursor-pointer transition-colors"
          >
            <Layers className="w-3.5 h-3.5 text-zinc-400" />
            <span>{isDocked ? "Modo Pílula" : "Modo Barra Colada"}</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onOpenSettings();
              onDismiss();
            }}
            className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12px] text-zinc-200 hover:bg-white/[0.09] hover:text-white cursor-pointer transition-colors"
          >
            <Settings className="w-3.5 h-3.5 text-zinc-400" />
            <span>Configurações</span>
          </button>

          <div className="my-0.5 h-px bg-white/[0.07]" />

          <button
            type="button"
            onClick={() => {
              onQuit();
              onDismiss();
            }}
            className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12px] text-red-300 hover:bg-red-500/15 hover:text-red-200 cursor-pointer transition-colors"
          >
            <Power className="w-3.5 h-3.5" />
            <span>Sair do Borda</span>
          </button>
        </>
      )}
    </motion.div>
  );
};
