import React, { useRef, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { AppWindow } from "@phosphor-icons/react";
import type { DockAppGroup, Edge, PillScale } from "../types";

const EASE_BORDA = [0.02, 0.72, 0.15, 0.99] as const;
const EASE_CLOSE = [0.43, 0.1, 0.43, 0.98] as const;
const CSS_EASE_OPEN = "cubic-bezier(0.02, 0.72, 0.15, 0.99)";
const CSS_EASE_CLOSE = "cubic-bezier(0.43, 0.1, 0.43, 0.98)";

const TRANSITION_BAR_OPEN = {
  width: { duration: 0.75, ease: EASE_BORDA },
  height: { duration: 0.75, ease: EASE_BORDA },
  opacity: { duration: 0.45, ease: EASE_BORDA },
  scale: { duration: 0.65, ease: EASE_BORDA },
};

const TRANSITION_BAR_CLOSE = {
  width: { duration: 0.62, ease: EASE_CLOSE },
  height: { duration: 0.62, ease: EASE_CLOSE },
  opacity: { duration: 0.36, ease: EASE_CLOSE },
  scale: { duration: 0.52, ease: EASE_CLOSE },
};

interface DockItemProps {
  app: DockAppGroup;
  index: number;
  edge: Edge;
  scaleMode: PillScale;
  indicatorStyle: string;
  magnification: number;
  mouseRestAxis: number | null;
  isPreviewOpen: boolean;
  suppressTooltip: boolean;
  onClick: () => void;
  onMiddleClick: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
  onHoverEnter: (app: DockAppGroup, el: HTMLButtonElement) => void;
  onHoverLeave: (app: DockAppGroup) => void;
  acceptDrop: boolean;
  onDragStartApp?: (id: string) => void;
  onDragEndApp?: () => void;
  onDropOnApp?: (targetId: string) => void;
}

export const DockItem: React.FC<DockItemProps> = React.memo(
  ({
    app,
    index,
    edge,
    scaleMode,
    indicatorStyle,
    magnification,
    mouseRestAxis,
    isPreviewOpen,
    suppressTooltip,
    onClick,
    onMiddleClick,
    onContextMenu,
    onHoverEnter,
    onHoverLeave,
    acceptDrop,
    onDragStartApp,
    onDragEndApp,
    onDropOnApp,
  }) => {
    const btnRef = useRef<HTMLButtonElement | null>(null);
    const [hovered, setHovered] = useState(false);

    const isVertical = edge === "left" || edge === "right";
    const baseSize =
      scaleMode === "compact" ? 34 : scaleMode === "comfortable" ? 42 : 38;
    const restSlot = baseSize + 4;
    const iconSizeClass =
      scaleMode === "compact"
        ? "w-[20px] h-[20px]"
        : scaleMode === "comfortable"
          ? "w-[25px] h-[25px]"
          : "w-[22px] h-[22px]";

    // Pure mathematical resting center by index — NEVER reads live shifting offsetLeft,
    // completely eliminating magnification feedback jitter ("tremelique")!
    let influence = 0;
    if (mouseRestAxis !== null && magnification > 0.01) {
      const restCenter = (index + 0.5) * restSlot;
      const dist = Math.abs(mouseRestAxis - restCenter);
      const radius = 92;
      if (dist < radius) {
        influence = Math.cos((dist / radius) * (Math.PI / 2));
      }
    }

    // Whole-bar Notch Pixel magnification with 750ms cubic-bezier(0.02, 0.72, 0.15, 0.99) inertia.
    // 4px resting slot padding replaces flex-gap so closing a window has ZERO unmount step.
    const extraSlot = influence * (15 * magnification);
    const slotAxisSize = Math.round((restSlot + extraSlot) * 10) / 10;
    const iconScale = 1 + influence * (0.34 * magnification);
    const iconLift = influence * (3.4 * magnification + 0.4);
    const targetScale = hovered ? Math.max(iconScale, 1.08) : iconScale;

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

    const indicatorDimensions = (() => {
      if (indicatorStyle === "dot") {
        return app.isActive
          ? "w-[5px] h-[5px]"
          : multiCount > 1
            ? "w-[4.5px] h-[4.5px]"
            : "w-[4px] h-[4px]";
      }
      if (indicatorStyle === "bar") {
        return isVertical
          ? app.isActive
            ? "w-[2.5px] h-[16px]"
            : multiCount > 1
              ? "w-[2.5px] h-[10px]"
              : "w-[2.5px] h-[6px]"
          : app.isActive
            ? "h-[2.5px] w-[18px]"
            : multiCount > 1
              ? "h-[2.5px] w-[11px]"
              : "h-[2.5px] w-[6px]";
      }
      return isVertical
        ? app.isActive
          ? "w-[3px] h-[11px]"
          : multiCount > 1
            ? "w-[3px] h-[7px]"
            : "w-[3px] h-[4px]"
        : app.isActive
          ? "h-[3px] w-[13px]"
          : multiCount > 1
            ? "h-[3px] w-[8px]"
            : "h-[3px] w-[4px]";
    })();

    const slotEase = mouseRestAxis === null ? CSS_EASE_CLOSE : CSS_EASE_OPEN;
    const slotDuration = mouseRestAxis === null ? "620ms" : "750ms";
    const iconEase =
      mouseRestAxis === null && !hovered ? CSS_EASE_CLOSE : CSS_EASE_OPEN;

    return (
      <motion.div
        initial={
          isVertical
            ? { opacity: 0, height: 0, scale: 0.7 }
            : { opacity: 0, width: 0, scale: 0.7 }
        }
        animate={
          isVertical
            ? {
                opacity: 1,
                height: "auto",
                scale: 1,
                transition: TRANSITION_BAR_OPEN,
              }
            : {
                opacity: 1,
                width: "auto",
                scale: 1,
                transition: TRANSITION_BAR_OPEN,
              }
        }
        exit={
          isVertical
            ? {
                opacity: 0,
                height: 0,
                scale: 0.7,
                transition: TRANSITION_BAR_CLOSE,
              }
            : {
                opacity: 0,
                width: 0,
                scale: 0.7,
                transition: TRANSITION_BAR_CLOSE,
              }
        }
        className="relative flex items-center justify-center shrink-0 overflow-visible"
      >
        {/* Inner inertial magnification slot: opens with EASE_BORDA (750ms), relaxes with EASE_CLOSE */}
        <div
          onDragOver={(e) => {
            if (acceptDrop) {
              e.preventDefault();
              e.dataTransfer.dropEffect = "move";
            }
          }}
          onDrop={(e) => {
            e.preventDefault();
            if (acceptDrop) onDropOnApp?.(app.id);
          }}
          style={{
            width: isVertical ? baseSize : slotAxisSize,
            height: isVertical ? slotAxisSize : baseSize,
            transition: `width ${slotDuration} ${slotEase}, height ${slotDuration} ${slotEase}`,
          }}
          className="flex items-center justify-center shrink-0 overflow-visible"
        >
          <button
            ref={btnRef}
            type="button"
            draggable
            onDragStart={(e) => {
              e.dataTransfer.setData("text/plain", app.id);
              e.dataTransfer.effectAllowed = "move";
              setHovered(false);
              onDragStartApp?.(app.id);
            }}
            onDragEnd={() => onDragEndApp?.()}
            onMouseEnter={() => {
              setHovered(true);
              if (btnRef.current) {
                onHoverEnter(app, btnRef.current);
              }
            }}
            onMouseLeave={() => {
              setHovered(false);
              onHoverLeave(app);
            }}
            onMouseDown={(e) => {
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
              minWidth: baseSize,
              minHeight: baseSize,
            }}
            className={`group relative aspect-square flex items-center justify-center rounded-[11px] transition-colors duration-150 cursor-pointer shrink-0 active:scale-[0.9] ${
              isPreviewOpen
                ? "bg-white/[0.12] border border-[#2a2a30]"
                : app.isFlashing
                  ? "bg-amber-500/20 border border-amber-400/40 animate-pulse"
                  : app.isActive
                    ? "bg-white/[0.08]"
                    : "hover:bg-white/[0.08]"
            }`}
          >
            <AnimatePresence>
              {hovered && !suppressTooltip && !isPreviewOpen && (
                <motion.div
                  initial={{ opacity: 0, scale: 0.94 }}
                  animate={{
                    opacity: 1,
                    scale: 1,
                    transition: { duration: 0.16, ease: EASE_BORDA },
                  }}
                  exit={{
                    opacity: 0,
                    scale: 0.95,
                    transition: { duration: 0.16, ease: EASE_CLOSE },
                  }}
                  className={`pointer-events-none absolute z-50 whitespace-nowrap px-2.5 py-1 rounded-lg bg-[#09090b] border border-[#222228] shadow-[0_4px_12px_rgba(0,0,0,0.45)] text-[11px] font-medium text-zinc-100 ${tooltipPosClass}`}
                >
                  {labelText}
                </motion.div>
              )}
            </AnimatePresence>

            <span
              style={{
                transform: `translate3d(${liftX.toFixed(2)}px, ${liftY.toFixed(2)}px, 0) scale(${targetScale.toFixed(3)})`,
                transition: `transform 560ms ${iconEase}`,
                willChange: "transform",
              }}
              className="flex items-center justify-center pointer-events-none aspect-square"
            >
              {app.iconDataUrl ? (
                <img
                  src={app.iconDataUrl}
                  alt={app.name}
                  draggable={false}
                  className={`${iconSizeClass} aspect-square object-contain pointer-events-none`}
                />
              ) : (
                <AppWindow
                  size={18}
                  weight="regular"
                  className="text-zinc-300 pointer-events-none"
                />
              )}
            </span>

            {app.isOpen && (
              <span
                style={
                  app.isActive
                    ? { backgroundColor: "var(--borda-accent)" }
                    : undefined
                }
                className={`pointer-events-none absolute rounded-full transition-all duration-150 ${indicatorPosClass} ${indicatorDimensions} ${
                  app.isActive
                    ? ""
                    : multiCount > 1
                      ? "bg-zinc-400"
                      : "bg-zinc-600"
                }`}
              />
            )}
          </button>
        </div>
      </motion.div>
    );
  },
);
