import React, { useEffect, useState } from "react";
import { motion } from "motion/react";

interface ClockButtonProps {
  isVertical: boolean;
  isActive: boolean;
  onClick: () => void;
}

/**
 * Isolated clock component so the 1-second timer never re-renders the dock or icons.
 */
export const ClockButton: React.FC<ClockButtonProps> = React.memo(
  ({ isVertical, isActive, onClick }) => {
    const [now, setNow] = useState(() => new Date());

    useEffect(() => {
      const id = window.setInterval(() => setNow(new Date()), 1000);
      return () => window.clearInterval(id);
    }, []);

    const hoursStr = now.getHours().toString().padStart(2, "0");
    const minsStr = now.getMinutes().toString().padStart(2, "0");

    return (
      <motion.button
        whileTap={{ scale: 0.94 }}
        type="button"
        onClick={onClick}
        className={`flex items-center justify-center rounded-lg transition-colors cursor-pointer tabular-nums font-medium ${
          isVertical
            ? "flex-col leading-none py-1 px-1.5 text-[11px] gap-0.5"
            : "px-2 h-7 text-[12px]"
        } ${
          isActive
            ? "bg-white/[0.15] text-white"
            : "text-zinc-100 hover:bg-white/[0.08]"
        }`}
      >
        {isVertical ? (
          <>
            <span>{hoursStr}</span>
            <span className="text-zinc-400">{minsStr}</span>
          </>
        ) : (
          <span>
            {hoursStr}:{minsStr}
          </span>
        )}
      </motion.button>
    );
  },
);
