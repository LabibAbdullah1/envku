import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { check } from "@tauri-apps/plugin-updater";
import { ask } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";

import "./App.css";
import packageJson from "../package.json";

// Subcomponents
import Sidebar from "./components/Sidebar";
import TitleBar from "./components/TitleBar";
import Splashscreen from "./components/Splashscreen";
import Toast from "./components/Toast";
import DashboardTab from "./components/DashboardTab";
import DownloaderTab from "./components/DownloaderTab";
import ServicesTab from "./components/ServicesTab";
import PortManagerTab from "./components/PortManagerTab";
import DatabaseManagerTab from "./components/DatabaseManagerTab";
import ProjectWizardTab from "./components/ProjectWizardTab";
import PhpSwitcherTab from "./components/PhpSwitcherTab";
import NodeManagerTab from "./components/NodeManagerTab";
import GitManagerTab from "./components/GitManagerTab";
import SupportTab from "./components/SupportTab";
import { formatFriendlyError } from "./utils/formatError";

// Interface definitions
interface ProgressPayload {
  component_id: string;
  percentage: number;
  bytes_downloaded: number;
  bytes_total: number;
}

interface VirtualHostInfo {
  domain: string;
  document_root: string;
  is_node: boolean;
  node_port: number | null;
  has_ssl: boolean;
  php_version?: string | null;
}

