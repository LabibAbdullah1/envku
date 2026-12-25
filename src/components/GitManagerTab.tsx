import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  GitBranch,
  RefreshCw,
  Download,
  KeyRound,
  Copy,
  Check,
  Loader2,
  AlertTriangle,
  Save,
  BookOpen,
} from "lucide-react";
import { formatFriendlyError } from "../utils/formatError";

interface GitStatus {
  installed: boolean;
  source: "envku" | "system" | "none" | string;
  version: string;
  path: string;
  user_name: string;
  user_email: string;
  default_branch: string;
  autocrlf: string;
  core_editor: string;
  ssh_key_exists: boolean;
  ssh_public_key: string;
  ssh_key_path: string;
}

interface GitManagerTabProps {
  showToastMsg: (message: string, type?: "success" | "error") => void;
  startDownload: (componentId: string) => void;
  activeDownloads: string[];
  baseDir: string;
}

export default function GitManagerTab({
  showToastMsg,
  startDownload,
  activeDownloads,
  baseDir,
}: GitManagerTabProps) {
  const isLinux = baseDir.startsWith("/") || !baseDir.includes("\\");
  const [status, setStatus] = useState<GitStatus | null>(null);
  const [loading, setLoading] = useState<boolean>(false);
  const [saving, setSaving] = useState<boolean>(false);
  const [generatingKey, setGeneratingKey] = useState<boolean>(false);
  const [copiedKey, setCopiedKey] = useState<boolean>(false);

  // Form states
  const [userName, setUserName] = useState<string>("");
  const [userEmail, setUserEmail] = useState<string>("");
  const [defaultBranch, setDefaultBranch] = useState<string>("main");
  const [autocrlf, setAutocrlf] = useState<string>(isLinux ? "input" : "true");
  const [coreEditor, setCoreEditor] = useState<string>("");

  const isDownloadingGit = activeDownloads.includes("git");

  const fetchStatus = async () => {
    setLoading(true);
    try {
      const data = await invoke<GitStatus>("git_get_status");
      setStatus(data);
      setUserName(data.user_name);
      setUserEmail(data.user_email);
      setDefaultBranch(data.default_branch || "main");
      setAutocrlf(data.autocrlf || (isLinux ? "input" : "true"));
      setCoreEditor(data.core_editor);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    fetchStatus();
  }, []);

  const handleSaveConfig = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      const res = await invoke<string>("git_save_config", {
        userName: userName.trim(),
        userEmail: userEmail.trim(),
        defaultBranch: defaultBranch.trim() || "main",
        autocrlf,
        coreEditor: coreEditor.trim(),
      });
      showToastMsg(res, "success");
      await fetchStatus();
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setSaving(false);
    }
  };

  const handleGenerateSshKey = async () => {
    if (!userEmail.trim()) {
      showToastMsg("Isi email terlebih dahulu pada form Identitas Git.", "error");
      return;
    }
    setGeneratingKey(true);
    try {
      await invoke<string>("git_generate_ssh_key", {
        email: userEmail.trim(),
      });
      showToastMsg("SSH key (ed25519) berhasil dibuat!", "success");
      await fetchStatus();
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setGeneratingKey(false);
    }
  };

  const handleCopySshKey = async () => {
    if (!status?.ssh_public_key) return;
    try {
      await navigator.clipboard.writeText(status.ssh_public_key);
      setCopiedKey(true);
      showToastMsg("SSH public key berhasil disalin! Tempel di GitHub / GitLab Settings.", "success");
      setTimeout(() => setCopiedKey(false), 1800);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    }
  };

  return (
    <div className="space-y-6 animate-fade-in text-[#18181b]">
      {/* Header */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-2xl font-black tracking-tight text-[#09090b] flex items-center gap-2.5">
            <GitBranch className="w-6 h-6 text-[#09090b]" aria-hidden="true" />
            <span>Git &amp; Konfigurasi Global</span>
          </h2>
          <p className="text-xs sm:text-sm text-[#52525b] mt-1 font-semibold">
            Pasang Git portabel dan atur identitas commit serta SSH key untuk GitHub/GitLab tanpa mengetik perintah manual.
          </p>
        </div>

        <button
          type="button"
          disabled={loading}
          onClick={fetchStatus}
          className="py-2 px-3.5 bg-[#ffffff] hover:bg-[#fde047] text-[#09090b] border-2.5 border-[#09090b] shadow-[2px_2px_0px_0px_#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap cursor-pointer disabled:opacity-50"
        >
          {loading ? (
            <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" aria-hidden="true" />
          ) : (
            <RefreshCw className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
          )}
          <span>Cek Ulang</span>
        </button>
      </div>

      {/* Status Card */}
      <div className="p-5 bg-[#ffffff] border-3 border-[#09090b] shadow-[4px_4px_0px_0px_#09090b] flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-wrap items-center gap-3 min-w-0">
          <span
            className={`inline-flex items-center gap-1.5 text-[11px] font-black px-2.5 py-1 border-2 border-[#09090b] whitespace-nowrap ${
              status?.installed
                ? "bg-[#bbf7d0] text-[#14532d]"
                : "bg-[#fecaca] text-[#7f1d1d]"
            }`}
          >
            <span
              className={`w-2 h-2 rounded-full ${
                status?.installed ? "bg-[#14532d]" : "bg-[#7f1d1d]"
              }`}
              aria-hidden="true"
            />
            {status?.installed ? "Terpasang" : "Belum Terpasang"}
          </span>

          {status?.installed ? (
            <div className="min-w-0">
              <p className="text-xs font-black font-mono text-[#09090b]">
                {status.version || "Git aktif"}
                <span className="ml-2 text-[10px] font-bold px-1.5 py-0.5 bg-[#eae6df] border border-[#09090b]/50 text-[#52525b]">
                  {status.source === "envku" ? "Envku Portable" : "Sistem"}
                </span>
              </p>
              <p className="text-[11px] font-mono text-[#52525b] truncate mt-0.5" title={status.path}>
                {status.path}
              </p>
            </div>
          ) : (
            <p className="text-xs font-semibold text-[#52525b]">
              Git belum terdeteksi di komputer ini. Pasang Git portabel (~50 MB) dalam 1 klik.
            </p>
          )}
        </div>

        {!status?.installed && (
          <button
            type="button"
            disabled={isDownloadingGit}
            onClick={() => startDownload("git")}
            className="py-2.5 px-4 bg-[#fde047] hover:bg-[#fef08a] text-[#09090b] border-2.5 border-[#09090b] shadow-[3px_3px_0px_0px_#09090b] text-xs font-black inline-flex items-center gap-2 whitespace-nowrap cursor-pointer disabled:opacity-60"
          >
            {isDownloadingGit ? (
              <Loader2 className="w-4 h-4 animate-spin shrink-0" aria-hidden="true" />
            ) : (
              <Download className="w-4 h-4 shrink-0" aria-hidden="true" />
            )}
            <span>{isDownloadingGit ? "Mengunduh Git..." : "Pasang Git Sekarang"}</span>
          </button>
        )}
      </div>

      {!status?.installed && (
        <div className="p-4 bg-[#fef08a] border-2.5 border-[#09090b] flex items-start gap-3 text-[#713f12]">
          <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" aria-hidden="true" />
          <p className="text-xs font-semibold leading-relaxed">
            Setelah Git selesai dipasang dari <strong>Downloader</strong>, klik tombol <strong>Cek Ulang</strong> di atas untuk mengatur nama, email, dan SSH key Anda.
          </p>
        </div>
      )}

      {/* Global Config Form */}
      <form
        onSubmit={handleSaveConfig}
        className="p-6 bg-[#ffffff] border-3 border-[#09090b] shadow-[4px_4px_0px_0px_#09090b] space-y-5"
      >
        <h3 className="text-sm font-black text-[#09090b] border-b-2 border-[#09090b]/15 pb-3">
          Identitas &amp; Pengaturan Global (`git config --global`)
        </h3>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div className="space-y-1.5">
            <label className="text-xs font-black text-[#09090b] block">
              Nama Lengkap (`user.name`)
            </label>
            <input
              type="text"
              aria-label="Nama lengkap untuk Git commit"
              placeholder="Contoh: Budi Santoso"
              value={userName}
              onChange={(e) => setUserName(e.target.value)}
              disabled={!status?.installed}
              className="w-full bg-[#fffefb] border-2 border-[#09090b] px-3.5 py-2 text-xs font-bold text-[#09090b] disabled:opacity-60"
            />
          </div>

          <div className="space-y-1.5">
            <label className="text-xs font-black text-[#09090b] block">
              Email GitHub / GitLab (`user.email`)
            </label>
            <input
              type="email"
              aria-label="Email untuk Git commit"
              placeholder="Contoh: nama@email.com"
              value={userEmail}
              onChange={(e) => setUserEmail(e.target.value)}
              disabled={!status?.installed}
              className="w-full bg-[#fffefb] border-2 border-[#09090b] px-3.5 py-2 text-xs font-mono font-bold text-[#09090b] disabled:opacity-60"
            />
          </div>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-4">
          <div className="space-y-1.5">
            <label className="text-xs font-black text-[#09090b] block">
              Branch Default (`init.defaultBranch`)
            </label>
            <select
              aria-label="Branch default Git"
              value={defaultBranch}
              onChange={(e) => setDefaultBranch(e.target.value)}
              disabled={!status?.installed}
              className="w-full bg-[#fffefb] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b] cursor-pointer disabled:opacity-60"
            >
              <option value="main">main (Direkomendasikan)</option>
              <option value="master">master</option>
            </select>
          </div>

          <div className="space-y-1.5">
            <label className="text-xs font-black text-[#09090b] block">
              Line Ending (`core.autocrlf`)
            </label>
            <select
              aria-label="Pengaturan line ending Git"
              value={autocrlf}
              onChange={(e) => setAutocrlf(e.target.value)}
              disabled={!status?.installed}
              className="w-full bg-[#fffefb] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b] cursor-pointer disabled:opacity-60"
            >
              <option value="true">true (Disarankan di Windows)</option>
              <option value="input">input (Disarankan di Linux/macOS)</option>
              <option value="false">false (Tidak diubah otomatis)</option>
            </select>
          </div>

          <div className="space-y-1.5">
            <label className="text-xs font-black text-[#09090b] block">
              Editor Commit (`core.editor`)
            </label>
            <select
              aria-label="Editor default untuk Git commit"
              value={coreEditor}
              onChange={(e) => setCoreEditor(e.target.value)}
              disabled={!status?.installed}
              className="w-full bg-[#fffefb] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b] cursor-pointer disabled:opacity-60"
            >
              <option value="">Default Sistem</option>
              <option value="code --wait">VS Code (code --wait)</option>
              <option value="notepad">Notepad (Windows)</option>
              <option value="nano">Nano (Linux)</option>
            </select>
          </div>
        </div>

        <div className="pt-1">
          <button
            type="submit"
            disabled={!status?.installed || saving}
            className="py-2.5 px-5 bg-[#fde047] hover:bg-[#fef08a] text-[#09090b] border-2.5 border-[#09090b] shadow-[3px_3px_0px_0px_#09090b] text-xs font-black inline-flex items-center gap-2 whitespace-nowrap cursor-pointer disabled:opacity-50"
          >
            {saving ? (
              <Loader2 className="w-4 h-4 animate-spin shrink-0" aria-hidden="true" />
            ) : (
              <Save className="w-4 h-4 shrink-0" aria-hidden="true" />
            )}
            <span>{saving ? "Menyimpan..." : "Simpan Konfigurasi"}</span>
          </button>
        </div>
      </form>

      {/* SSH Key Card */}
      <div className="p-6 bg-[#ffffff] border-3 border-[#09090b] shadow-[4px_4px_0px_0px_#09090b] space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-sm font-black text-[#09090b] flex items-center gap-2">
            <KeyRound className="w-4 h-4 shrink-0" aria-hidden="true" />
            <span>SSH Key untuk GitHub / GitLab (ed25519)</span>
          </h3>
          <span
            className={`text-[10px] font-black px-2 py-0.5 border-2 border-[#09090b] ${
              status?.ssh_key_exists
                ? "bg-[#bbf7d0] text-[#14532d]"
                : "bg-[#eae6df] text-[#52525b]"
            }`}
          >
            {status?.ssh_key_exists ? "Sudah Ada" : "Belum Dibuat"}
          </span>
        </div>

        <p className="text-xs text-[#52525b] font-medium leading-relaxed">
          Dengan SSH key, Anda bisa melakukan <code className="font-mono bg-[#f4f4f5] px-1 border border-[#09090b]/40">git clone</code> dan <code className="font-mono bg-[#f4f4f5] px-1 border border-[#09090b]/40">git push</code> ke GitHub/GitLab tanpa mengetik token berulang kali.
        </p>

        {status?.ssh_key_exists && status.ssh_public_key ? (
          <div className="space-y-3">
            <div className="p-3 bg-[#fffefb] border-2 border-[#09090b] font-mono text-[11px] text-[#09090b] break-all select-text">
              {status.ssh_public_key}
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={handleCopySshKey}
                className="py-2 px-4 bg-[#bbf7d0] hover:bg-[#86efac] text-[#14532d] border-2 border-[#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap cursor-pointer"
              >
                {copiedKey ? (
                  <Check className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
                ) : (
                  <Copy className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
                )}
                <span>{copiedKey ? "Tersalin!" : "Salin Public Key"}</span>
              </button>
              <span className="text-[11px] font-mono text-[#52525b] truncate" title={status.ssh_key_path}>
                {status.ssh_key_path}
              </span>
            </div>
          </div>
        ) : (
          <button
            type="button"
            disabled={generatingKey}
            onClick={handleGenerateSshKey}
            className="py-2 px-4 bg-[#ffffff] hover:bg-[#fde047] text-[#09090b] border-2 border-[#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap cursor-pointer disabled:opacity-50"
          >
            {generatingKey ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" aria-hidden="true" />
            ) : (
              <KeyRound className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
            )}
            <span>{generatingKey ? "Membuat Key..." : "Buat SSH Key (ed25519)"}</span>
          </button>
        )}
      </div>

      {/* Beginner Cheat Sheet */}
      <div className="p-5 bg-[#fffefb] border-2.5 border-[#09090b] space-y-3">
        <h3 className="text-xs font-black text-[#09090b] flex items-center gap-2">
          <BookOpen className="w-4 h-4 shrink-0" aria-hidden="true" />
          <span>Perintah Dasar Git untuk Pemula</span>
        </h3>
        <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5 text-[11px]">
          <div className="p-2.5 bg-[#ffffff] border border-[#09090b]/40">
            <code className="font-mono font-black text-[#09090b] block">git init</code>
            <span className="text-[#52525b] font-medium">Mulai tracking di folder proyek</span>
          </div>
          <div className="p-2.5 bg-[#ffffff] border border-[#09090b]/40">
            <code className="font-mono font-black text-[#09090b] block">git add .</code>
            <span className="text-[#52525b] font-medium">Siapkan semua perubahan</span>
          </div>
          <div className="p-2.5 bg-[#ffffff] border border-[#09090b]/40">
            <code className="font-mono font-black text-[#09090b] block">git commit -m &quot;pesan&quot;</code>
            <span className="text-[#52525b] font-medium">Simpan riwayat perubahan</span>
          </div>
          <div className="p-2.5 bg-[#ffffff] border border-[#09090b]/40">
            <code className="font-mono font-black text-[#09090b] block">git push -u origin main</code>
            <span className="text-[#52525b] font-medium">Unggah ke GitHub / GitLab</span>
          </div>
        </div>
      </div>
    </div>
  );
}
