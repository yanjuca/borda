import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  ClipboardText,
  Image as ImageIcon,
  LinkSimple,
  MagnifyingGlass,
  PushPin,
  Trash,
  X,
} from "@phosphor-icons/react";
import type { ClipboardItem } from "../../types";

interface ClipboardPanelProps {
  floating: boolean;
  items: ClipboardItem[];
  onPasteItem: (id: string, autoPaste: boolean) => void;
  onTogglePin: (id: string) => void;
  onDeleteItem: (id: string) => void;
  onClearAll: () => void;
  onDismiss: () => void;
}

const HEX_COLOR_RE = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
const URL_RE = /^https?:\/\/\S+$/i;

function formatRelativeTime(timestampMs: number, nowMs: number): string {
  const diffSec = Math.max(0, Math.floor((nowMs - timestampMs) / 1000));
  if (diffSec < 45) return "agora";
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin}m`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h`;
  const diffDay = Math.floor(diffHr / 24);
  return `${diffDay}d`;
}

function normalize(value: string): string {
  return value
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .trim();
}

export const ClipboardPanel: React.FC<ClipboardPanelProps> = ({
  floating,
  items,
  onPasteItem,
  onTogglePin,
  onDeleteItem,
  onClearAll,
  onDismiss,
}) => {
  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [nowMs] = useState(() => Date.now());

  const inputRef = useRef<HTMLInputElement | null>(null);
  const rowRefs = useRef<Map<string, HTMLDivElement>>(new Map());

  useEffect(() => {
    const focusInput = () => inputRef.current?.focus();
    focusInput();
    const raf = requestAnimationFrame(focusInput);
    const t1 = window.setTimeout(focusInput, 45);
    const t2 = window.setTimeout(focusInput, 120);
    return () => {
      cancelAnimationFrame(raf);
      window.clearTimeout(t1);
      window.clearTimeout(t2);
    };
  }, []);

  const filtered = useMemo(() => {
    const q = normalize(query);
    if (!q) return items;
    return items.filter((item) => {
      if (item.kind === "image") {
        return (
          normalize(item.preview).includes(q) ||
          "imagem image print screenshot".includes(q)
        );
      }
      const haystack = normalize(item.text || item.preview);
      return haystack.includes(q);
    });
  }, [items, query]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  useEffect(() => {
    if (selectedIndex >= filtered.length && filtered.length > 0) {
      setSelectedIndex(filtered.length - 1);
    }
  }, [filtered.length, selectedIndex]);

  useEffect(() => {
    const activeItem = filtered[selectedIndex];
    if (!activeItem) return;
    const el = rowRefs.current.get(activeItem.id);
    el?.scrollIntoView({ block: "nearest" });
  }, [selectedIndex, filtered]);

  const hasUnpinned = useMemo(() => items.some((i) => !i.pinned), [items]);

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onDismiss();
      return;
    }

    if (filtered.length === 0) return;

    if (e.key === "ArrowDown") {
      e.preventDefault();
      setSelectedIndex((prev) => (prev + 1) % filtered.length);
      return;
    }
    if (e.key === "ArrowUp") {
      e.preventDefault();
      setSelectedIndex(
        (prev) => (prev - 1 + filtered.length) % filtered.length,
      );
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      const target = filtered[selectedIndex] ?? filtered[0];
      if (target) {
        onPasteItem(target.id, !e.shiftKey);
      }
      return;
    }
    if (e.key === "Delete" && query.length === 0) {
      e.preventDefault();
      const target = filtered[selectedIndex];
      if (target) onDeleteItem(target.id);
      return;
    }
    if (e.ctrlKey && e.key.toLowerCase() === "p") {
      e.preventDefault();
      const target = filtered[selectedIndex];
      if (target) onTogglePin(target.id);
    }
  };

  return (
    <div
      onKeyDown={handleKeyDown}
      className={`relative bg-black rounded-[inherit] max-w-[calc(100vw-32px)] flex flex-col ${
        floating ? "w-[520px]" : "w-full min-w-0"
      }`}
    >
      {/* ── Top Search + Clear Row ── */}
      <div className="flex items-center gap-3 px-4 pt-3.5 pb-2.5">
        <MagnifyingGlass
          size={18}
          weight="bold"
          className="text-zinc-500 shrink-0"
        />
        <input
          ref={inputRef}
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Histórico do clipboard..."
          spellCheck={false}
          autoComplete="off"
          className="flex-1 min-w-0 bg-transparent text-[15.5px] font-medium text-white placeholder:text-zinc-600 outline-none select-text"
        />
        {query.length > 0 && (
          <button
            type="button"
            onClick={() => {
              setQuery("");
              inputRef.current?.focus();
            }}
            aria-label="Limpar busca"
            className="text-zinc-500 hover:text-white active:scale-90 cursor-pointer transition-all shrink-0"
          >
            <X size={15} weight="bold" />
          </button>
        )}
        {hasUnpinned && (
          <button
            type="button"
            onClick={onClearAll}
            aria-label="Limpar itens não fixados"
            className="text-[12.5px] text-zinc-500 hover:text-red-300 active:scale-95 cursor-pointer transition-all shrink-0"
          >
            Limpar
          </button>
        )}
      </div>

      {/* ── Clipboard Items List ── */}
      <div className="px-2.5 pb-2.5 max-h-[340px] overflow-y-auto borda-scroll flex flex-col gap-1">
        {filtered.length === 0 ? (
          <div className="py-8 px-4 flex flex-col items-center justify-center gap-2 text-center">
            <ClipboardText
              size={24}
              weight="regular"
              className="text-zinc-700"
            />
            <span className="text-[14px] text-zinc-500">
              {items.length === 0
                ? "Nada copiado ainda — use Ctrl+C ou Win+Shift+S."
                : "Nenhum item encontrado no histórico."}
            </span>
          </div>
        ) : (
          filtered.map((item, idx) => {
            const active = idx === selectedIndex;
            const trimmed = item.preview.trim();
            const isHex = item.kind === "text" && HEX_COLOR_RE.test(trimmed);
            const isUrl = item.kind === "text" && URL_RE.test(trimmed);

            return (
              <div
                key={item.id}
                ref={(el) => {
                  if (el) rowRefs.current.set(item.id, el);
                  else rowRefs.current.delete(item.id);
                }}
                role="button"
                tabIndex={-1}
                onMouseEnter={() => setSelectedIndex(idx)}
                onClick={(e) => onPasteItem(item.id, !e.shiftKey)}
                style={
                  active
                    ? {
                        backgroundColor: "rgba(var(--borda-accent-rgb), 0.12)",
                      }
                    : undefined
                }
                className="group relative flex items-center gap-3 px-3 py-2.5 rounded-xl text-left cursor-pointer transition-colors"
              >
                {/* Luminous accent sliver */}
                <span
                  style={
                    active
                      ? { backgroundColor: "var(--borda-accent)" }
                      : undefined
                  }
                  className={`w-[2.5px] h-5 rounded-full shrink-0 transition-opacity ${
                    active ? "opacity-100 borda-indicator-glow" : "opacity-0"
                  }`}
                />

                {/* Content */}
                {item.kind === "image" && item.imageThumbDataUrl ? (
                  <div className="flex items-center gap-3 flex-1 min-w-0">
                    <img
                      src={item.imageThumbDataUrl}
                      alt={item.preview}
                      draggable={false}
                      className="h-12 max-w-[140px] rounded-lg object-cover border border-white/[0.08] shrink-0"
                    />
                    <div className="min-w-0 flex-1">
                      <div
                        className={`text-[14px] truncate ${
                          active ? "text-white font-medium" : "text-zinc-200"
                        }`}
                      >
                        Imagem copiada
                      </div>
                      <div className="text-[12px] text-zinc-500 tabular-nums mt-0.5 flex items-center gap-1.5">
                        <ImageIcon size={13} weight="bold" />
                        <span>
                          {item.imageWidth && item.imageHeight
                            ? `${item.imageWidth} × ${item.imageHeight}`
                            : "Captura"}
                        </span>
                      </div>
                    </div>
                  </div>
                ) : (
                  <div className="flex items-center gap-2.5 flex-1 min-w-0">
                    {isHex && (
                      <span
                        style={{ backgroundColor: trimmed }}
                        className="w-4 h-4 rounded-full border border-white/25 shrink-0"
                      />
                    )}
                    {isUrl && (
                      <LinkSimple
                        size={15}
                        weight="bold"
                        className={
                          active
                            ? "text-white shrink-0"
                            : "text-zinc-500 shrink-0"
                        }
                      />
                    )}
                    <div
                      className={`flex-1 min-w-0 text-[14px] leading-snug line-clamp-2 break-words transition-colors ${
                        active
                          ? "text-white font-medium"
                          : "text-zinc-300 group-hover:text-white"
                      }`}
                    >
                      {item.preview}
                    </div>
                  </div>
                )}

                {/* Right timestamp + quick pin/delete actions */}
                <div className="flex items-center gap-2 shrink-0">
                  <span className="text-[12px] text-zinc-600 tabular-nums">
                    {formatRelativeTime(item.timestampMs, nowMs)}
                  </span>

                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onTogglePin(item.id);
                    }}
                    aria-label={item.pinned ? "Desafixar item" : "Fixar item"}
                    style={
                      item.pinned ? { color: "var(--borda-accent)" } : undefined
                    }
                    className={`active:scale-90 cursor-pointer transition-all ${
                      item.pinned
                        ? "opacity-100"
                        : "opacity-0 group-hover:opacity-100 text-zinc-500 hover:text-white"
                    }`}
                  >
                    <PushPin
                      size={14}
                      weight={item.pinned ? "fill" : "bold"}
                    />
                  </button>

                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onDeleteItem(item.id);
                    }}
                    aria-label="Remover item"
                    className="opacity-0 group-hover:opacity-100 text-zinc-500 hover:text-red-400 active:scale-90 cursor-pointer transition-all"
                  >
                    <Trash size={14} weight="bold" />
                  </button>
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