export default function App() {
  // Check if this window instance is the splashscreen
  const isSplash = typeof window !== "undefined" && window.location.search.includes("splash=true");

  // Navigation
  const [activeTab, setActiveTab] = useState<"dashboard" | "downloader" | "services" | "ports" | "database" | "wizard" | "php" | "node" | "git" | "support">("dashboard");
  const mainRef = useRef<HTMLElement>(null);

  useEffect(() => {
    if (mainRef.current) {
      mainRef.current.scrollTop = 0;
    }
  }, [activeTab]);

  // Theme state
  const [theme, setTheme] = useState<"light" | "dark">(() => {
    if (typeof window !== "undefined") {
      const saved = localStorage.getItem("envku-theme");
      if (saved === "light" || saved === "dark") {
        return saved;
      }
    }
    return "dark";
  });

  useEffect(() => {
    const root = window.document.body;
    if (theme === "light") {
      root.classList.add("light-mode");
      root.classList.remove("dark-mode");
    } else {
      root.classList.add("dark-mode");
      root.classList.remove("light-mode");
    }
    localStorage.setItem("envku-theme", theme);
  }, [theme]);

  // Splash screen state
  const [appReady, setAppReady] = useState<boolean>(false);

  // Dynamic server path resolved from backend
  const [baseDir, setBaseDir] = useState<string>("C:\\server");
  const isLinux = baseDir.startsWith("/") || !baseDir.includes("\\");

  // Helper to determine sub-paths for checking directories
  const getSubPaths = (dir: string) => {
  const isL = dir.startsWith("/") || !dir.includes("\\");
  const sep = isL ? "/" : "\\";
  const mailpitFile = isL ? "mailpit" : "mailpit.exe";
  return [
    dir,
    `${dir}${sep}www`,
    `${dir}${sep}Apache24`,
    `${dir}${sep}php86`,
    `${dir}${sep}php85`,
    `${dir}${sep}php84`,
    `${dir}${sep}php83`,
    `${dir}${sep}php82`,
    `${dir}${sep}mysql`,
    `${dir}${sep}pgsql`,
    `${dir}${sep}www${sep}phpmyadmin`,
    `${dir}${sep}composer${sep}composer.phar`,
    `${dir}${sep}redis`,
    `${dir}${sep}mailpit${sep}${mailpitFile}`,
    isL ? `${dir}/git` : `${dir}\\git\\cmd\\git.exe`
  ];
};

  // Per-action loading states
  const [dirsLoading, setDirsLoading] = useState<boolean>(true);
  const [switchingPhp, setSwitchingPhp] = useState<string | null>(null);
  const [installingNvm, setInstallingNvm] = useState<boolean>(false);
  const [switchingNode, setSwitchingNode] = useState<boolean>(false);
  const [installingNode, setInstallingNode] = useState<boolean>(false);
  const [quickInstallingNode, setQuickInstallingNode] = useState<string | null>(null);

  // Global State
  const [loading, setLoading] = useState<boolean>(false);
  const [toast, setToast] = useState<{ show: boolean; type: "success" | "error"; message: string }>({
    show: false,
    type: "success",
    message: ""
  });

  // Modul 0 State (Dir check status)
  const [dirsStatus, setDirsStatus] = useState<{ [key: string]: boolean }>({});

  // Modul 1 State (Downloader progress)
  const [downloadProgress, setDownloadProgress] = useState<{
    [key: string]: { percentage: number; bytes_downloaded: number; bytes_total: number }
  }>({});
  const [activeDownloads, setActiveDownloads] = useState<string[]>([]);

  // Modul 2 State (Services status)
  const [services, setServices] = useState<{
    Apache: { installed: boolean; running: boolean; checking: boolean; conflict?: boolean; conflictMessage?: string; conflictPid?: number };
    MySQL: { installed: boolean; running: boolean; checking: boolean; conflict?: boolean; conflictMessage?: string; conflictPid?: number };
    PostgreSQL: { installed: boolean; running: boolean; checking: boolean; conflict?: boolean; conflictMessage?: string; conflictPid?: number };
    Redis: { installed: boolean; running: boolean; checking: boolean; conflict?: boolean; conflictMessage?: string; conflictPid?: number };
    Mailpit: { installed: boolean; running: boolean; checking: boolean; conflict?: boolean; conflictMessage?: string; conflictPid?: number };
  }>({
    Apache: { installed: false, running: false, checking: true },
    MySQL: { installed: false, running: false, checking: true },
    PostgreSQL: { installed: false, running: false, checking: true },
    Redis: { installed: false, running: false, checking: true },
    Mailpit: { installed: false, running: false, checking: true }
  });

  // Modul 3 State (Project Virtual Hosts)
  const [virtualHosts, setVirtualHosts] = useState<VirtualHostInfo[]>([]);

  // Modul 4 State (PHP Switcher)
  const [activePhpVersion, setActivePhpVersion] = useState<string>("unknown");

  // Modul 5 State (NVM / Node)
  const [nvmVersions, setNvmVersions] = useState<string[]>([]);
  const [selectedNodeVersion, setSelectedNodeVersion] = useState<string>("");
  const [nodeDropdownOpen, setNodeDropdownOpen] = useState<boolean>(false);
  const [nodeVersionToInstall, setNodeVersionToInstall] = useState<string>("");
  const [nvmInstalled, setNvmInstalled] = useState<boolean>(true);
  const [deleteConfirmOpen, setDeleteConfirmOpen] = useState<boolean>(false);
  const [hostToDelete, setHostToDelete] = useState<string>("");

  // Make body background transparent on splashscreen window
  useEffect(() => {
    if (isSplash) {
      document.body.style.backgroundColor = "transparent";
      document.body.style.backgroundImage = "none";
    }
  }, [isSplash]);

  const showToastMsg = (message: string, type: "success" | "error" = "success") => {
    const finalMsg = type === "error" ? formatFriendlyError(message) : message;
    setToast({ show: true, type, message: finalMsg });
    setTimeout(() => setToast(prev => ({ ...prev, show: false })), 6000);
  };

  // Check Directories using baseDir dynamically
  const checkDirectories = async () => {
    const pathsToCheck = getSubPaths(baseDir);
    setDirsLoading(true);
    try {
      await invoke("check_and_init_environment");
      const results = await invoke<{ [key: string]: boolean }>("check_directories_exist", { paths: pathsToCheck });
      setDirsStatus(results);
    } catch (err) {
      console.warn("Gagal memeriksa direktori:", err);
    } finally {
      setDirsLoading(false);
    }
  };

  // Poll service ports & check registration status
  const updateServiceStates = async () => {
    try {
      const details = await invoke<any[]>("get_detailed_services_status");
      const newServices = { ...services };
      
      details.forEach((item) => {
        let key: "Apache" | "MySQL" | "PostgreSQL" | "Redis" | "Mailpit" = "Apache";
        if (item.name === "MySQL") key = "MySQL";
        else if (item.name === "PostgreSQL") key = "PostgreSQL";
        else if (item.name === "Redis") key = "Redis";
        else if (item.name === "Mailpit") key = "Mailpit";

        let conflictMessage = "";
        if (item.path_conflict) {
          conflictMessage = `Service terdaftar di luar Envku: ${item.conflict_process}`;
        } else if (item.port_conflict) {
          conflictMessage = `Port ${item.port} digunakan oleh PID ${item.conflict_pid} (${item.conflict_process})`;
        }

        newServices[key] = {
          installed: item.installed,
          running: item.running,
          checking: false,
          conflict: item.path_conflict || item.port_conflict,
          conflictMessage: conflictMessage || undefined
        };
      });

      setServices(newServices);
    } catch (err) {
      console.warn("Gagal memperbarui status layanan:", err);
    }
  };

  // Cut Off process occupying port
  const handleCutOffPid = async (pid: number) => {
    setLoading(true);
    try {
      const res = await invoke<string>("terminate_port_pid", { pid });
      showToastMsg(res, "success");
      await updateServiceStates();
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setLoading(false);
    }
  };

  // Run Service control (Start/Stop)
  const toggleService = async (serviceKey: "Apache" | "MySQL" | "PostgreSQL" | "Redis" | "Mailpit") => {
    const currentStatus = services[serviceKey];
    let serviceWinName = "Apache2.4";
    if (serviceKey === "MySQL") serviceWinName = "mysql-server";
    else if (serviceKey === "PostgreSQL") serviceWinName = "pgsql-server";
    else if (serviceKey === "Redis") serviceWinName = "redis-server";
    else if (serviceKey === "Mailpit") serviceWinName = "mailpit";
    const action = currentStatus.running ? "stop" : "start";

    setServices(prev => ({
      ...prev,
      [serviceKey]: { ...prev[serviceKey], checking: true }
    }));
    setLoading(true);

    try {
      const res = await invoke<string>("control_service", { service: serviceWinName, action });
      showToastMsg(res, "success");
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setLoading(false);
      updateServiceStates();
    }
  };

  // Install Windows Service
  const handleInstallService = async (serviceWinName: string, serviceKey: "Apache" | "MySQL" | "PostgreSQL" | "Redis") => {
    setServices(prev => ({
      ...prev,
      [serviceKey]: { ...prev[serviceKey], checking: true }
    }));
    setLoading(true);
    try {
      const res = await invoke<string>("install_service", { service: serviceWinName });
      showToastMsg(res, "success");
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setLoading(false);
      updateServiceStates();
    }
  };

  // Clear Redis Cache
  const handleClearRedisCache = async () => {
    setLoading(true);
    try {
      const res = await invoke<string>("clear_redis_cache");
      showToastMsg(res, "success");
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setLoading(false);
    }
  };

  // Trigger Download & Extract
  const startDownload = async (componentId: string) => {
    if (activeDownloads.includes(componentId)) return;
    
    setActiveDownloads(prev => [...prev, componentId]);
    setDownloadProgress(prev => ({
      ...prev,
      [componentId]: { percentage: 0, bytes_downloaded: 0, bytes_total: 0 }
    }));

    try {
      const res = await invoke<string>("download_and_extract", { componentId });
      showToastMsg(res, "success");
      checkDirectories();
      updateServiceStates();
      fetchVirtualHosts();
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setActiveDownloads(prev => prev.filter(id => id !== componentId));
    }
  };

  // Delete server component
  const handleDeleteComponent = async (componentId: string) => {
    setLoading(true);
    try {
      const res = await invoke<string>("delete_component", { componentId });
      showToastMsg(res, "success");
      await checkDirectories();
      await updateServiceStates();
      await fetchActivePhpVersion();
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setLoading(false);
    }
  };

  // Switch PHP Version
  const handleSwitchPhp = async (versionId: string) => {
    setSwitchingPhp(versionId);
    try {
      const res = await invoke<string>("switch_php_version", { versionId });
      showToastMsg(res, "success");
      setActivePhpVersion(versionId);
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setSwitchingPhp(null);
      updateServiceStates();
    }
  };

  // Fetch NVM versions
  const fetchNvm = async () => {
    try {
      const versions = await invoke<string[]>("get_nvm_versions");
      setNvmVersions(versions);
      setNvmInstalled(true);
      if (versions.length > 0 && !selectedNodeVersion) {
        setSelectedNodeVersion(versions[0]);
      }
    } catch (err) {
      console.warn("Failed fetching NVM versions", err);
      setNvmInstalled(false);
    }
  };

  // Install NVM (Node Version Manager)
  const handleInstallNvm = async () => {
    setInstallingNvm(true);
    try {
      const res = await invoke<string>("install_nvm");
      showToastMsg(res, "success");
      await fetchNvm();
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setInstallingNvm(false);
    }
  };

  // Switch Node.js NVM version
  const handleSwitchNode = async () => {
    if (!selectedNodeVersion) return;
    setSwitchingNode(true);
    try {
      const res = await invoke<string>("switch_node_version", { version: selectedNodeVersion });
      showToastMsg(res, "success");
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setSwitchingNode(false);
    }
  };

  // Install Node.js version via NVM
  const handleInstallNode = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!nodeVersionToInstall.trim()) {
      showToastMsg("Masukkan versi Node.js yang ingin diunduh!", "error");
      return;
    }
    setInstallingNode(true);
    try {
      const res = await invoke<string>("install_node_version", { version: nodeVersionToInstall.trim() });
      showToastMsg(res, "success");
      setNodeVersionToInstall("");
      fetchNvm();
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setInstallingNode(false);
    }
  };

  // Quick install specific Node.js LTS version
  const handleQuickInstallNode = async (version: string) => {
    setQuickInstallingNode(version);
    try {
      const res = await invoke<string>("install_node_version", { version });
      showToastMsg(res, "success");
      fetchNvm();
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setQuickInstallingNode(null);
    }
  };

  // Fetch active PHP version configured in Apache
  const fetchActivePhpVersion = async () => {
    try {
      const active = await invoke<string>("get_active_php_version");
      setActivePhpVersion(active);
    } catch (err) {
      console.warn("Gagal mendeteksi versi PHP aktif:", err);
    }
  };

  // Fetch virtual hosts list
  const fetchVirtualHosts = async () => {
    try {
      const hosts = await invoke<VirtualHostInfo[]>("get_virtual_hosts");
      setVirtualHosts(hosts);
    } catch (err) {
      console.warn("Gagal mendeteksi virtual hosts:", err);
    }
  };

  // Launch virtual host in browser
  const handleLaunchHost = async (domain: string, hasSsl: boolean) => {
    try {
      const protocol = hasSsl ? "https" : "http";
      await invoke("open_in_browser", { url: `${protocol}://${domain}` });
    } catch (err) {
      showToastMsg(String(err), "error");
    }
  };

  // Delete virtual host (opens modal)
  const handleDeleteHost = (domain: string) => {
    setHostToDelete(domain);
    setDeleteConfirmOpen(true);
  };

  // Confirm and proceed with host deletion
  const confirmDeleteHost = async () => {
    if (!hostToDelete) return;
    setDeleteConfirmOpen(false);
    setLoading(true);
    try {
      const res = await invoke<string>("delete_project", { domain: hostToDelete });
      showToastMsg(res, "success");
      fetchVirtualHosts();
    } catch (err) {
      showToastMsg(String(err), "error");
    } finally {
      setLoading(false);
      setHostToDelete("");
    }
  };

  // Run initialization
  useEffect(() => {
    if (isSplash) return;

    const initApp = async () => {
      const splashStartTime = performance.now();

      // 1. Fetch backend dynamically resolved base directory
      let resolvedBaseDir = "C:\\server";
      try {
        resolvedBaseDir = await invoke<string>("get_server_dir");
        setBaseDir(resolvedBaseDir);
      } catch (err) {
        console.warn("Gagal mengambil folder server dinamis, fallback ke C:\\server", err);
      }

      // 2. Scan directories based on resolved base directory
      const pathsToCheck = getSubPaths(resolvedBaseDir);
      setDirsLoading(true);
      try {
        await invoke("check_and_init_environment");
        const results = await invoke<{ [key: string]: boolean }>("check_directories_exist", { paths: pathsToCheck });
        setDirsStatus(results);
      } catch (err) {
        console.warn("Gagal memeriksa direktori:", err);
      } finally {
        setDirsLoading(false);
      }

      // 3. Parallel fetch app status
      await Promise.allSettled([
        updateServiceStates(),
        fetchNvm(),
        fetchActivePhpVersion(),
        fetchVirtualHosts(),
      ]);

      // Synchronize splash screen closing with 4.0s progress completion + 0.2s hold at 100%
      const elapsed = performance.now() - splashStartTime;
      const remainingSplashDelay = Math.max(0, 4200 - elapsed);
      await new Promise(resolve => setTimeout(resolve, remainingSplashDelay));

      // Trigger main UI mounting
      setAppReady(true);

      // Give React a split second to mount the main UI
      await new Promise(resolve => setTimeout(resolve, 50));

      try {
        await invoke("close_splashscreen");
      } catch (err) {
        console.error("Failed to close splash screen:", err);
      }

      // Check for application updates
      try {
        const update = await check();
        if (update && update.available) {
          const notesText = update.body ? `\n\nCatatan Perubahan:\n${update.body}` : "";
          const yes = await ask(
            `Versi baru (${update.version}) telah tersedia!${notesText}\n\nApakah Anda ingin mengunduh dan melakukan pembaruan sekarang?`,
            { title: "Update Tersedia", kind: "info" }
          );
          if (yes) {
            try {
              showToastMsg("Sedang mengunduh dan memasang pembaruan...");
              await update.downloadAndInstall();
              showToastMsg("Pembaruan berhasil dipasang. Memuat ulang aplikasi...", "success");
              await relaunch();
            } catch (installErr: any) {
              console.error("Gagal install update:", installErr);
              const errMsg = installErr?.message || String(installErr);
              const isKeyMismatch = errMsg.toLowerCase().includes("signature") || errMsg.toLowerCase().includes("key");
              const fallbackMsg = isKeyMismatch
                ? `Pembaruan otomatis tidak dapat dilanjutkan karena perbedaan kunci verifikasi versi lama (${errMsg}).\n\nApakah Anda ingin membuka halaman unduhan untuk mengunduh installer versi terbaru secara langsung?`
                : `Gagal memasang pembaruan: ${errMsg}\n\nApakah Anda ingin membuka halaman unduhan untuk mengunduh installer secara manual?`;

              const openBrowser = await ask(fallbackMsg, { title: "Pembaruan Gagal", kind: "warning" });
              if (openBrowser) {
                await invoke("open_in_browser", { url: "https://envku.subly.my.id/download.html" });
              }
            }
          }
        }
      } catch (err) {
        console.error("Gagal melakukan pengecekan update:", err);
      }
    };

    initApp();

    // Listen to download progress events from Rust
    let unlistenProgress: (() => void) | undefined;
    const registerListener = async () => {
      unlistenProgress = await listen<ProgressPayload>("download_progress", (event) => {
        const { component_id, percentage, bytes_downloaded, bytes_total } = event.payload;
        setDownloadProgress(prev => ({
          ...prev,
          [component_id]: { percentage, bytes_downloaded, bytes_total }
        }));
      });
    };

    registerListener();

    // Poll services status every 5 seconds
    const interval = setInterval(updateServiceStates, 5000);

    return () => {
      clearInterval(interval);
      if (unlistenProgress) unlistenProgress();
    };
  }, [isSplash]);

  if (isSplash) {
    return <Splashscreen isSplash={isSplash} />;
  }

  if (!appReady) {
    return <div className="h-screen w-screen bg-[#f4f1ea] bg-grid-glow" />;
  }

  return (
    <div className="relative h-screen w-screen flex flex-col bg-grid-glow overflow-hidden select-none font-sans">
      {/* Integrated Custom Title Bar */}
      <TitleBar />

      <div className="flex-1 flex min-h-0 overflow-hidden">
        {/* Sidebar Navigation */}
        <Sidebar activeTab={activeTab} setActiveTab={setActiveTab} theme={theme} setTheme={setTheme} />

        {/* Main View Area */}
        <main ref={mainRef} className="flex-1 bg-transparent p-8 overflow-y-auto flex flex-col justify-between relative z-10">
        
        {/* Content View Container */}
        <div className="flex-1 max-w-6xl w-full mx-auto space-y-8">

          {activeTab === "dashboard" && (
            <DashboardTab
              dirsLoading={dirsLoading}
              dirsStatus={dirsStatus}
              checkDirectories={checkDirectories}
              services={services}
            />
          )}

          {activeTab === "downloader" && (
            <DownloaderTab
              dirsStatus={dirsStatus}
              baseDir={baseDir}
              activeDownloads={activeDownloads}
              downloadProgress={downloadProgress}
              startDownload={startDownload}
              deleteComponent={handleDeleteComponent}
            />
          )}

          {activeTab === "services" && (
            <ServicesTab
              services={services}
              handleInstallService={handleInstallService}
              toggleService={toggleService}
              handleClearRedis={handleClearRedisCache}
              isLinux={isLinux}
              dirsStatus={dirsStatus}
              baseDir={baseDir}
              onCutOffPid={handleCutOffPid}
            />
          )}

          {activeTab === "ports" && (
            <PortManagerTab
              showToastMsg={showToastMsg}
              onPortResolved={updateServiceStates}
            />
          )}

          {activeTab === "database" && (
            <DatabaseManagerTab showToastMsg={showToastMsg} />
          )}

          {activeTab === "wizard" && (
            <ProjectWizardTab
              virtualHosts={virtualHosts}
              fetchVirtualHosts={fetchVirtualHosts}
              updateServiceStates={updateServiceStates}
              showToastMsg={showToastMsg}
              handleLaunchHost={handleLaunchHost}
              handleDeleteHost={handleDeleteHost}
              loading={loading}
              setLoading={setLoading}
              isLinux={isLinux}
              dirsStatus={dirsStatus}
              activePhpVersion={activePhpVersion}
              baseDir={baseDir}
            />
          )}

          {activeTab === "php" && (
            <PhpSwitcherTab
              dirsStatus={dirsStatus}
              activePhpVersion={activePhpVersion}
              switchingPhp={switchingPhp}
              handleSwitchPhp={handleSwitchPhp}
              baseDir={baseDir}
              showToastMsg={showToastMsg}
            />
          )}

          {activeTab === "node" && (
            <NodeManagerTab
              nvmInstalled={nvmInstalled}
              installingNvm={installingNvm}
              handleInstallNvm={handleInstallNvm}
              nvmVersions={nvmVersions}
              nodeDropdownOpen={nodeDropdownOpen}
              setNodeDropdownOpen={setNodeDropdownOpen}
              selectedNodeVersion={selectedNodeVersion}
              setSelectedNodeVersion={setSelectedNodeVersion}
              handleSwitchNode={handleSwitchNode}
              switchingNode={switchingNode}
              nodeVersionToInstall={nodeVersionToInstall}
              setNodeVersionToInstall={setNodeVersionToInstall}
              handleInstallNode={handleInstallNode}
              installingNode={installingNode}
              quickInstallingNode={quickInstallingNode}
              handleQuickInstallNode={handleQuickInstallNode}
              baseDir={baseDir}
            />
          )}

          {activeTab === "git" && (
            <GitManagerTab
              showToastMsg={showToastMsg}
              startDownload={startDownload}
              activeDownloads={activeDownloads}
              baseDir={baseDir}
            />
          )}

          {activeTab === "support" && (
            <SupportTab
              services={services}
              activePhpVersion={activePhpVersion}
              dirsStatus={dirsStatus}
              baseDir={baseDir}
            />
          )}

        </div>

        {/* Global Footer */}
        <footer className="max-w-6xl w-full mx-auto border-t-2 border-[#09090b] pt-5 text-xs text-[#52525b] font-mono flex justify-between relative z-10 font-bold">
          <span>Envku Orchestrator</span>
          <span>v{packageJson.version}</span>
        </footer>
      </main>
      </div>

      {/* Global Toast Notification */}
      <Toast toast={toast} onClose={() => setToast(prev => ({ ...prev, show: false }))} />

      {/* Global Loading Overlay */}
      {loading && (
        <div className="fixed inset-0 bg-black/40 backdrop-blur-sm flex items-center justify-center z-50">
          <div className="bg-[#ffffff] border-3 border-[#09090b] p-8 shadow-[6px_6px_0px_0px_#09090b] flex flex-col items-center space-y-5 max-w-xs w-full text-center">
            <div className="w-12 h-12 border-3 border-[#09090b] bg-[#fde047] shadow-[3px_3px_0px_0px_#09090b] animate-spin" style={{ animationDuration: '1.2s' }} />
            <div>
              <h3 className="text-lg font-black text-[#09090b] uppercase tracking-wider">MEMPROSES...</h3>
              <p className="text-xs text-[#52525b] mt-2 font-semibold">Mohon tunggu sebentar, sistem sedang melakukan konfigurasi.</p>
            </div>
          </div>
        </div>
      )}

      {/* Custom Delete Confirmation Modal */}
      {deleteConfirmOpen && (
        <div className="fixed inset-0 bg-black/40 backdrop-blur-sm flex items-center justify-center z-50 animate-fade-in">
          <div className="bg-[#ffffff] border-3 border-[#09090b] p-8 shadow-[6px_6px_0px_0px_#09090b] flex flex-col items-center space-y-6 max-w-sm w-full text-center">
            <div className="w-12 h-12 border-3 border-[#09090b] bg-[#fecaca] shadow-[3px_3px_0px_0px_#09090b] flex items-center justify-center text-[#7f1d1d] font-black text-2xl">
              !
            </div>
            <div className="space-y-2">
              <h3 className="text-lg font-black text-[#7f1d1d] uppercase tracking-wider">Hapus Host Lokal?</h3>
              <div className="text-xs text-[#52525b] font-semibold leading-relaxed">
                Apakah Anda yakin ingin menghapus host <span className="font-mono text-[#09090b] font-black bg-[#7dd3fc] px-1 py-0.5 border border-[#09090b]">{hostToDelete}</span>? Tindakan ini akan menghapusnya dari file hosts {isLinux ? "Linux" : "Windows"} dan httpd-vhosts.conf Apache.
              </div>
            </div>
            <div className="flex gap-3 w-full">
              <button
                type="button"
                onClick={() => {
                  setDeleteConfirmOpen(false);
                  setHostToDelete("");
                }}
                className="flex-1 py-3 bg-[#ffffff] text-[#18181b] border-3 border-[#09090b] shadow-[3px_3px_0px_0px_#09090b] text-xs font-bold uppercase tracking-wider hover:bg-[#eae6df] cursor-pointer"
              >
                Batal
              </button>
              <button
                type="button"
                onClick={confirmDeleteHost}
                className="flex-1 py-3 bg-[#fecaca] text-[#7f1d1d] border-3 border-[#09090b] shadow-[3px_3px_0px_0px_#09090b] text-xs font-bold uppercase tracking-wider hover:bg-[#fca5a5] cursor-pointer"
              >
                Hapus
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

