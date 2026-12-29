import React from "react";
import { motion } from "motion/react";
import {
  Pulse,
  GearSix,
  PushPin,
  PushPinSlash,
  Plus,
  Sliders,
  X,
  Power,
  Stack,
} from "@phosphor-icons/react";
import type { DockAppGroup, Edge } from "../types";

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
  edge: Edge;
  isDocked: boolean;
  onPin: (app: DockAppGroup) => void;
  onUnpin: (app: DockAppGroup) => void;
  onLaunchNew: (app: DockAppGroup) => void;
  onCloseAll: (app: DockAppGroup) => void;
  onOpenSettings: () => void;
  onOpenTaskManager: () => void;
  onOpenWindowsSettings: () => void;
  onToggleMode: () => void;
  onQuit: () => void;
  onDismiss: () => void;
}

export const AppContextMenu: React.FC<AppContextMenuProps> = ({
  menu,
  menuRef,
  edge,
  isDocked,
  onPin,
  onUnpin,
  onLaunchNew,
  onCloseAll,
  onOpenSettings,
  onOpenTaskManager,
  onOpenWindowsSettings,
  onToggleMode,
  onQuit,
  onDismiss,
}) => {
  if (!menu) return null;

  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const menuW = 224;
  const menuH = 224;
  const barClearance = isDocked ? 56 : 66;

  let posStyle: React.CSSProperties;
  if (edge === "bottom") {
    const left = Math.max(10, Math.min(menu.x - menuW / 2, vw - menuW - 10));
    posStyle = { left, bottom: barClearance };
  } else if (edge === "top") {
    const left = Math.max(10, Math.min(menu.x - menuW / 2, vw - menuW - 10));
    posStyle = { left, top: barClearance };
  } else if (edge === "left") {
    const top = Math.max(10, Math.min(menu.y - menuH / 2, vh - menuH - 10));
    posStyle = { left: barClearance + 4, top };
  } else {
    const top = Math.max(10, Math.min(menu.y - menuH / 2, vh - menuH - 10));
    posStyle = { right: barClearance + 4, top };
  }

  return (
    <motion.div
      ref={menuRef}
      initial={{ opacity: 0, scale: 0.94, y: edge === "top" ? -4 : 4 }}
      animate={{
        opacity: 1,
        scale: 1,
        y: 0,
        transition: { duration: 0.24, ease: [0.02, 0.72, 0.15, 0.99] },
      }}
      exit={{
        opacity: 0,
        scale: 0.94,
        y: edge === "top" ? -4 : 4,
        transition: { duration: 0.22, ease: [0.43, 0.1, 0.43, 0.98] },
      }}
      style={posStyle}
      className="fixed z-50 w-[224px] p-1.5 rounded-2xl borda-surface flex flex-col gap-1"
      onContextMenu={(e) => e.preventDefault()}
    >
      {menu.kind === "app" ? (
        <>
          <div className="px-2.5 py-1.5 rounded-xl borda-card font-display text-[16px] leading-tight text-zinc-100 truncate">
            {menu.app.name}
          </div>

          <button
            type="button"
            onClick={() => {
              if (menu.app.isPinned) onUnpin(menu.app);
              else onPin(menu.app);
              onDismiss();
            }}
            className="flex items-center gap-2.5 px-2.5 py-1.5 rounded-xl text-[12px] text-zinc-200 hover:bg-white/[0.07] hover:text-white cursor-pointer transition-colors"
          >
            {menu.app.isPinned ? (
              <>
                <PushPinSlash size={15} className="text-zinc-400" />
                <span>Desafixar da Borda</span>
              </>
            ) : (
              <>
                <PushPin size={15} className="text-zinc-400" />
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
            className="flex items-center gap-2.5 px-2.5 py-1.5 rounded-xl text-[12px] text-zinc-200 hover:bg-white/[0.07] hover:text-white cursor-pointer transition-colors"
          >
            <Plus size={15} className="text-zinc-400" />
            <span>Abrir nova janela</span>
          </button>

          {menu.app.isOpen && (
            <button
              type="button"
              onClick={() => {
                onCloseAll(menu.app);
                onDismiss();
              }}
              className="flex items-center gap-2.5 px-2.5 py-1.5 rounded-xl text-[12px] text-red-300 hover:bg-red-500/15 hover:text-red-200 cursor-pointer transition-colors"
            >
              <X size={15} />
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
            className="flex items-center gap-2.5 px-2.5 py-1.5 rounded-xl text-[12px] text-zinc-200 hover:bg-white/[0.07] hover:text-white cursor-pointer transition-colors"
          >
            <Stack size={15} className="text-zinc-400" />
            <span>{isDocked ? "Modo Pílula" : "Modo Barra Colada"}</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onOpenSettings();
              onDismiss();
            }}
            className="flex items-center gap-2.5 px-2.5 py-1.5 rounded-xl text-[12px] text-zinc-200 hover:bg-white/[0.07] hover:text-white cursor-pointer transition-colors"
          >
            <Sliders size={15} className="text-zinc-400" />
            <span>Personalizar Borda</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onOpenTaskManager();
              onDismiss();
            }}
            className="flex items-center gap-2.5 px-2.5 py-1.5 rounded-xl text-[12px] text-zinc-200 hover:bg-white/[0.07] hover:text-white cursor-pointer transition-colors"
          >
            <Pulse size={15} className="text-zinc-400" />
            <span>Gerenciador de Tarefas</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onOpenWindowsSettings();
              onDismiss();
            }}
            className="flex items-center gap-2.5 px-2.5 py-1.5 rounded-xl text-[12px] text-zinc-200 hover:bg-white/[0.07] hover:text-white cursor-pointer transition-colors"
          >
            <GearSix size={15} className="text-zinc-400" />
            <span>Configurações do Windows</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onQuit();
              onDismiss();
            }}
            className="mt-1 flex items-center gap-2.5 px-2.5 py-1.5 rounded-xl text-[12px] text-red-300 hover:bg-red-500/15 hover:text-red-200 cursor-pointer transition-colors"
          >
            <Power size={15} />
            <span>Sair do Borda</span>
          </button>
        </>
      )}
    </motion.div>
  );
};
