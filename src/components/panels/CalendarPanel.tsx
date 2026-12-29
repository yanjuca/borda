import React, { useMemo, useState } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";

const WEEKDAYS = ["D", "S", "T", "Q", "Q", "S", "S"];
const MONTHS = [
  "Janeiro",
  "Fevereiro",
  "Março",
  "Abril",
  "Maio",
  "Junho",
  "Julho",
  "Agosto",
  "Setembro",
  "Outubro",
  "Novembro",
  "Dezembro",
];

interface CalendarPanelProps {
  now: Date;
}

export const CalendarPanel: React.FC<CalendarPanelProps> = ({ now }) => {
  const [viewYear, setViewYear] = useState(now.getFullYear());
  const [viewMonth, setViewMonth] = useState(now.getMonth());

  const fullDateLabel = useMemo(() => {
    const formatted = now.toLocaleDateString("pt-BR", {
      weekday: "long",
      day: "numeric",
      month: "long",
    });
    return formatted.charAt(0).toUpperCase() + formatted.slice(1);
  }, [now]);

  const days = useMemo(() => {
    const firstDayOfMonth = new Date(viewYear, viewMonth, 1).getDay();
    const daysInMonth = new Date(viewYear, viewMonth + 1, 0).getDate();
    const daysInPrevMonth = new Date(viewYear, viewMonth, 0).getDate();

    const cells: { day: number; inMonth: boolean; isToday: boolean }[] = [];

    for (let i = firstDayOfMonth - 1; i >= 0; i--) {
      cells.push({ day: daysInPrevMonth - i, inMonth: false, isToday: false });
    }

    const todayY = now.getFullYear();
    const todayM = now.getMonth();
    const todayD = now.getDate();

    for (let d = 1; d <= daysInMonth; d++) {
      cells.push({
        day: d,
        inMonth: true,
        isToday: viewYear === todayY && viewMonth === todayM && d === todayD,
      });
    }

    while (cells.length < 42) {
      cells.push({
        day: cells.length - (firstDayOfMonth + daysInMonth) + 1,
        inMonth: false,
        isToday: false,
      });
    }

    return cells;
  }, [viewYear, viewMonth, now]);

  const goPrev = () => {
    if (viewMonth === 0) {
      setViewMonth(11);
      setViewYear((y) => y - 1);
    } else {
      setViewMonth((m) => m - 1);
    }
  };

  const goNext = () => {
    if (viewMonth === 11) {
      setViewMonth(0);
      setViewYear((y) => y + 1);
    } else {
      setViewMonth((m) => m + 1);
    }
  };

  const goToday = () => {
    setViewYear(now.getFullYear());
    setViewMonth(now.getMonth());
  };

  const isViewingCurrentMonth =
    viewYear === now.getFullYear() && viewMonth === now.getMonth();

  return (
    <div className="w-[274px] p-3 flex flex-col gap-2.5">
      {/* Header with live time & date */}
      <div className="flex items-baseline justify-between pb-2 border-b border-white/[0.08]">
        <div>
          <div className="text-[20px] font-semibold tracking-tight text-white tabular-nums leading-none">
            {now.toLocaleTimeString("pt-BR", {
              hour: "2-digit",
              minute: "2-digit",
              second: "2-digit",
            })}
          </div>
          <div className="text-[11px] text-zinc-400 mt-1">{fullDateLabel}</div>
        </div>
        {!isViewingCurrentMonth && (
          <button
            type="button"
            onClick={goToday}
            className="px-2 py-0.5 rounded-md bg-white/[0.09] hover:bg-white/[0.15] text-[10.5px] text-zinc-200 cursor-pointer transition-colors"
          >
            Hoje
          </button>
        )}
      </div>

      {/* Month nav */}
      <div className="flex items-center justify-between px-0.5">
        <span className="text-[12.5px] font-medium text-zinc-100">
          {MONTHS[viewMonth]} {viewYear}
        </span>
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={goPrev}
            className="p-1 rounded-md text-zinc-400 hover:text-white hover:bg-white/[0.08] cursor-pointer transition-colors"
          >
            <ChevronLeft className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={goNext}
            className="p-1 rounded-md text-zinc-400 hover:text-white hover:bg-white/[0.08] cursor-pointer transition-colors"
          >
            <ChevronRight className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {/* Calendar grid */}
      <div className="grid grid-cols-7 gap-y-1 text-center">
        {WEEKDAYS.map((wd, idx) => (
          <span
            key={idx}
            className="text-[10px] font-medium text-zinc-500 pb-0.5"
          >
            {wd}
          </span>
        ))}
        {days.map((cell, idx) => (
          <div
            key={idx}
            className={`h-7 w-7 mx-auto flex items-center justify-center rounded-lg text-[11.5px] tabular-nums transition-colors ${
              cell.isToday
                ? "bg-white text-black font-semibold shadow-[0_0_12px_rgba(255,255,255,0.35)]"
                : cell.inMonth
                  ? "text-zinc-200 hover:bg-white/[0.07]"
                  : "text-zinc-600"
            }`}
          >
            {cell.day}
          </div>
        ))}
      </div>
    </div>
  );
};
