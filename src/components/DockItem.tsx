import React, { useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { AppWindow } from "lucide-react";
import type { DockAppGroup, Edge, PillScale } from "../types";

interface DockItemProps {
  app: DockAppGroup;
  edge: Edge;
  scaleMode: PillScale;
  magnification: number;
  mouseLocalAxis: number | null;
  isSelectedForPanel: boolean;
  hasAnyPanelOpen: boolean;
  onClick: () => void;
  onMiddleClick: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
  onDragStartApp?: (id: string) => void;
  onDragEndApp?: () => void;
  onDropOnApp?: (targetId: string) => void;
}

export const DockItem: React.FC<DockItemProps> = React.memo(
  ({
    app,
    edge,
    scaleMode,
    magnification,
    mouseLocalAxis,
    isSelectedForPanel,
    hasAnyPanelOpen,
    onClick,
    onMiddleClick,
    onContextMenu,
    onDragStartApp,
    onDragEndApp,
    onDropOnApp,
  }) => {
    const btnRef = useRef<HTMLButtonElement | null>(null);
    const [hovered, setHovered] = useState(false);

    const isVertical = edge === "left" || edge === "right";
    const baseSize = scaleMode === "compact" ? 34 : 38;

    let iconScale = 1;
    let iconLift = 0;

    if (mouseLocalAxis !== null && btnRef.current && magnification > 0.01) {
      const center = isVertical
        ? btnRef.current.offsetTop + btnRef.current.offsetHeight / 2
        : btnRef.current.offsetLeft + btnRef.current.offsetWidth / 2;
      const dist = Math.abs(mouseLocalAxis - center);
      const radius = 86;
      if (dist < radius) {
        const influence = Math.cos((dist / radius) * (Math.PI / 2));
        iconScale = 1 + influence * (0.28 * magnification);
        iconLift = influence * (2.6 * magnification + 0.6);
      }
    }

    const liftX = edge === "left" ? iconLift : edge === "right" ? -iconLift : 0;
    const liftY = edge === "bottom" ? -iconLift : edge === "top" ? iconLift : 0;

    const indicatorPosClass =
      edge === "top"
        ? "top-[2px] left-1/2 -translate-x-1/2"
        : edge === "bottom"
          ? "bottom-[2px] left-1/2 -translate-x-1/2"
          : edge === "left"
            ? "left-[2px] top-1/2 -translate-y-1/2"
            : "right-[2px] top-1/2 -translate-y-1/2";

    const tooltipPosClass =
      edge === "bottom"
        ? "bottom-[calc(100%+12px)] left-1/2 -translate-x-1/2"
        : edge === "top"
          ? "top-[calc(100%+12px)] left-1/2 -translate-x-1/2"
          : edge === "left"
            ? "left-[calc(100%+12px)] top-1/2 -translate-y-1/2"
            : "right-[calc(100%+12px)] top-1/2 -translate-y-1/2";

    const multiCount = app.windows.length;
    const labelText =
      multiCount > 1 ? `${app.name} (${multiCount})` : app.name;

    return (
      <button
        ref={btnRef}
        type="button"
        draggable={app.isPinned}
        onDragStart={(e) => {
          if (app.isPinned) {
            e.dataTransfer.setData("text/plain", app.id);
            e.dataTransfer.effectAllowed = "move";
            onDragStartApp?.(app.id);
          }
        }}
        onDragEnd={() => onDragEndApp?.()}
        onDragOver={(e) => {
          if (app.isPinned) {
            e.preventDefault();
            e.dataTransfer.dropEffect = "move";
          }
        }}
        onDrop={(e) => {
          if (app.isPinned) {
            e.preventDefault();
            onDropOnApp?.(app.id);
          }
        }}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onMouseDown={(e) => {
          // Suppress browser middle-click autoscroll indicator
          if (e.button === 1) e.preventDefault();
        }}
        onClick={onClick}
        onAuxClick={(e) => {
          if (e.button === 1) {
            e.preventDefault();
            onMiddleClick();
          }
        }}
        onContextMenu={onContextMenu}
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
        <AnimatePresence>
          {hovered && !hasAnyPanelOpen && (
            <motion.div
              initial={{ opacity: 0, scale: 0.94 }}
              animate={{ opacity: 1, scale: 1 }}
              exit={{ opacity: 0, scale: 0.95 }}
              transition={{ duration: 0.11, ease: "easeOut" }}
              className={`pointer-events-none absolute z-50 whitespace-nowrap px-2 py-0.5 rounded-md bg-[#131317]/95 border border-white/[0.12] text-[11px] font-medium text-zinc-100 shadow-[0_6px_18px_rgba(0,0,0,0.55)] ${tooltipPosClass}`}
            >
              {labelText}
            </motion.div>
          )}
        </AnimatePresence>

        <motion.span
          animate={{
            scale: hovered ? Math.max(iconScale, 1.07) : iconScale,
            x: liftX,
            y: liftY,
          }}
          whileTap={{ scale: 0.88 }}
          transition={{
            type: "spring",
            stiffness: 520,
            damping: 30,
            mass: 0.5,
          }}
          className="flex items-center justify-center pointer-events-none"
        >
          {app.iconDataUrl ? (
            <img
              src={app.iconDataUrl}
              alt={app.name}
              draggable={false}
              className={`${
                scaleMode === "compact"
                  ? "w-[20px] h-[20px]"
                  : "w-[23px] h-[23px]"
              } object-contain pointer-events-none drop-shadow-[0_1px_2px_rgba(0,0,0,0.45)]`}
            />
          ) : (
            <AppWindow className="w-[18px] h-[18px] text-zinc-300 pointer-events-none" />
          )}
        </motion.span>

        {app.isOpen && (
          <span
            className={`pointer-events-none absolute rounded-full transition-all duration-150 ${indicatorPosClass} ${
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
          />
        )}
      </button>
    );
  },
);
