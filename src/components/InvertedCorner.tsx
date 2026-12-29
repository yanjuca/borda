import React from "react";

/**
 * Concave inverted border-radius SVG fillet ("notch ear") that organically welds
 * a fixed-size panel onto a wider or narrower bar with zero seam line.
 *
 * `quadrant` specifies which corner of the 16x16 box is FILLED (solid OLED):
 * - "br": solid at bottom-right (sits on the LEFT of a panel above a bottom bar)
 * - "bl": solid at bottom-left  (sits on the RIGHT of a panel above a bottom bar)
 * - "tr": solid at top-right    (sits on the LEFT of a panel below a top bar)
 * - "tl": solid at top-left     (sits on the RIGHT of a panel below a top bar)
 */
interface InvertedCornerProps {
  quadrant: "br" | "bl" | "tr" | "tl";
  size?: number;
  className?: string;
}

export const InvertedCorner: React.FC<InvertedCornerProps> = ({
  quadrant,
  size = 16,
  className = "",
}) => {
  const transform =
    quadrant === "br"
      ? undefined
      : quadrant === "bl"
        ? "scale(-1, 1)"
        : quadrant === "tr"
          ? "scale(1, -1)"
          : "scale(-1, -1)";

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      aria-hidden="true"
      style={{ transform }}
      className={`pointer-events-none block shrink-0 overflow-visible ${className}`}
    >
      {/* Solid surface fill (slightly overdrawn 0.5px on straight legs to guarantee zero hairline seams) */}
      <path
        d="M 16.5 -0.5 L 16.5 16.5 L -0.5 16.5 L 0 16 A 16 16 0 0 0 16 0 Z"
        fill="rgba(var(--borda-surface-rgb), var(--borda-surface-opacity))"
      />
      {/* Crisp dark border arc joining the vertical panel border and horizontal bar border */}
      <path
        d="M 16 0 A 16 16 0 0 1 0 16"
        fill="none"
        stroke="var(--borda-border)"
        strokeWidth="1"
      />
    </svg>
  );
};
