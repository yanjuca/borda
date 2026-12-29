import React, { useEffect, useState } from "react";
import { motion } from "motion/react";

interface ClockButtonProps {
  isVertical: boolean;
  isActive: boolean;
  showDate: boolean;
  clock24h: boolean;
  showSeconds: boolean;
  onClick: () => void;
}

/**
 * Isolated clock trigger button — clean Rubik time with zero clutter.
 */
export const ClockButton: React.FC<ClockButtonProps> = React.memo(
  ({ isVertical, isActive, showDate, clock24h, showSeconds, onClick }) => {
    const [now, setNow] = useState(() => new Date());

    useEffect(() => {
      const id = window.setInterval(() => setNow(new Date()), 1000);
      return () => window.clearInterval(id);
    }, []);

    const rawHours = now.getHours();
    const displayHours = clock24h ? rawHours : rawHours % 12 || 12;
    const hoursStr = displayHours.toString().padStart(2, "0");
    const minsStr = now.getMinutes().toString().padStart(2, "0");
    const secsStr = now.getSeconds().toString().padStart(2, "0");
    const ampm = rawHours >= 12 ? "PM" : "AM";

    const dayNum = now.getDate().toString().padStart(2, "0");
    const monthShort = now
      .toLocaleDateString("pt-BR", { month: "short" })
      .replace(".", "");
    const weekdayShort = now
      .toLocaleDateString("pt-BR", { weekday: "short" })
      .replace(".", "");

    return (
      <motion.button
        whileTap={{ scale: 0.94 }}
        type="button"
        onClick={onClick}
        aria-label="Abrir notificações e calendário"
        className={`flex items-center justify-center rounded-xl transition-colors cursor-pointer shrink-0 ${
          isVertical
            ? "flex-col leading-none py-1.5 px-1.5 gap-0.5 min-w-[38px]"
            : "flex-row gap-2 px-2.5 h-8"
        } ${
          isActive
            ? "text-white opacity-100"
            : "text-zinc-300 hover:text-white"
        }`}
      >
        {isVertical ? (
          <>
            <span className="font-display font-medium text-[14px] leading-none text-white tabular-nums">
              {hoursStr}
            </span>
            <span className="font-display font-medium text-[13px] leading-none text-zinc-400 tabular-nums">
              {minsStr}
            </span>
            {showDate && (
              <span className="text-[9px] font-medium text-zinc-500 uppercase mt-0.5 tabular-nums">
                {dayNum} {monthShort.slice(0, 3)}
              </span>
            )}
          </>
        ) : (
          <>
            <span className="font-display font-medium text-[15.5px] leading-none text-white tabular-nums">
              {hoursStr}:{minsStr}
              {showSeconds && (
                <span className="text-zinc-500">:{secsStr}</span>
              )}
              {!clock24h && (
                <span className="ml-1 font-sans text-[10px] font-medium text-zinc-400">
                  {ampm}
                </span>
              )}
            </span>
            {showDate && (
              <span className="text-[11px] text-zinc-400 capitalize tracking-tight">
                {weekdayShort}, {dayNum} {monthShort}
              </span>
            )}
          </>
        )}
      </motion.button>
    );
  },
);
