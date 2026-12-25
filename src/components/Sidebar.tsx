import {
  Activity,
  Download,
  Layers,
  Radio,
  Plus,
  Code,
  Globe,
  Database,
  GitBranch,
  Bug,
} from "lucide-react";
import envkuLogo from "../assets/envku-logo.svg";

type TabId =
  | "dashboard"
  | "downloader"
  | "services"
  | "ports"
  | "database"
  | "wizard"
  | "php"
  | "node"
  | "git"
  | "support";

interface SidebarProps {
  activeTab: TabId;
  setActiveTab: (tab: TabId) => void;
  theme?: "light" | "dark";
  setTheme?: (theme: "light" | "dark") => void;
}

const NAV_GROUPS: { label: string; items: { id: TabId; label: string; icon: typeof Activity }[] }[] = [
  {
    label: "Ringkasan & Server",
    items: [
      { id: "dashboard", label: "Dashboard", icon: Activity },
      { id: "services", label: "Service Panel", icon: Layers },
      { id: "ports", label: "Kelola Port", icon: Radio },
    ],
  },
  {
    label: "Proyek & Runtime",
    items: [
      { id: "wizard", label: "Project Wizard", icon: Plus },
      { id: "database", label: "Database", icon: Database },
      { id: "php", label: "PHP Switcher", icon: Code },
      { id: "node", label: "Node.js / NVM", icon: Globe },
      { id: "git", label: "Git Config", icon: GitBranch },
    ],
  },
  {
    label: "Sistem",
    items: [
      { id: "downloader", label: "Downloader", icon: Download },
      { id: "support", label: "Lapor Bug & Star", icon: Bug },
    ],
  },
];

export default function Sidebar({ activeTab, setActiveTab }: SidebarProps) {
  return (
    <aside className="w-[240px] border-r-3 border-[#09090b] bg-[#eae6df] flex flex-col justify-between p-5 z-20 shrink-0 select-none overflow-y-auto">
      <div className="space-y-6">
        {/* Brand header */}
        <div className="flex items-center space-x-3 px-1">
          <img
            src={envkuLogo}
            alt="Logo Envku"
            width={32}
            height={32}
            className="w-8 h-8 object-contain shrink-0"
          />
          <div>
            <h1 className="text-sm font-black text-[#09090b] tracking-tight leading-none">
              Envku
            </h1>
            <span className="text-[11px] text-[#52525b] font-semibold block mt-1 leading-none">
              Orchestrator
            </span>
          </div>
        </div>

        {/* Grouped Navigation */}
        <nav aria-label="Navigasi utama" className="space-y-5">
          {NAV_GROUPS.map((group) => (
            <div key={group.label} className="space-y-2">
              <p className="px-1 text-[10px] font-bold text-[#52525b] uppercase tracking-wider">
                {group.label}
              </p>
              <div className="space-y-1.5">
                {group.items.map(({ id, label, icon: Icon }) => {
                  const isActive = activeTab === id;
                  return (
                    <button
                      key={id}
                      type="button"
                      aria-current={isActive ? "page" : undefined}
                      onClick={() => setActiveTab(id)}
                      className={`w-full flex items-center space-x-3 px-3.5 py-2.5 text-xs font-bold transition-colors duration-150 cursor-pointer border-2.5 border-[#09090b] rounded-[6px] ${
                        isActive
                          ? "bg-[#fde047] text-[#09090b] shadow-[3px_3px_0px_0px_#09090b] font-black"
                          : "bg-[#ffffff] text-[#18181b] hover:bg-[#f4f1ea] active:translate-y-[1px]"
                      }`}
                    >
                      <Icon className="w-4 h-4 shrink-0" aria-hidden="true" />
                      <span className="truncate">{label}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          ))}
        </nav>
      </div>

      {/* Honest static session footer (no endless pulse/ping or fake theme toggle) */}
      <div className="border-t-2 border-[#09090b] pt-3 mt-6 flex items-center justify-between text-[11px] text-[#52525b] font-semibold">
        <span>Sesi Lokal</span>
        <span className="inline-flex items-center gap-1.5 text-[#14532d] font-bold">
          <span className="w-2 h-2 rounded-full bg-[#14532d]" aria-hidden="true" />
          Admin
        </span>
      </div>
    </aside>
  );
}
