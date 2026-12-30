import React from "react";
import type { Edge } from "../types";

/**
 * Steam Big Picture 2012-inspired underwater gaseous mist illuminated through
 * a 4px halftone dot-matrix mask (visible when data-theme="abyss").
 * Smoothly fades to transparent toward `weldEdge` so there is zero hard seam
 * where a panel meets the taskbar.
 */
export const AbyssBackdrop: React.FC<{
  intensity?: "normal" | "subtle";
  weldEdge?: Edge;
}> = React.memo(({ intensity = "normal", weldEdge }) => {
  const opacityClass = intensity === "subtle" ? "opacity-65" : "opacity-100";

  const fadeMask = (() => {
    switch (weldEdge) {
      case "bottom":
        return "linear-gradient(to bottom, rgba(0,0,0,0.9) 0%, rgba(0,0,0,0.85) 54%, rgba(0,0,0,0.28) 80%, transparent 100%)";
      case "top":
        return "linear-gradient(to top, rgba(0,0,0,0.9) 0%, rgba(0,0,0,0.85) 54%, rgba(0,0,0,0.28) 80%, transparent 100%)";
      case "left":
        return "linear-gradient(to left, rgba(0,0,0,0.9) 0%, rgba(0,0,0,0.85) 54%, rgba(0,0,0,0.28) 80%, transparent 100%)";
      case "right":
        return "linear-gradient(to right, rgba(0,0,0,0.9) 0%, rgba(0,0,0,0.85) 54%, rgba(0,0,0,0.28) 80%, transparent 100%)";
      default:
        return undefined;
    }
  })();

  return (
    <div
      aria-hidden="true"
      style={
        fadeMask
          ? { WebkitMaskImage: fadeMask, maskImage: fadeMask }
          : undefined
      }
      className={`borda-abyss-layer pointer-events-none absolute inset-0 overflow-hidden rounded-[inherit] z-0 ${opacityClass}`}
    >
      {/* Pure GPU radial-gradient underwater haze (ZERO filter:blur offscreen passes!) */}
      <div className="borda-abyss-haze-a" />

      {/* Big Picture 2012 halftone dot-matrix illuminated dynamically by 2 swirling gas plumes */}
      <div className="borda-abyss-dot-mask">
        <div className="borda-abyss-plume-1" />
        <div className="borda-abyss-plume-2" />
      </div>
    </div>
  );
});
