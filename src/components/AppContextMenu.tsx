import React from "react";
import { motion } from "motion/react";
import {
  ArrowSquareOut,
  AppWindow,
  Pulse,
  GearSix,
  PushPin,
  PushPinSlash,
  Plus,
  ShieldCheck,
  Sliders,
  X,
  Power,
  Stack,
} from "@phosphor-icons/react";
import { AbyssBackdrop } from "./AbyssBackdrop";
import type { DockAppGroup, Edge, TrayItem } from "../types";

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
    }
  | {
      kind: "tray";
      x: number;
      y: number;
      item: TrayItem;
    };

interface AppContextMenuProps {
  menu: ContextMenuState;
  menuRef: React.RefObject<HTMLDivElement | null>;
  edge: Edge;
  isDocked: boolean;
  onPin: (app: DockAppGroup) => void;
  onUnpin: (app: DockAppGroup) => void;
  onLaunchNew: (app: DockAppGroup) => void;
  onLaunchAdmin: (app: DockAppGroup) => void;
  onCloseAll: (app: DockAppGroup) => void;
  onOpenTrayApp: (item: TrayItem) => void;
  onOpenNativeTray: () => void;
  onCloseTrayApp: (item: TrayItem) => void;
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
  onLaunchAdmin,
  onCloseAll,
  onOpenTrayApp,
  onOpenNativeTray,
  onCloseTrayApp,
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
  const menuW = 216;
  const menuH = menu.kind === "tray" ? 152 : 210;
  const barClearance = isDocked ? 56 : 66;

  let posStyle: React.CSSProperties;
  if (menu.kind === "tray") {
    const left = Math.max(10, Math.min(menu.x - menuW / 2, vw - menuW - 10));
    const top = Math.max(10, Math.min(menu.y - menuH - 8, vh - menuH - 10));
    posStyle = { left, top };
  } else if (edge === "bottom") {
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
      className="fixed z-50 w-[216px] p-1.5 rounded-xl borda-surface borda-abyss-bg flex flex-col gap-0.5"
      onContextMenu={(e) => e.preventDefault()}
    >
      <AbyssBackdrop intensity="subtle" />
      {menu.kind === "tray" ? (
        <>
          <div className="px-2.5 py-1.5 flex items-center gap-2 min-w-0">
            {menu.item.iconDataUrl ? (
              <img
                src={menu.item.iconDataUrl}
                alt={menu.item.name}
                className="w-3.5 h-3.5 aspect-square object-contain shrink-0"
              />
            ) : (
              <AppWindow
                size={13}
                weight="bold"
                className="text-zinc-400 shrink-0"
              />
            )}
            <span className="font-display font-medium text-[14px] leading-tight text-zinc-100 truncate">
              {menu.item.name}
            </span>
          </div>

          <button
            type="button"
            onClick={() => {
              onOpenTrayApp(menu.item);
              onDismiss();
            }}
            className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-zinc-300 hover:text-white cursor-pointer transition-colors"
          >
            <AppWindow size={13} weight="bold" className="shrink-0" />
            <span>Abrir aplicativo</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onOpenNativeTray();
              onDismiss();
            }}
            className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-zinc-300 hover:text-white cursor-pointer transition-colors"
          >
            <ArrowSquareOut size={13} weight="bold" className="shrink-0" />
            <span>Bandeja nativa</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onCloseTrayApp(menu.item);
              onDismiss();
            }}
            className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-red-400/85 hover:text-red-300 cursor-pointer transition-colors"
          >
            <X size={13} weight="bold" className="shrink-0" />
            <span>Encerrar aplicativo</span>
          </button>
        </>
      ) : menu.kind === "app" ? (
        <>
          <div className="px-2.5 py-1.5 font-display font-medium text-[14px] leading-tight text-zinc-100 truncate">
            {menu.app.name}
          </div>

          <button
            type="button"
            onClick={() => {
              if (menu.app.isPinned) onUnpin(menu.app);
              else onPin(menu.app);
              onDismiss();
            }}
            className="group flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-zinc-300 hover:text-white cursor-pointer transition-colors"
          >
            {menu.app.isPinned ? (
              <>
                <PushPinSlash size={13} weight="bold" className="shrink-0" />
                <span>Desafixar</span>
              </>
            ) : (
              <>
                <PushPin size={13} weight="bold" className="shrink-0" />
                <span>Fixar na barra</span>
              </>
            )}
          </button>

          <button
            type="button"
            onClick={() => {
              onLaunchNew(menu.app);
              onDismiss();
            }}
            className="group flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-zinc-300 hover:text-white cursor-pointer transition-colors"
          >
            <Plus size={13} weight="bold" className="shrink-0" />
            <span>Nova janela</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onLaunchAdmin(menu.app);
              onDismiss();
            }}
            className="group flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-zinc-300 hover:text-white cursor-pointer transition-colors"
          >
            <ShieldCheck size={13} weight="bold" className="shrink-0" />
            <span>Executar como admin</span>
          </button>

          {menu.app.isOpen && (
            <button
              type="button"
              onClick={() => {
                onCloseAll(menu.app);
                onDismiss();
              }}
              className="group flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-red-400/85 hover:text-red-300 cursor-pointer transition-colors"
            >
              <X size={13} weight="bold" className="shrink-0" />
              <span>
                {menu.app.windows.length > 1
                  ? `Fechar (${menu.app.windows.length})`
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
            className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-zinc-300 hover:text-white cursor-pointer transition-colors"
          >
            <Stack size={13} weight="bold" className="shrink-0" />
            <span>{isDocked ? "Modo Pílula" : "Modo Barra Colada"}</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onOpenSettings();
              onDismiss();
            }}
            className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-zinc-300 hover:text-white cursor-pointer transition-colors"
          >
            <Sliders size={13} weight="bold" className="shrink-0" />
            <span>Personalizar Borda</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onOpenTaskManager();
              onDismiss();
            }}
            className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-zinc-300 hover:text-white cursor-pointer transition-colors"
          >
            <Pulse size={13} weight="bold" className="shrink-0" />
            <span>Gerenciador de Tarefas</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onOpenWindowsSettings();
              onDismiss();
            }}
            className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-zinc-300 hover:text-white cursor-pointer transition-colors"
          >
            <GearSix size={13} weight="bold" className="shrink-0" />
            <span>Config. do Windows</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onQuit();
              onDismiss();
            }}
            className="mt-0.5 flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[13px] text-red-400/85 hover:text-red-300 cursor-pointer transition-colors"
          >
            <Power size={13} weight="bold" className="shrink-0" />
            <span>Sair do Borda</span>
          </button>
        </>
      )}
    </motion.div>
  );
};
