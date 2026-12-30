import React, { useMemo, useState } from "react";
import {
  AppWindow,
  ArrowSquareOut,
  Bell,
  BellSlash,
  CaretLeft,
  CaretRight,
  Trash,
  X,
} from "@phosphor-icons/react";
import { AbyssBackdrop } from "../AbyssBackdrop";
import type { Edge, NotificationItem, NotificationsState } from "../../types";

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
  edge: Edge;
  clock24h: boolean;
  notifications: NotificationsState | null;
  onActivateNotification: (item: NotificationItem) => void;
  onDismissNotification: (item: NotificationItem) => void;
  onClearAllNotifications: () => void;
  onOpenNotificationSettings: () => void;
}

/**
 * Editorial TimeSpot-inspired flat OLED Notification & Calendar panel (344px).
 * Zero nested boxes, zero dividers, loose bold Phosphor icons, inverted white today pill.
 */
export const CalendarPanel: React.FC<CalendarPanelProps> = ({
  now,
  edge,
  clock24h,
  notifications,
  onActivateNotification,
  onDismissNotification,
  onClearAllNotifications,
  onOpenNotificationSettings,
}) => {
  const [viewYear, setViewYear] = useState(now.getFullYear());
  const [viewMonth, setViewMonth] = useState(now.getMonth());
  const [dndLocal, setDndLocal] = useState(false);

  const weekdayLabel = useMemo(() => {
    const formatted = now.toLocaleDateString("pt-BR", { weekday: "long" });
    return formatted.charAt(0).toUpperCase() + formatted.slice(1);
  }, [now]);

  const dayMonthLabel = useMemo(() => {
    return now.toLocaleDateString("pt-BR", {
      day: "numeric",
      month: "long",
    });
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

  const items = notifications?.items ?? [];

  return (
    <div className="relative borda-abyss-bg rounded-[inherit] w-full min-w-[364px] max-w-[calc(100vw-32px)] max-h-[460px] px-4 pt-4 pb-3.5 flex flex-col gap-3.5 overflow-y-auto borda-scroll">
      <AbyssBackdrop weldEdge={edge} />

      {/* ── Top: Hero Clock + Date ── */}
      <div className="flex items-center justify-between gap-3">
        <div className="font-display font-medium text-[31px] leading-[0.95] text-white tabular-nums tracking-[-0.03em] shrink-0">
          {now.toLocaleTimeString("pt-BR", {
            hour: "2-digit",
            minute: "2-digit",
            second: "2-digit",
            hour12: !clock24h,
          })}
        </div>
        <div className="flex flex-col items-end text-right min-w-0">
          <div className="text-[13.5px] font-medium text-zinc-200 leading-tight truncate max-w-full">
            {weekdayLabel}
          </div>
          <div className="flex items-center gap-2 mt-0.5">
            <span className="text-[12.5px] text-zinc-500 truncate">
              {dayMonthLabel}
            </span>
            {!isViewingCurrentMonth && (
              <button
                type="button"
                onClick={goToday}
                className="text-[12.5px] font-medium text-zinc-300 hover:text-white cursor-pointer transition-colors shrink-0"
              >
                Hoje
              </button>
            )}
          </div>
        </div>
      </div>

      {/* ── Middle: Flat Monthly Calendar ── */}
      <div className="flex flex-col gap-1.5">
        <div className="flex items-center justify-between">
          <span className="font-display font-medium text-[16px] leading-none text-zinc-200">
            {MONTHS[viewMonth]} {viewYear}
          </span>
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={goPrev}
              aria-label="Mês anterior"
              className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all"
            >
              <CaretLeft size={14} weight="bold" />
            </button>
            <button
              type="button"
              onClick={goNext}
              aria-label="Próximo mês"
              className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all"
            >
              <CaretRight size={14} weight="bold" />
            </button>
          </div>
        </div>

        <div className="grid grid-cols-7 gap-y-0.5 text-center">
          {WEEKDAYS.map((wd, idx) => (
            <span
              key={idx}
              className="text-[11.5px] font-medium text-zinc-500 pb-0.5"
            >
              {wd}
            </span>
          ))}
          {days.map((cell, idx) => (
            <div
              key={idx}
              className={`h-7 w-7 mx-auto flex items-center justify-center rounded-full text-[13px] tabular-nums transition-colors ${
                cell.isToday
                  ? "bg-[#f4f4f5] text-black font-semibold"
                  : cell.inMonth
                    ? "text-zinc-300"
                    : "text-zinc-700"
              }`}
            >
              {cell.day}
            </div>
          ))}
        </div>
      </div>

      {/* ── Bottom: Notifications List stacked cleanly below Calendar (Win + N) ── */}
      <div className="flex flex-col gap-2 min-w-0">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <span className="font-display font-medium text-[16.5px] leading-none text-zinc-100 truncate">
              Notificações
            </span>
            {items.length > 0 && (
              <span className="text-[13px] text-zinc-500 tabular-nums shrink-0">
                {items.length}
              </span>
            )}
          </div>

          <div className="flex items-center gap-3 shrink-0">
            <button
              type="button"
              onClick={() => setDndLocal((v) => !v)}
              aria-label={dndLocal ? "Desativar Não Perturbe" : "Não Perturbe"}
              className={`active:scale-90 cursor-pointer transition-all ${
                dndLocal ? "text-white" : "text-zinc-500 hover:text-white"
              }`}
            >
              {dndLocal ? (
                <BellSlash size={15} weight="bold" />
              ) : (
                <Bell size={15} weight="bold" />
              )}
            </button>

            {items.length > 0 && (
              <button
                type="button"
                onClick={onClearAllNotifications}
                aria-label="Limpar todas"
                className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all"
              >
                <Trash size={15} weight="bold" />
              </button>
            )}

            <button
              type="button"
              onClick={onOpenNotificationSettings}
              aria-label="Configurações de Notificações"
              className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all"
            >
              <ArrowSquareOut size={15} weight="bold" />
            </button>
          </div>
        </div>

        {items.length === 0 ? (
          <div className="py-1.5 text-[13px] text-zinc-500">
            {dndLocal
              ? "Modo Não Perturbe ativo."
              : "Nenhuma notificação pendente."}
          </div>
        ) : (
          <div className="flex flex-col gap-1.5 max-h-[126px] overflow-y-auto borda-scroll pr-0.5">
            {items.map((item) => (
              <div
                key={item.id}
                onClick={() => onActivateNotification(item)}
                className="group px-2.5 py-2 rounded-xl bg-white/[0.03] hover:bg-white/[0.06] flex items-start justify-between gap-2 cursor-pointer transition-colors"
              >
                <div className="flex items-start gap-2 min-w-0">
                  {item.iconDataUrl ? (
                    <img
                      src={item.iconDataUrl}
                      alt={item.appName}
                      className="w-3.5 h-3.5 aspect-square object-contain mt-1 shrink-0"
                    />
                  ) : (
                    <AppWindow
                      size={14}
                      weight="bold"
                      className="text-zinc-500 mt-1 shrink-0"
                    />
                  )}
                  <div className="min-w-0">
                    <div className="text-[11.5px] text-zinc-500 truncate">
                      {item.appName}
                    </div>
                    <div className="text-[13.5px] font-medium text-zinc-100 truncate">
                      {item.title}
                    </div>
                    {item.body && (
                      <div className="text-[12.5px] text-zinc-400 line-clamp-2 mt-0.5 leading-snug">
                        {item.body}
                      </div>
                    )}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onDismissNotification(item);
                  }}
                  aria-label="Dispensar"
                  className="opacity-0 group-hover:opacity-100 text-zinc-500 hover:text-white cursor-pointer shrink-0 transition-opacity"
                >
                  <X size={12} weight="bold" />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
};
