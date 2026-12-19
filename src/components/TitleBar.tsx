import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, Square, Copy, X } from "lucide-react";
import envkuLogo from "../assets/envku-logo.svg";

export default function TitleBar() {
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    let unlisten: (() => void) | undefined;

    win
      .isMaximized()
      .then(setIsMaximized)
      .catch(() => {});

    win
      .onResized(() => {
        win
          .isMaximized()
          .then(setIsMaximized)
          .catch(() => {});
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const handleMinimize = () => {
    getCurrentWindow().minimize().catch(() => {});
  };

  const handleToggleMaximize = () => {
    getCurrentWindow().toggleMaximize().catch(() => {});
  };

  const handleClose = () => {
    getCurrentWindow().close().catch(() => {});
  };

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={handleToggleMaximize}
      className="h-9 shrink-0 w-full bg-[#eae6df] border-b-3 border-[#09090b] flex items-center justify-between select-none z-40"
    >
      {/* Left: Brand identity */}
      <div
        data-tauri-drag-region
        className="flex items-center gap-2 px-3 h-full pointer-events-none"
      >
        <img
          src={envkuLogo}
          alt=""
          width={18}
          height={18}
          className="w-[18px] h-[18px] object-contain shrink-0"
          aria-hidden="true"
        />
        <span className="text-xs font-black tracking-tight text-[#09090b] whitespace-nowrap">
          Envku Orchestrator
        </span>
      </div>

      {/* Right: Window controls */}
      <div className="flex items-stretch h-full">
        <button
          type="button"
          onClick={handleMinimize}
          aria-label="Perkecil jendela"
          title="Perkecil"
          className="w-11 h-full flex items-center justify-center text-[#09090b] hover:bg-[#fde047] transition-colors cursor-pointer !rounded-none"
        >
          <Minus className="w-3.5 h-3.5" aria-hidden="true" />
        </button>

        <button
          type="button"
          onClick={handleToggleMaximize}
          aria-label={isMaximized ? "Pulihkan ukuran jendela" : "Perbesar jendela"}
          title={isMaximized ? "Pulihkan" : "Perbesar"}
          className="w-11 h-full flex items-center justify-center text-[#09090b] hover:bg-[#fde047] transition-colors cursor-pointer !rounded-none"
        >
          {isMaximized ? (
            <Copy className="w-3 h-3" aria-hidden="true" />
          ) : (
            <Square className="w-3 h-3" aria-hidden="true" />
          )}
        </button>

        <button
          type="button"
          onClick={handleClose}
          aria-label="Tutup aplikasi"
          title="Tutup"
          className="w-11 h-full flex items-center justify-center text-[#09090b] hover:bg-[#fecaca] hover:text-[#7f1d1d] transition-colors cursor-pointer !rounded-none"
        >
          <X className="w-4 h-4" aria-hidden="true" />
        </button>
      </div>
    </header>
  );
}
