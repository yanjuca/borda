import React from "react";
import { motion } from "motion/react";
import { AppWindow, ExternalLink, RefreshCw, X } from "lucide-react";
import type { TrayItem } from "../../types";

interface TrayPanelProps {
  items: TrayItem[];
  onActivate: (item: TrayItem) => void;
  onClose: (item: TrayItem) => void;
  onRefresh: () => void;
  onOpenNativeOverflow: () => void;
}

export const TrayPanel: React.FC<TrayPanelProps> = ({
  items,
  onActivate,
  onClose,
  onRefresh,
  onOpenNativeOverflow,
}) => {
  return (
    <div className="w-[300px] p-2.5 flex flex-col gap-2">
      <div className="flex items-center justify-between px-1 pb-1.5 border-b border-white/[0.08]">
        <div className="flex items-center gap-1.5">
          <span className="text-[11px] font-medium uppercase tracking-wider text-zinc-400">
            Ícones Ocultos
          </span>
          <span className="text-[10px] px-1.5 py-0.2 rounded-full bg-white/[0.08] text-zinc-300 tabular-nums">
            {items.length}
          </span>
        </div>
        <button
          type="button"
          onClick={onRefresh}
          title="Atualizar bandeja"
          className="p-1 rounded-md text-zinc-400 hover:text-white hover:bg-white/[0.08] transition-colors cursor-pointer"
        >
          <RefreshCw className="w-3 h-3" />
        </button>
      </div>

      {items.length === 0 ? (
        <div className="py-5 text-center text-[12px] text-zinc-500">
          Nenhum app ativo na bandeja.
        </div>
      ) : (
        <div className="flex flex-col gap-0.5 max-h-[220px] overflow-y-auto borda-scroll">
          {items.map((item) => (
            <motion.div
              key={item.id}
              whileTap={{ scale: 0.985 }}
              onClick={() => onActivate(item)}
              title={item.tooltip}
              className="group flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg hover:bg-white/[0.08] cursor-pointer transition-colors"
            >
              <div className="flex items-center gap-2.5 min-w-0">
                {item.iconDataUrl ? (
                  <img
                    src={item.iconDataUrl}
                    alt={item.name}
                    className="w-4 h-4 object-contain shrink-0"
                  />
                ) : (
                  <AppWindow className="w-4 h-4 text-zinc-400 shrink-0" />
                )}
                <span className="text-[12px] text-zinc-200 group-hover:text-white truncate">
                  {item.name}
                </span>
              </div>

              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  onClose(item);
                }}
                title="Encerrar processo"
                className="opacity-0 group-hover:opacity-100 p-1 rounded-md text-zinc-400 hover:text-red-400 hover:bg-red-500/15 transition-all cursor-pointer shrink-0"
              >
                <X className="w-3 h-3" />
              </button>
            </motion.div>
          ))}
        </div>
      )}

      <button
        type="button"
        onClick={onOpenNativeOverflow}
        className="flex items-center justify-center gap-1.5 pt-1.5 border-t border-white/[0.07] text-[11px] text-zinc-400 hover:text-zinc-200 transition-colors cursor-pointer"
      >
        <span>Bandeja nativa do Windows</span>
        <ExternalLink className="w-3 h-3" />
      </button>
    </div>
  );
};
