import React, { useRef } from "react";
import { motion } from "motion/react";
import { AppWindow } from "lucide-react";
import type { DockAppGroup, Edge, PillScale } from "../types";

interface DockItemProps {
  app: DockAppGroup;
  edge: Edge;
  scaleMode: PillScale;
  magnification: number;
  mouseAxisPos: number | null;
  isSelectedForPanel: boolean;
  onClick: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
  onDragStartApp?: (id: string) => void;
  onDropOnApp?: (targetId: string) => void;
}

export const DockItem: React.FC<DockItemProps> = ({
  app,
  edge,
  scaleMode,
  magnification,
  mouseAxisPos,
  isSelectedForPanel,
  onClick,
  onContextMenu,
  onDragStartApp,
  onDropOnApp,
}) => {
  const btnRef = useRef<HTMLButtonElement | null>(null);
  const isVertical = edge === "left" || edge === "right";
  const baseSize = scaleMode === "compact" ? 32 : 36;

  // Compute gentle macOS-style wave magnification + subtle tactile lift
  let scale = 1;
  let lift = 0;

  if (mouseAxisPos !== null && btnRef.current && magnification > 0.01) {
    const rect = btnRef.current.getBoundingClientRect();
    const center = isVertical
      ? rect.top + rect.height / 2
      : rect.left + rect.width / 2;
    const dist = Math.abs(mouseAxisPos - center);
    const radius = 84;
    if (dist < radius) {
      const influence = Math.cos((dist / radius) * (Math.PI / 2));
      const maxBoost = 0.34 * magnification; // Up to ~1.34x at 100%, ~1.12x at default 35%
      scale = 1 + influence * maxBoost;
      lift = influence * (4.5 * magnification + 1.2);
    }
  }

  const liftX = edge === "left" ? lift : edge === "right" ? -lift : 0;
  const liftY = edge === "bottom" ? -lift : edge === "top" ? lift : 0;

  // Indicator placement along the outer edge
  const indicatorPosClass =
    edge === "top"
      ? "top-[2px] left-1/2 -translate-x-1/2"
      : edge === "bottom"
        ? "bottom-[2px] left-1/2 -translate-x-1/2"
        : edge === "left"
          ? "left-[2px] top-1/2 -translate-y-1/2"
          : "right-[2px] top-1/2 -translate-y-1/2";

  const multiCount = app.windows.length;

  return (
    <motion.button
      ref={btnRef}
      layout="position"
      type="button"
      title={
        multiCount > 1
          ? `${app.name} (${multiCount} janelas)`
          : app.windows[0]?.title || app.name
      }
      draggable={app.isPinned}
      onDragStart={() => app.isPinned && onDragStartApp?.(app.id)}
      onDragOver={(e) => {
        if (app.isPinned) e.preventDefault();
      }}
      onDrop={(e) => {
        if (app.isPinned) {
          e.preventDefault();
          onDropOnApp?.(app.id);
        }
      }}
      onClick={onClick}
      onContextMenu={onContextMenu}
      animate={{
        scale,
        x: liftX,
        y: liftY,
      }}
      whileHover={{
        scale: Math.max(scale, 1.07),
      }}
      whileTap={{
        scale: 0.9,
      }}
      transition={{
        type: "spring",
        stiffness: 520,
        damping: 30,
        mass: 0.55,
      }}
      style={{
        width: baseSize,
        height: baseSize,
      }}
      className={`group relative flex items-center justify-center rounded-[10px] transition-colors duration-100 cursor-pointer shrink-0 ${
        isSelectedForPanel
          ? "bg-white/[0.15] ring-1 ring-white/20"
          : app.isActive
            ? "bg-white/[0.10]"
            : "hover:bg-white/[0.08]"
      }`}
    >
      {app.iconDataUrl ? (
        <img
          src={app.iconDataUrl}
          alt={app.name}
          draggable={false}
          className={`${
            scaleMode === "compact" ? "w-[21px] h-[21px]" : "w-[24px] h-[24px]"
          } object-contain pointer-events-none drop-shadow-[0_1px_2px_rgba(0,0,0,0.45)]`}
        />
      ) : (
        <AppWindow className="w-[19px] h-[19px] text-zinc-300 pointer-events-none" />
      )}

      {/* Open / active / multi-window indicator */}
      {app.isOpen && (
        <motion.span
          layout
          className={`pointer-events-none absolute rounded-full ${indicatorPosClass} ${
            isVertical
              ? app.isActive
                ? "w-[3px] h-[10px] bg-white shadow-[0_0_6px_rgba(255,255,255,0.7)]"
                : multiCount > 1
                  ? "w-[3px] h-[7px] bg-white/60"
                  : "w-[3px] h-[4px] bg-white/45"
              : app.isActive
                ? "h-[3px] w-[12px] bg-white shadow-[0_0_6px_rgba(255,255,255,0.7)]"
                : multiCount > 1
                  ? "h-[3px] w-[8px] bg-white/60"
                  : "h-[3px] w-[4px] bg-white/45"
          }`}
          transition={{ type: "spring", stiffness: 520, damping: 32 }}
        />
      )}
    </motion.button>
  );
};
