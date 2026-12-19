import { useState, useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  Database,
  RefreshCw,
  Plus,
  Trash2,
  KeyRound,
  UserPlus,
  ExternalLink,
  Download,
  Upload,
  Copy,
  Check,
  Loader2,
  AlertTriangle,
  ShieldCheck,
  Search,
  Eye,
  EyeOff,
  ChevronDown,
  X,
  Pencil,
} from "lucide-react";
import { formatFriendlyError } from "../utils/formatError";

interface DbInfo {
  name: string;
  size_mb: string;
  table_count: number;
  is_system: boolean;
  assigned_user: string | null;
  has_user_sso: boolean;
}

interface DbUserInfo {
  username: string;
  host: string;
  has_saved_password: boolean;
  is_admin: boolean;
  assigned_db: string | null;
}

interface DbOverview {
  engine: string;
  connected: boolean;
  error: string | null;
  admin_user: string;
  has_admin_password: boolean;
  databases: DbInfo[];
  users: DbUserInfo[];
}

interface DatabaseManagerTabProps {
  showToastMsg: (message: string, type?: "success" | "error") => void;
}

type DbSectionTab = "databases" | "users" | "security";

type ConfirmAction =
  | { type: "database"; name: string }
  | { type: "user"; username: string; host: string }
  | { type: "reset-admin-password" };

function makeDefaultDbUser(dbName: string): string {
  const suffix = "_user";
  const maxPrefix = 32 - suffix.length;
  return `${dbName.slice(0, maxPrefix)}${suffix}`;
}

function makeRandomPassword(len = 16): string {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
  let out = "";
  const arr = new Uint32Array(len);
  crypto.getRandomValues(arr);
  for (let i = 0; i < len; i++) {
    out += chars[arr[i] % chars.length];
  }
  return out;
}

export default function DatabaseManagerTab({ showToastMsg }: DatabaseManagerTabProps) {
  const [engine, setEngine] = useState<"mysql" | "pgsql">("mysql");
  const [activeSection, setActiveSection] = useState<DbSectionTab>("databases");
  const [overview, setOverview] = useState<DbOverview | null>(null);
  const [loading, setLoading] = useState<boolean>(false);

  // Filters
  const [searchQuery, setSearchQuery] = useState<string>("");

  // Forms
  const [newDbName, setNewDbName] = useState<string>("");
  const [newUserName, setNewUserName] = useState<string>("");
  const [newUserPassword, setNewUserPassword] = useState<string>("");
  const [newUserDb, setNewUserDb] = useState<string>("*");
  const [adminPassword, setAdminPassword] = useState<string>("");
  const [showAdminPw, setShowAdminPw] = useState<boolean>(false);
  const [copiedDb, setCopiedDb] = useState<string | null>(null);

  // Custom dropdown, confirmation modal, assign user modal, rename DB modal, & edit user modal
  const [dbDropdownOpen, setDbDropdownOpen] = useState<boolean>(false);
  const [confirmAction, setConfirmAction] = useState<ConfirmAction | null>(null);
  const [assignModalDb, setAssignModalDb] = useState<DbInfo | null>(null);
  const [assignUsername, setAssignUsername] = useState<string>("");
  const [assignPassword, setAssignPassword] = useState<string>("");
  const [assignShowPw, setAssignShowPw] = useState<boolean>(false);
  const [assignOpenPma, setAssignOpenPma] = useState<boolean>(true);
  const [renameDbTarget, setRenameDbTarget] = useState<string | null>(null);
  const [renameDbValue, setRenameDbValue] = useState<string>("");
  const [editUserTarget, setEditUserTarget] = useState<DbUserInfo | null>(null);
  const [editUserName, setEditUserName] = useState<string>("");
  const [editUserPassword, setEditUserPassword] = useState<string>("");
  const [editUserShowPw, setEditUserShowPw] = useState<boolean>(false);
  const [editUserDb, setEditUserDb] = useState<string>("*");
  const dbDropdownRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (dbDropdownRef.current && !dbDropdownRef.current.contains(e.target as Node)) {
        setDbDropdownOpen(false);
      }
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setDbDropdownOpen(false);
        if (!loading) {
          setConfirmAction(null);
          setAssignModalDb(null);
          setRenameDbTarget(null);
          setEditUserTarget(null);
        }
      }
    };
    document.addEventListener("mousedown", handleClickOutside);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("mousedown", handleClickOutside);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [loading]);

  const openRenameDbModal = (dbName: string) => {
    setRenameDbTarget(dbName);
    setRenameDbValue(dbName);
  };

  const handleRenameDbSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!renameDbTarget || !renameDbValue.trim()) {
      showToastMsg("Nama database baru wajib diisi.", "error");
      return;
    }
    setLoading(true);
    try {
      const res = await invoke<string>("db_rename_database", {
        engine,
        oldName: renameDbTarget,
        newName: renameDbValue.trim(),
      });
      showToastMsg(res, "success");
      setRenameDbTarget(null);
      await fetchOverview(engine);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  const openEditUserModal = (user: DbUserInfo) => {
    setEditUserTarget(user);
    setEditUserName(user.username);
    setEditUserPassword("");
    setEditUserShowPw(false);
    setEditUserDb(user.assigned_db || "*");
  };

  const handleEditUserSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editUserTarget || !editUserName.trim()) {
      showToastMsg("Username wajib diisi.", "error");
      return;
    }
    setLoading(true);
    try {
      const res = await invoke<string>("db_update_user", {
        engine,
        oldUsername: editUserTarget.username,
        newUsername: editUserName.trim(),
        newPassword: editUserPassword,
        targetDb: editUserDb === "*" ? null : editUserDb,
      });
      showToastMsg(res, "success");
      setEditUserTarget(null);
      await fetchOverview(engine);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  const openAssignModal = (db: DbInfo) => {
    setAssignModalDb(db);
    setAssignUsername(db.assigned_user || makeDefaultDbUser(db.name));
    setAssignPassword(makeRandomPassword(16));
    setAssignShowPw(false);
    setAssignOpenPma(true);
  };

  const handleAssignUserSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!assignModalDb) return;
    const cleanUser = assignUsername.trim();
    if (!cleanUser || !assignPassword) {
      showToastMsg("Username dan password user database wajib diisi.", "error");
      return;
    }
    setLoading(true);
    try {
      const targetDbName = assignModalDb.name;
      const res = await invoke<string>("db_assign_database_user", {
        engine,
        dbName: targetDbName,
        username: cleanUser,
        password: assignPassword,
      });
      showToastMsg(res, "success");
      setAssignModalDb(null);
      await fetchOverview(engine);
      if (assignOpenPma && engine === "mysql") {
        await handleOpenPmaSso(cleanUser, targetDbName);
      }
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  const fetchOverview = async (targetEngine: "mysql" | "pgsql" = engine) => {
    setLoading(true);
    try {
      const data = await invoke<DbOverview>("db_sync_overview", { engine: targetEngine });
      setOverview(data);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    setSearchQuery("");
    setDbDropdownOpen(false);
    fetchOverview(engine);
  }, [engine]);

  const handleCreateDb = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newDbName.trim()) {
      showToastMsg("Nama database wajib diisi.", "error");
      return;
    }
    setLoading(true);
    try {
      const res = await invoke<string>("db_create_database", {
        engine,
        name: newDbName.trim(),
        charset: engine === "mysql" ? "utf8mb4" : "UTF8",
      });
      showToastMsg(res, "success");
      setNewDbName("");
      await fetchOverview(engine);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  const handleCreateUser = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newUserName.trim()) {
      showToastMsg("Username database wajib diisi.", "error");
      return;
    }
    if (engine === "mysql" && !newUserPassword) {
      showToastMsg("Password user MySQL wajib diisi agar Auto-Login phpMyAdmin berfungsi.", "error");
      return;
    }
    setLoading(true);
    try {
      const res = await invoke<string>("db_create_user", {
        engine,
        username: newUserName.trim(),
        password: newUserPassword,
        targetDb: newUserDb === "*" ? null : newUserDb,
      });
      showToastMsg(res, "success");
      setNewUserName("");
      setNewUserPassword("");
      setNewUserDb("*");
      setDbDropdownOpen(false);
      await fetchOverview(engine);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  const handleUpdateAdminPassword = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!adminPassword.trim()) {
      showToastMsg("Masukkan password baru atau gunakan Reset Kosong.", "error");
      return;
    }
    setLoading(true);
    try {
      const res = await invoke<string>("db_update_admin_password", {
        engine,
        newPassword: adminPassword,
      });
      showToastMsg(res, "success");
      setAdminPassword("");
      await fetchOverview(engine);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  const handleExecuteConfirm = async () => {
    if (!confirmAction) return;
    setLoading(true);
    try {
      if (confirmAction.type === "database") {
        const res = await invoke<string>("db_drop_database", {
          engine,
          name: confirmAction.name,
        });
        showToastMsg(res, "success");
      } else if (confirmAction.type === "user") {
        const res = await invoke<string>("db_drop_user", {
          engine,
          username: confirmAction.username,
          host: confirmAction.host,
        });
        showToastMsg(res, "success");
      } else {
        const res = await invoke<string>("db_update_admin_password", {
          engine,
          newPassword: "",
        });
        showToastMsg(res, "success");
        setAdminPassword("");
      }
      setConfirmAction(null);
      await fetchOverview(engine);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  const handleOpenPmaSso = async (username: string, dbName?: string) => {
    try {
      const res = await invoke<string>("db_open_phpmyadmin_sso", {
        username,
        dbName: dbName || null,
      });
      showToastMsg(res, "success");
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    }
  };

  const handleExportSql = async (dbName: string) => {
    try {
      const outPath = await save({
        title: `Export Database ${dbName}`,
        defaultPath: `${dbName}.sql`,
        filters: [{ name: "SQL Backup", extensions: ["sql"] }],
      });
      if (!outPath) return;
      setLoading(true);
      const res = await invoke<string>("db_export_sql", {
        engine,
        dbName,
        outputPath: outPath,
      });
      showToastMsg(res, "success");
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  const handleImportSql = async (dbName: string) => {
    try {
      const selected = await open({
        title: `Import File SQL ke ${dbName}`,
        multiple: false,
        filters: [{ name: "SQL File", extensions: ["sql"] }],
      });
      if (!selected || typeof selected !== "string") return;
      setLoading(true);
      const res = await invoke<string>("db_import_sql", {
        engine,
        dbName,
        sqlPath: selected,
      });
      showToastMsg(res, "success");
      await fetchOverview(engine);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    } finally {
      setLoading(false);
    }
  };

  const handleCopyEnv = async (db: DbInfo) => {
    try {
      const snippet = await invoke<string>("db_get_env_snippet", {
        engine,
        dbName: db.name,
      });
      await navigator.clipboard.writeText(snippet);
      setCopiedDb(db.name);
      showToastMsg(`Konfigurasi .env untuk '${db.name}' (termasuk password tersimpan) disalin.`, "success");
      setTimeout(() => setCopiedDb(null), 1800);
    } catch (err) {
      showToastMsg(formatFriendlyError(err), "error");
    }
  };

  const allDatabases = overview?.databases || [];
  const userDatabases = allDatabases.filter((d) => !d.is_system);

  const filteredDatabases = userDatabases.filter((db) => {
    if (searchQuery.trim() && !db.name.toLowerCase().includes(searchQuery.trim().toLowerCase())) {
      return false;
    }
    return true;
  });

  const totalDisplayedSizeMb = filteredDatabases
    .reduce((acc, db) => acc + (parseFloat(db.size_mb) || 0), 0)
    .toFixed(2);

  const adminLabel = engine === "mysql" ? "root" : "postgres";
  const engineLabel = engine === "mysql" ? "MySQL 8.0" : "PostgreSQL 18";
  const engineHostPort = engine === "mysql" ? "127.0.0.1:3306" : "127.0.0.1:5432";

  return (
    <div className="space-y-4 animate-fade-in text-[#18181b]">
      {/* Page Header Row 1: Title + Status + Engine Switcher */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-center gap-3 min-w-0">
          <h2 className="text-xl font-black tracking-tight text-[#09090b] whitespace-nowrap">
            Kelola Database
          </h2>
          <span
            className={`inline-flex items-center gap-1.5 text-[11px] font-bold px-2.5 py-0.5 border-2 border-[#09090b] whitespace-nowrap shrink-0 ${
              overview?.connected
                ? "bg-[#bbf7d0] text-[#14532d]"
                : "bg-[#fecaca] text-[#7f1d1d]"
            }`}
          >
            <span
              className={`w-2 h-2 rounded-full shrink-0 ${
                overview?.connected ? "bg-[#14532d]" : "bg-[#7f1d1d]"
              }`}
              aria-hidden="true"
            />
            {overview?.connected ? "Terhubung" : "Offline"}
          </span>
          <span className="text-xs font-mono font-semibold text-[#52525b] whitespace-nowrap shrink-0">
            {engineHostPort}
          </span>
        </div>

        {/* Segmented Engine Switcher */}
        <div
          role="group"
          aria-label="Pilih mesin database"
          className="inline-flex p-0.5 bg-[#eae6df] border-2 border-[#09090b] shrink-0"
        >
          <button
            type="button"
            onClick={() => setEngine("mysql")}
            aria-pressed={engine === "mysql"}
            className={`px-3 py-1.5 text-xs font-black whitespace-nowrap shrink-0 cursor-pointer transition-colors ${
              engine === "mysql"
                ? "bg-[#fde047] text-[#09090b] border border-[#09090b]"
                : "text-[#52525b] hover:text-[#09090b]"
            }`}
          >
            MySQL 8.0
          </button>
          <button
            type="button"
            onClick={() => setEngine("pgsql")}
            aria-pressed={engine === "pgsql"}
            className={`px-3 py-1.5 text-xs font-black whitespace-nowrap shrink-0 cursor-pointer transition-colors ${
              engine === "pgsql"
                ? "bg-[#7dd3fc] text-[#09090b] border border-[#09090b]"
                : "text-[#52525b] hover:text-[#09090b]"
            }`}
          >
            PostgreSQL 18
          </button>
        </div>
      </div>

      {/* Row 2: Section Navigation Tabs (left) + Root phpMyAdmin & Sync (right) */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b-2 border-[#09090b] pb-3">
        <div
          role="tablist"
          aria-label="Bagian kelola database"
          className="flex flex-wrap items-center gap-2"
        >
          <button
            type="button"
            role="tab"
            aria-selected={activeSection === "databases"}
            onClick={() => setActiveSection("databases")}
            className={`px-3.5 py-2 text-xs font-black border-2 border-[#09090b] inline-flex items-center gap-2 whitespace-nowrap shrink-0 cursor-pointer transition-colors ${
              activeSection === "databases"
                ? "bg-[#fde047] text-[#09090b] shadow-[2px_2px_0px_0px_#09090b]"
                : "bg-[#ffffff] text-[#52525b] hover:text-[#09090b] hover:bg-[#f4f1ea]"
            }`}
          >
            <Database className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
            <span>Database</span>
            <span className="font-mono text-[11px] bg-[#09090b]/10 px-1.5 py-0.5 leading-none">
              {userDatabases.length}
            </span>
          </button>

          <button
            type="button"
            role="tab"
            aria-selected={activeSection === "users"}
            onClick={() => setActiveSection("users")}
            className={`px-3.5 py-2 text-xs font-black border-2 border-[#09090b] inline-flex items-center gap-2 whitespace-nowrap shrink-0 cursor-pointer transition-colors ${
              activeSection === "users"
                ? "bg-[#fde047] text-[#09090b] shadow-[2px_2px_0px_0px_#09090b]"
                : "bg-[#ffffff] text-[#52525b] hover:text-[#09090b] hover:bg-[#f4f1ea]"
            }`}
          >
            <UserPlus className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
            <span>User &amp; Akses</span>
            <span className="font-mono text-[11px] bg-[#09090b]/10 px-1.5 py-0.5 leading-none">
              {overview?.users.length || 0}
            </span>
          </button>

          <button
            type="button"
            role="tab"
            aria-selected={activeSection === "security"}
            onClick={() => setActiveSection("security")}
            className={`px-3.5 py-2 text-xs font-black border-2 border-[#09090b] inline-flex items-center gap-2 whitespace-nowrap shrink-0 cursor-pointer transition-colors ${
              activeSection === "security"
                ? "bg-[#fde047] text-[#09090b] shadow-[2px_2px_0px_0px_#09090b]"
                : "bg-[#ffffff] text-[#52525b] hover:text-[#09090b] hover:bg-[#f4f1ea]"
            }`}
          >
            <KeyRound className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
            <span>Password {adminLabel}</span>
            <span
              className={`text-[10px] font-bold px-1.5 py-0.5 leading-none border border-[#09090b]/40 ${
                overview?.has_admin_password
                  ? "bg-[#bbf7d0] text-[#14532d]"
                  : "bg-[#eae6df] text-[#52525b]"
              }`}
            >
              {overview?.has_admin_password ? "Aktif" : "Kosong"}
            </span>
          </button>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {engine === "mysql" && overview?.connected && (
            <button
              type="button"
              onClick={() => handleOpenPmaSso("root")}
              className="py-2 px-3 bg-[#bbf7d0] hover:bg-[#86efac] text-[#14532d] border-2 border-[#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap shrink-0 cursor-pointer transition-colors"
              title="Akses Root — Buka phpMyAdmin dengan semua database"
            >
              <ExternalLink className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
              <span>phpMyAdmin (root)</span>
            </button>
          )}

          <button
            type="button"
            disabled={loading}
            onClick={() => fetchOverview(engine)}
            className="py-2 px-3 bg-[#ffffff] hover:bg-[#fde047] text-[#09090b] border-2 border-[#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap shrink-0 cursor-pointer disabled:opacity-50 transition-colors"
          >
            {loading ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" aria-hidden="true" />
            ) : (
              <RefreshCw className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
            )}
            <span>Sinkronisasi</span>
          </button>
        </div>
      </div>

      {/* Connection Error Banner */}
      {overview && !overview.connected && overview.error && (
        <div className="p-4 bg-[#fef2f2] border-2.5 border-[#09090b] flex items-start gap-3 text-[#7f1d1d]">
          <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" aria-hidden="true" />
          <div className="text-xs space-y-1 min-w-0">
            <p className="font-black">Tidak dapat terhubung ke server {engineLabel}</p>
            <p className="font-mono font-semibold break-all text-[11px]">{overview.error}</p>
            <p className="font-medium text-[#7f1d1d]/90">
              Nyalakan service {engineLabel} di <strong>Service Panel</strong>, lalu klik <strong>Sinkronisasi</strong>.
            </p>
          </div>
        </div>
      )}

      {/* TAB 1: DATABASES */}
      {activeSection === "databases" && (
        <div className="bg-[#ffffff] border-3 border-[#09090b] shadow-[4px_4px_0px_0px_#09090b]">
          {/* Single-line Toolbar */}
          <div className="p-3 bg-[#fffefb] border-b-2 border-[#09090b] flex items-center justify-between gap-3">
            <form onSubmit={handleCreateDb} className="flex items-center gap-2 flex-1 min-w-0">
              <input
                type="text"
                aria-label="Nama database baru"
                placeholder="Nama database baru (mis. db_toko)"
                value={newDbName}
                onChange={(e) => setNewDbName(e.target.value)}
                className="flex-1 min-w-[200px] bg-[#ffffff] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b]"
              />
              <button
                type="submit"
                disabled={loading || !overview?.connected}
                className="py-2 px-3.5 bg-[#fde047] hover:bg-[#fef08a] text-[#09090b] border-2 border-[#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap cursor-pointer disabled:opacity-50 shrink-0 transition-colors"
              >
                <Plus className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
                <span>Buat DB</span>
              </button>
            </form>

            <div className="flex items-center gap-2 shrink-0">
              <div className="flex items-center gap-2 w-56 bg-[#ffffff] border-2 border-[#09090b] rounded-[6px] px-2.5 py-1.5">
                <Search className="w-3.5 h-3.5 text-[#52525b] shrink-0" aria-hidden="true" />
                <input
                  type="search"
                  aria-label="Cari database"
                  placeholder="Cari database..."
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  className="w-full min-w-0 bg-transparent text-xs font-semibold text-[#09090b] border-0 p-0 focus:outline-none"
                />
              </div>
            </div>
          </div>

          {/* Table Content */}
          {!overview?.connected ? (
            <div className="py-12 px-4 text-center text-xs text-[#52525b] font-semibold">
              Server {engineLabel} belum terhubung. Nyalakan service di <strong>Service Panel</strong> lalu klik <strong>Sinkronisasi</strong>.
            </div>
          ) : filteredDatabases.length === 0 ? (
            <div className="py-12 px-4 text-center text-xs text-[#52525b] font-semibold space-y-1">
              {searchQuery.trim() ? (
                <p>Tidak ada database yang cocok dengan &ldquo;{searchQuery.trim()}&rdquo;.</p>
              ) : (
                <p>Belum ada database proyek. Ketik nama di kolom atas lalu klik <strong>Buat DB</strong>.</p>
              )}
            </div>
          ) : (
            <>
              <div>
                <table className="w-full text-left border-collapse table-fixed">
                  <thead>
                    <tr className="bg-[#eae6df] border-b-2 border-[#09090b] text-[11px] font-black text-[#09090b]">
                      <th className="py-2.5 px-4 whitespace-nowrap">Database</th>
                      {engine === "mysql" && (
                        <th className="py-2.5 px-3 w-[130px] whitespace-nowrap">User DB</th>
                      )}
                      <th className="py-2.5 px-2.5 w-[56px] text-right whitespace-nowrap">Tabel</th>
                      <th className="py-2.5 px-3 w-[92px] text-right whitespace-nowrap">Ukuran</th>
                      <th className="py-2.5 pl-4 pr-4 w-[430px] text-right whitespace-nowrap">Aksi</th>
                    </tr>
                  </thead>
                  <tbody>
                    {filteredDatabases.map((db) => (
                      <tr
                        key={db.name}
                        className="border-b border-[#09090b]/15 last:border-b-0 hover:bg-[#f4f1ea]/70 transition-colors"
                      >
                        <td className="py-2.5 px-4">
                          <span
                            className="text-xs font-black font-mono text-[#09090b] truncate block"
                            title={db.name}
                          >
                            {db.name}
                          </span>
                        </td>
                        {engine === "mysql" && (
                          <td className="py-2.5 px-2.5 whitespace-nowrap overflow-hidden">
                            {db.assigned_user && db.has_user_sso ? (
                              <span
                                className="text-[11px] font-mono font-bold text-[#14532d] truncate block"
                                title={`User khusus: ${db.assigned_user} (Auto-Login siap)`}
                              >
                                {db.assigned_user}
                              </span>
                            ) : db.assigned_user ? (
                              <span
                                className="text-[11px] font-mono font-semibold text-[#713f12] truncate block"
                                title={`User '${db.assigned_user}' belum punya password tersimpan di Envku`}
                              >
                                {db.assigned_user} *
                              </span>
                            ) : (
                              <span className="text-[11px] text-[#52525b] font-medium whitespace-nowrap">
                                Belum ada
                              </span>
                            )}
                          </td>
                        )}
                        <td className="py-2.5 px-2 text-xs font-mono font-semibold text-[#52525b] text-right whitespace-nowrap tabular-nums">
                          {db.table_count}
                        </td>
                        <td className="py-2.5 px-2.5 text-xs font-mono font-semibold text-[#52525b] text-right whitespace-nowrap tabular-nums">
                          {db.size_mb} MB
                        </td>
                        <td className="py-2.5 pl-4 pr-3 whitespace-nowrap">
                          <div className="flex flex-nowrap items-center justify-end gap-1.5 whitespace-nowrap">
                            {engine === "mysql" && (
                              db.assigned_user && db.has_user_sso ? (
                                <button
                                  type="button"
                                  onClick={() => handleOpenPmaSso(db.assigned_user!, db.name)}
                                  className="py-1.5 px-2 bg-[#bbf7d0] hover:bg-[#86efac] text-[#14532d] border-2 border-[#09090b] text-[11px] font-black inline-flex items-center gap-1 whitespace-nowrap shrink-0 cursor-pointer transition-colors"
                                  title={`Buka ${db.name} di phpMyAdmin sebagai '${db.assigned_user}'`}
                                >
                                  <ExternalLink className="w-3 h-3 shrink-0" aria-hidden="true" />
                                  <span className="whitespace-nowrap">phpMyAdmin</span>
                                </button>
                              ) : (
                                <button
                                  type="button"
                                  onClick={() => openAssignModal(db)}
                                  className="py-1.5 px-2 bg-[#fef08a] hover:bg-[#fde047] text-[#713f12] border-2 border-[#09090b] text-[11px] font-black inline-flex items-center gap-1 whitespace-nowrap shrink-0 cursor-pointer transition-colors"
                                  title={`Buat atau atur user khusus untuk database ${db.name}`}
                                >
                                  <UserPlus className="w-3 h-3 shrink-0" aria-hidden="true" />
                                  <span className="whitespace-nowrap">Atur User</span>
                                </button>
                              )
                            )}
                            <button
                              type="button"
                              onClick={() => handleCopyEnv(db)}
                              className="py-1.5 px-2 bg-[#ffffff] hover:bg-[#fde047] text-[#09090b] border-2 border-[#09090b] text-[11px] font-bold inline-flex items-center gap-1 whitespace-nowrap shrink-0 cursor-pointer transition-colors"
                              title="Salin konfigurasi .env Laravel"
                            >
                              {copiedDb === db.name ? (
                                <Check className="w-3 h-3 text-[#14532d] shrink-0" aria-hidden="true" />
                              ) : (
                                <Copy className="w-3 h-3 shrink-0" aria-hidden="true" />
                              )}
                              <span className="whitespace-nowrap">.env</span>
                            </button>
                            <button
                              type="button"
                              onClick={() => handleExportSql(db.name)}
                              className="py-1.5 px-2 bg-[#ffffff] hover:bg-[#fde047] text-[#09090b] border-2 border-[#09090b] text-[11px] font-bold inline-flex items-center gap-1 whitespace-nowrap shrink-0 cursor-pointer transition-colors"
                              title="Export backup .sql"
                            >
                              <Download className="w-3 h-3 shrink-0" aria-hidden="true" />
                              <span className="whitespace-nowrap">Export</span>
                            </button>
                            <button
                              type="button"
                              onClick={() => handleImportSql(db.name)}
                              className="py-1.5 px-2 bg-[#ffffff] hover:bg-[#fde047] text-[#09090b] border-2 border-[#09090b] text-[11px] font-bold inline-flex items-center gap-1 whitespace-nowrap shrink-0 cursor-pointer transition-colors"
                              title="Import file .sql"
                            >
                              <Upload className="w-3 h-3 shrink-0" aria-hidden="true" />
                              <span className="whitespace-nowrap">Import</span>
                            </button>
                            <button
                              type="button"
                              onClick={() => openRenameDbModal(db.name)}
                              className="p-1.5 bg-[#fffefb] hover:bg-[#fde047] text-[#09090b] border-2 border-[#09090b] shrink-0 cursor-pointer transition-colors"
                              title={`Ubah nama database ${db.name}`}
                              aria-label={`Ubah nama database ${db.name}`}
                            >
                              <Pencil className="w-3.5 h-3.5" aria-hidden="true" />
                            </button>
                            <button
                              type="button"
                              onClick={() => setConfirmAction({ type: "database", name: db.name })}
                              className="p-1.5 bg-[#fffefb] hover:bg-[#fecaca] text-[#7f1d1d] border-2 border-[#09090b] shrink-0 cursor-pointer transition-colors"
                              title={`Hapus database ${db.name}`}
                              aria-label={`Hapus database ${db.name}`}
                            >
                              <Trash2 className="w-3.5 h-3.5" aria-hidden="true" />
                            </button>
                          </div>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              {/* Quiet real summary footer */}
              <div className="px-4 py-2 bg-[#fffefb] border-t border-[#09090b]/20 flex items-center justify-between text-[11px] font-semibold text-[#52525b]">
                <span>
                  Menampilkan {filteredDatabases.length} dari {userDatabases.length} database
                </span>
                <span className="font-mono tabular-nums">Total: {totalDisplayedSizeMb} MB</span>
              </div>
            </>
          )}
        </div>
      )}

      {/* TAB 2: USERS & PRIVILEGES */}
      {activeSection === "users" && (
        <div className="bg-[#ffffff] border-3 border-[#09090b] shadow-[4px_4px_0px_0px_#09090b]">
          {/* Inline Create User Bar */}
          <form
            onSubmit={handleCreateUser}
            className="p-3 bg-[#fffefb] border-b-2 border-[#09090b] grid grid-cols-[1fr_1fr_1.15fr_auto] gap-2.5 items-center"
          >
            <input
              type="text"
              aria-label="Username database baru"
              placeholder="Username baru"
              value={newUserName}
              onChange={(e) => setNewUserName(e.target.value)}
              className="w-full min-w-0 bg-[#ffffff] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b]"
            />
            <input
              type="password"
              aria-label="Password user database baru"
              placeholder="Password user"
              value={newUserPassword}
              onChange={(e) => setNewUserPassword(e.target.value)}
              className="w-full min-w-0 bg-[#ffffff] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b]"
            />

            {/* Themed Custom Dropdown */}
            <div ref={dbDropdownRef} className="relative min-w-0">
              <button
                type="button"
                aria-haspopup="listbox"
                aria-expanded={dbDropdownOpen}
                aria-label="Hak akses database untuk user baru"
                onClick={() => setDbDropdownOpen((v) => !v)}
                className="w-full bg-[#ffffff] hover:bg-[#f4f1ea] border-2 border-[#09090b] px-3 py-2 text-xs font-bold text-[#09090b] flex items-center justify-between gap-2 cursor-pointer transition-colors"
              >
                <span className="truncate font-mono">
                  {newUserDb === "*" ? "Semua Database (*)" : `Khusus: ${newUserDb}`}
                </span>
                <ChevronDown
                  className={`w-4 h-4 shrink-0 transition-transform ${dbDropdownOpen ? "rotate-180" : ""}`}
                  aria-hidden="true"
                />
              </button>

              {dbDropdownOpen && (
                <div
                  role="listbox"
                  aria-label="Pilih database hak akses"
                  className="absolute left-0 right-0 mt-1.5 bg-[#ffffff] border-2.5 border-[#09090b] shadow-[4px_4px_0px_0px_#09090b] max-h-60 overflow-y-auto z-30"
                >
                  <button
                    type="button"
                    role="option"
                    aria-selected={newUserDb === "*"}
                    onClick={() => {
                      setNewUserDb("*");
                      setDbDropdownOpen(false);
                    }}
                    className={`w-full text-left px-3 py-2 text-xs font-bold border-b border-[#09090b]/20 flex items-center justify-between gap-2 cursor-pointer transition-colors ${
                      newUserDb === "*"
                        ? "bg-[#fde047] text-[#09090b] font-black"
                        : "text-[#18181b] hover:bg-[#7dd3fc]"
                    }`}
                  >
                    <span className="whitespace-nowrap">Semua Database (*)</span>
                    {newUserDb === "*" && <Check className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />}
                  </button>

                  {userDatabases.length === 0 ? (
                    <div className="px-3 py-2.5 text-[11px] text-[#52525b] font-semibold">
                      Belum ada database proyek.
                    </div>
                  ) : (
                    userDatabases.map((d) => {
                      const isSelected = newUserDb === d.name;
                      return (
                        <button
                          key={d.name}
                          type="button"
                          role="option"
                          aria-selected={isSelected}
                          onClick={() => {
                            setNewUserDb(d.name);
                            setDbDropdownOpen(false);
                          }}
                          className={`w-full text-left px-3 py-2 text-xs font-mono font-bold border-b border-[#09090b]/15 last:border-b-0 flex items-center justify-between gap-2 cursor-pointer transition-colors ${
                            isSelected
                              ? "bg-[#fde047] text-[#09090b] font-black"
                              : "text-[#18181b] hover:bg-[#7dd3fc]"
                          }`}
                        >
                          <span className="truncate" title={d.name}>
                            {d.name}
                          </span>
                          {isSelected && <Check className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />}
                        </button>
                      );
                    })
                  )}
                </div>
              )}
            </div>

            <button
              type="submit"
              disabled={loading || !overview?.connected}
              className="py-2 px-4 bg-[#fde047] hover:bg-[#fef08a] text-[#09090b] border-2 border-[#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap cursor-pointer disabled:opacity-50 shrink-0 transition-colors"
            >
              <Plus className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
              <span>Buat User</span>
            </button>
          </form>

          {!overview?.connected ? (
            <div className="py-12 px-4 text-center text-xs text-[#52525b] font-semibold">
              Server {engineLabel} belum terhubung. Nyalakan service di <strong>Service Panel</strong> lalu klik <strong>Sinkronisasi</strong>.
            </div>
          ) : !overview?.users.length ? (
            <div className="py-12 px-4 text-center text-xs text-[#52525b] font-semibold">
              Belum ada user terdeteksi di server. Tambahkan user melalui form di atas.
            </div>
          ) : (
            <div>
              <table className="w-full text-left border-collapse">
                <thead>
                  <tr className="bg-[#eae6df] border-b-2 border-[#09090b] text-[11px] font-black text-[#09090b]">
                    <th className="py-2.5 px-4 whitespace-nowrap">Username</th>
                    {engine === "mysql" && (
                      <th className="py-2.5 px-3 whitespace-nowrap">Database</th>
                    )}
                    <th className="py-2.5 px-3 w-28 whitespace-nowrap">Peran</th>
                    <th className="py-2.5 px-4 text-right whitespace-nowrap">Aksi</th>
                  </tr>
                </thead>
                <tbody>
                  {overview.users.map((u) => (
                    <tr
                      key={u.username}
                      className="border-b border-[#09090b]/15 last:border-b-0 hover:bg-[#f4f1ea]/70 transition-colors"
                    >
                      <td className="py-2.5 px-4 text-xs font-mono font-black text-[#09090b] whitespace-nowrap">
                        {u.username}
                      </td>
                      {engine === "mysql" && (
                        <td className="py-2.5 px-3 text-xs font-mono font-semibold text-[#52525b] whitespace-nowrap">
                          {u.is_admin ? "Semua (*)" : u.assigned_db || "—"}
                        </td>
                      )}
                      <td className="py-2.5 px-3 whitespace-nowrap">
                        {u.is_admin ? (
                          <span className="text-[11px] font-black px-2 py-0.5 bg-[#fef08a] border border-[#09090b] text-[#713f12] inline-flex items-center gap-1 whitespace-nowrap">
                            <ShieldCheck className="w-3 h-3 shrink-0" aria-hidden="true" />
                            Admin
                          </span>
                        ) : (
                          <span className="text-[11px] font-semibold text-[#52525b]">
                            User
                          </span>
                        )}
                      </td>
                      <td className="py-2.5 px-4">
                        <div className="flex items-center justify-end gap-1.5 whitespace-nowrap">
                          {engine === "mysql" && u.has_saved_password && (
                            <button
                              type="button"
                              onClick={() => handleOpenPmaSso(u.username)}
                              className="py-1.5 px-2.5 bg-[#bbf7d0] hover:bg-[#86efac] text-[#14532d] border-2 border-[#09090b] text-[11px] font-black inline-flex items-center gap-1 whitespace-nowrap shrink-0 cursor-pointer transition-colors"
                              title={`Masuk langsung ke phpMyAdmin sebagai '${u.username}' tanpa password`}
                            >
                              <ExternalLink className="w-3 h-3 shrink-0" aria-hidden="true" />
                              <span>Login phpMyAdmin</span>
                            </button>
                          )}
                          {!u.is_admin && (
                            <>
                              <button
                                type="button"
                                onClick={() => openEditUserModal(u)}
                                className="py-1.5 px-2.5 bg-[#ffffff] hover:bg-[#fde047] text-[#09090b] border-2 border-[#09090b] text-[11px] font-bold inline-flex items-center gap-1 whitespace-nowrap shrink-0 cursor-pointer transition-colors"
                                title={`Edit user atau ganti password '${u.username}'`}
                                aria-label={`Edit user ${u.username}`}
                              >
                                <Pencil className="w-3 h-3 shrink-0" aria-hidden="true" />
                                <span>Edit / Password</span>
                              </button>
                              <button
                                type="button"
                                onClick={() =>
                                  setConfirmAction({
                                    type: "user",
                                    username: u.username,
                                    host: "",
                                  })
                                }
                                className="p-1.5 bg-[#fffefb] hover:bg-[#fecaca] text-[#7f1d1d] border-2 border-[#09090b] shrink-0 cursor-pointer transition-colors"
                                title={`Hapus user ${u.username} dari semua host`}
                                aria-label={`Hapus user ${u.username}`}
                              >
                                <Trash2 className="w-3.5 h-3.5" aria-hidden="true" />
                              </button>
                            </>
                          )}
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      {/* TAB 3: ADMIN PASSWORD SECURITY */}
      {activeSection === "security" && (
        <form
          onSubmit={handleUpdateAdminPassword}
          className="p-6 bg-[#ffffff] border-3 border-[#09090b] shadow-[4px_4px_0px_0px_#09090b] space-y-4 max-w-2xl"
        >
          <div className="flex items-center justify-between gap-3">
            <h3 className="text-sm font-black text-[#09090b] flex items-center gap-2 whitespace-nowrap">
              <KeyRound className="w-4 h-4 shrink-0" aria-hidden="true" />
              <span>
                Password {adminLabel} ({engineLabel})
              </span>
            </h3>
            <span
              className={`text-[11px] font-bold px-2.5 py-0.5 border-2 border-[#09090b] whitespace-nowrap ${
                overview?.has_admin_password
                  ? "bg-[#bbf7d0] text-[#14532d]"
                  : "bg-[#eae6df] text-[#52525b]"
              }`}
            >
              {overview?.has_admin_password ? "Berpassword" : "Tanpa Password"}
            </span>
          </div>

          <p className="text-xs text-[#52525b] font-medium leading-relaxed">
            Perubahan disimpan langsung ke server {engineLabel} dan disinkronkan ke kredensial lokal Envku agar fitur Sinkronisasi, Backup, dan Auto-Login phpMyAdmin tetap berjalan otomatis.
          </p>

          <div className="flex items-center gap-2.5">
            <div className="relative flex-1 min-w-0">
              <input
                type={showAdminPw ? "text" : "password"}
                aria-label={`Password baru untuk ${adminLabel}`}
                placeholder="Masukkan password baru..."
                value={adminPassword}
                onChange={(e) => setAdminPassword(e.target.value)}
                className="w-full bg-[#fffefb] border-2 border-[#09090b] pl-3.5 pr-10 py-2 text-xs font-mono font-bold text-[#09090b]"
              />
              <button
                type="button"
                onClick={() => setShowAdminPw((v) => !v)}
                aria-label={showAdminPw ? "Sembunyikan password" : "Tampilkan password"}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[#52525b] hover:text-[#09090b] cursor-pointer"
              >
                {showAdminPw ? (
                  <EyeOff className="w-4 h-4" aria-hidden="true" />
                ) : (
                  <Eye className="w-4 h-4" aria-hidden="true" />
                )}
              </button>
            </div>
            <button
              type="submit"
              disabled={loading || !overview?.connected}
              className="py-2 px-4 bg-[#fde047] hover:bg-[#fef08a] text-[#09090b] border-2 border-[#09090b] text-xs font-black whitespace-nowrap cursor-pointer disabled:opacity-50 shrink-0 transition-colors"
            >
              Simpan Password
            </button>
            <button
              type="button"
              disabled={loading || !overview?.connected}
              onClick={() => setConfirmAction({ type: "reset-admin-password" })}
              className="py-2 px-3.5 bg-[#ffffff] hover:bg-[#fecaca] text-[#7f1d1d] border-2 border-[#09090b] text-xs font-black whitespace-nowrap cursor-pointer disabled:opacity-50 shrink-0 transition-colors"
              title="Kosongkan password (mode lokal)"
            >
              Reset Kosong
            </button>
          </div>
        </form>
      )}

      {/* THEMED ASSIGN DATABASE USER MODAL */}
      {assignModalDb && (
        <div
          className="fixed inset-0 z-50 bg-[#09090b]/50 flex items-center justify-center p-4"
          onClick={() => !loading && setAssignModalDb(null)}
        >
          <form
            role="dialog"
            aria-modal="true"
            aria-labelledby="assign-user-title"
            onClick={(e) => e.stopPropagation()}
            onSubmit={handleAssignUserSubmit}
            className="bg-[#ffffff] border-3 border-[#09090b] shadow-[6px_6px_0px_0px_#09090b] max-w-md w-full p-5 space-y-4"
          >
            <div className="flex items-start justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <div className="p-2 bg-[#fde047] border-2 border-[#09090b] text-[#09090b] shrink-0">
                  <UserPlus className="w-5 h-5" aria-hidden="true" />
                </div>
                <div>
                  <h3 id="assign-user-title" className="text-base font-black text-[#09090b]">
                    Atur User Database
                  </h3>
                  <p className="text-[11px] font-mono font-bold text-[#52525b]">
                    {assignModalDb.name}
                  </p>
                </div>
              </div>
              <button
                type="button"
                disabled={loading}
                onClick={() => setAssignModalDb(null)}
                aria-label="Tutup dialog atur user"
                className="p-1 bg-[#eae6df] hover:bg-[#fde047] border-2 border-[#09090b] cursor-pointer disabled:opacity-50 transition-colors"
              >
                <X className="w-4 h-4 text-[#09090b]" aria-hidden="true" />
              </button>
            </div>

            <p className="text-xs text-[#52525b] font-medium leading-relaxed">
              Buat atau perbarui 1 user khusus untuk database ini agar tombol <strong>phpMyAdmin</strong> masuk menggunakan user tersebut (bukan <code>root</code>).
            </p>

            <div className="space-y-3">
              <div className="space-y-1">
                <label className="text-[11px] font-black text-[#09090b] block">
                  Username Khusus
                </label>
                <input
                  type="text"
                  aria-label="Username khusus database"
                  value={assignUsername}
                  onChange={(e) => setAssignUsername(e.target.value)}
                  className="w-full bg-[#fffefb] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b]"
                  required
                />
              </div>

              <div className="space-y-1">
                <label className="text-[11px] font-black text-[#09090b] block">
                  Password
                </label>
                <div className="flex gap-2">
                  <div className="relative flex-1 min-w-0">
                    <input
                      type={assignShowPw ? "text" : "password"}
                      aria-label="Password user khusus database"
                      value={assignPassword}
                      onChange={(e) => setAssignPassword(e.target.value)}
                      className="w-full bg-[#fffefb] border-2 border-[#09090b] pl-3 pr-9 py-2 text-xs font-mono font-bold text-[#09090b]"
                      required
                    />
                    <button
                      type="button"
                      onClick={() => setAssignShowPw((v) => !v)}
                      aria-label={assignShowPw ? "Sembunyikan password" : "Tampilkan password"}
                      className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[#52525b] hover:text-[#09090b] cursor-pointer"
                    >
                      {assignShowPw ? (
                        <EyeOff className="w-4 h-4" aria-hidden="true" />
                      ) : (
                        <Eye className="w-4 h-4" aria-hidden="true" />
                      )}
                    </button>
                  </div>
                  <button
                    type="button"
                    onClick={() => setAssignPassword(makeRandomPassword(16))}
                    className="py-2 px-3 bg-[#eae6df] hover:bg-[#fde047] text-[#09090b] border-2 border-[#09090b] text-xs font-black whitespace-nowrap cursor-pointer transition-colors"
                  >
                    Acak
                  </button>
                </div>
              </div>

              <label className="flex items-center gap-2 text-xs font-semibold text-[#18181b] cursor-pointer pt-1">
                <input
                  type="checkbox"
                  checked={assignOpenPma}
                  onChange={(e) => setAssignOpenPma(e.target.checked)}
                  className="w-4 h-4 border-2 border-[#09090b] cursor-pointer"
                />
                <span>Langsung buka di phpMyAdmin setelah disimpan</span>
              </label>
            </div>

            <div className="flex items-center justify-end gap-2 pt-1">
              <button
                type="button"
                disabled={loading}
                onClick={() => setAssignModalDb(null)}
                className="py-2 px-4 bg-[#ffffff] hover:bg-[#eae6df] text-[#09090b] border-2 border-[#09090b] text-xs font-black whitespace-nowrap cursor-pointer disabled:opacity-50 transition-colors"
              >
                Batal
              </button>
              <button
                type="submit"
                disabled={loading}
                className="py-2 px-4 bg-[#fde047] hover:bg-[#fef08a] text-[#09090b] border-2 border-[#09090b] shadow-[2px_2px_0px_0px_#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap cursor-pointer disabled:opacity-50 transition-colors"
              >
                {loading && <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" aria-hidden="true" />}
                <span>{loading ? "Menyimpan..." : "Simpan User"}</span>
              </button>
            </div>
          </form>
        </div>
      )}

      {/* THEMED RENAME DATABASE MODAL */}
      {renameDbTarget && (
        <div
          className="fixed inset-0 z-50 bg-[#09090b]/50 flex items-center justify-center p-4"
          onClick={() => !loading && setRenameDbTarget(null)}
        >
          <form
            role="dialog"
            aria-modal="true"
            aria-labelledby="rename-db-title"
            onClick={(e) => e.stopPropagation()}
            onSubmit={handleRenameDbSubmit}
            className="bg-[#ffffff] border-3 border-[#09090b] shadow-[6px_6px_0px_0px_#09090b] max-w-md w-full p-5 space-y-4"
          >
            <div className="flex items-start justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <div className="p-2 bg-[#fde047] border-2 border-[#09090b] text-[#09090b] shrink-0">
                  <Pencil className="w-5 h-5" aria-hidden="true" />
                </div>
                <div>
                  <h3 id="rename-db-title" className="text-base font-black text-[#09090b]">
                    Ubah Nama Database
                  </h3>
                  <p className="text-[11px] font-mono font-bold text-[#52525b]">
                    Saat ini: {renameDbTarget}
                  </p>
                </div>
              </div>
              <button
                type="button"
                disabled={loading}
                onClick={() => setRenameDbTarget(null)}
                aria-label="Tutup dialog ubah nama database"
                className="p-1 bg-[#eae6df] hover:bg-[#fde047] border-2 border-[#09090b] cursor-pointer disabled:opacity-50 transition-colors"
              >
                <X className="w-4 h-4 text-[#09090b]" aria-hidden="true" />
              </button>
            </div>

            <div className="space-y-1.5">
              <label className="text-[11px] font-black text-[#09090b] block">
                Nama Database Baru
              </label>
              <input
                type="text"
                aria-label="Nama database baru"
                value={renameDbValue}
                onChange={(e) => setRenameDbValue(e.target.value)}
                className="w-full bg-[#fffefb] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b]"
                required
              />
              {engine === "mysql" && (
                <p className="text-[11px] text-[#52525b] font-medium leading-relaxed">
                  Envku menyalin seluruh tabel &amp; data ke database baru terlebih dahulu sebelum menghapus database lama.
                </p>
              )}
            </div>

            <div className="flex items-center justify-end gap-2 pt-1">
              <button
                type="button"
                disabled={loading}
                onClick={() => setRenameDbTarget(null)}
                className="py-2 px-4 bg-[#ffffff] hover:bg-[#eae6df] text-[#09090b] border-2 border-[#09090b] text-xs font-black whitespace-nowrap cursor-pointer disabled:opacity-50 transition-colors"
              >
                Batal
              </button>
              <button
                type="submit"
                disabled={loading}
                className="py-2 px-4 bg-[#fde047] hover:bg-[#fef08a] text-[#09090b] border-2 border-[#09090b] shadow-[2px_2px_0px_0px_#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap cursor-pointer disabled:opacity-50 transition-colors"
              >
                {loading && <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" aria-hidden="true" />}
                <span>{loading ? "Memproses..." : "Simpan Nama"}</span>
              </button>
            </div>
          </form>
        </div>
      )}

      {/* THEMED EDIT USER / CHANGE PASSWORD MODAL */}
      {editUserTarget && (
        <div
          className="fixed inset-0 z-50 bg-[#09090b]/50 flex items-center justify-center p-4"
          onClick={() => !loading && setEditUserTarget(null)}
        >
          <form
            role="dialog"
            aria-modal="true"
            aria-labelledby="edit-user-title"
            onClick={(e) => e.stopPropagation()}
            onSubmit={handleEditUserSubmit}
            className="bg-[#ffffff] border-3 border-[#09090b] shadow-[6px_6px_0px_0px_#09090b] max-w-md w-full p-5 space-y-4"
          >
            <div className="flex items-start justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <div className="p-2 bg-[#fde047] border-2 border-[#09090b] text-[#09090b] shrink-0">
                  <KeyRound className="w-5 h-5" aria-hidden="true" />
                </div>
                <div>
                  <h3 id="edit-user-title" className="text-base font-black text-[#09090b]">
                    Edit User &amp; Password
                  </h3>
                  <p className="text-[11px] font-mono font-bold text-[#52525b]">
                    {editUserTarget.username}
                  </p>
                </div>
              </div>
              <button
                type="button"
                disabled={loading}
                onClick={() => setEditUserTarget(null)}
                aria-label="Tutup dialog edit user"
                className="p-1 bg-[#eae6df] hover:bg-[#fde047] border-2 border-[#09090b] cursor-pointer disabled:opacity-50 transition-colors"
              >
                <X className="w-4 h-4 text-[#09090b]" aria-hidden="true" />
              </button>
            </div>

            <div className="space-y-3">
              <div className="space-y-1">
                <label className="text-[11px] font-black text-[#09090b] block">
                  Username
                </label>
                <input
                  type="text"
                  aria-label="Username baru"
                  value={editUserName}
                  onChange={(e) => setEditUserName(e.target.value)}
                  className="w-full bg-[#fffefb] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b]"
                  required
                />
              </div>

              <div className="space-y-1">
                <label className="text-[11px] font-black text-[#09090b] block">
                  Password Baru {editUserTarget.has_saved_password && <span className="font-normal text-[#52525b]">(kosongkan bila tidak diganti)</span>}
                </label>
                <div className="flex gap-2">
                  <div className="relative flex-1 min-w-0">
                    <input
                      type={editUserShowPw ? "text" : "password"}
                      aria-label="Password baru user database"
                      placeholder="Masukkan password baru..."
                      value={editUserPassword}
                      onChange={(e) => setEditUserPassword(e.target.value)}
                      className="w-full bg-[#fffefb] border-2 border-[#09090b] pl-3 pr-9 py-2 text-xs font-mono font-bold text-[#09090b]"
                    />
                    <button
                      type="button"
                      onClick={() => setEditUserShowPw((v) => !v)}
                      aria-label={editUserShowPw ? "Sembunyikan password" : "Tampilkan password"}
                      className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[#52525b] hover:text-[#09090b] cursor-pointer"
                    >
                      {editUserShowPw ? (
                        <EyeOff className="w-4 h-4" aria-hidden="true" />
                      ) : (
                        <Eye className="w-4 h-4" aria-hidden="true" />
                      )}
                    </button>
                  </div>
                  <button
                    type="button"
                    onClick={() => setEditUserPassword(makeRandomPassword(16))}
                    className="py-2 px-3 bg-[#eae6df] hover:bg-[#fde047] text-[#09090b] border-2 border-[#09090b] text-xs font-black whitespace-nowrap cursor-pointer transition-colors"
                  >
                    Acak
                  </button>
                </div>
              </div>

              {engine === "mysql" && (
                <div className="space-y-1">
                  <label className="text-[11px] font-black text-[#09090b] block">
                    Hak Akses Database
                  </label>
                  <select
                    aria-label="Hak akses database user"
                    value={editUserDb}
                    onChange={(e) => setEditUserDb(e.target.value)}
                    className="w-full bg-[#fffefb] border-2 border-[#09090b] px-3 py-2 text-xs font-mono font-bold text-[#09090b] cursor-pointer"
                  >
                    <option value="*">Semua Database (*)</option>
                    {userDatabases.map((d) => (
                      <option key={d.name} value={d.name}>
                        {d.name}
                      </option>
                    ))}
                  </select>
                </div>
              )}
            </div>

            <div className="flex items-center justify-end gap-2 pt-1">
              <button
                type="button"
                disabled={loading}
                onClick={() => setEditUserTarget(null)}
                className="py-2 px-4 bg-[#ffffff] hover:bg-[#eae6df] text-[#09090b] border-2 border-[#09090b] text-xs font-black whitespace-nowrap cursor-pointer disabled:opacity-50 transition-colors"
              >
                Batal
              </button>
              <button
                type="submit"
                disabled={loading}
                className="py-2 px-4 bg-[#fde047] hover:bg-[#fef08a] text-[#09090b] border-2 border-[#09090b] shadow-[2px_2px_0px_0px_#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap cursor-pointer disabled:opacity-50 transition-colors"
              >
                {loading && <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" aria-hidden="true" />}
                <span>{loading ? "Menyimpan..." : "Simpan Perubahan"}</span>
              </button>
            </div>
          </form>
        </div>
      )}

      {/* THEMED CONFIRMATION MODAL */}
      {confirmAction && (
        <div
          className="fixed inset-0 z-50 bg-[#09090b]/50 flex items-center justify-center p-4"
          onClick={() => !loading && setConfirmAction(null)}
        >
          <div
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="db-confirm-title"
            onClick={(e) => e.stopPropagation()}
            className="bg-[#ffffff] border-3 border-[#09090b] shadow-[6px_6px_0px_0px_#09090b] max-w-md w-full p-5 space-y-4"
          >
            <div className="flex items-start justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <div className="p-2 bg-[#fecaca] border-2 border-[#09090b] text-[#7f1d1d] shrink-0">
                  <AlertTriangle className="w-5 h-5" aria-hidden="true" />
                </div>
                <h3 id="db-confirm-title" className="text-base font-black text-[#09090b]">
                  {confirmAction.type === "database"
                    ? "Hapus Database?"
                    : confirmAction.type === "user"
                      ? "Hapus User Database?"
                      : `Kosongkan Password ${adminLabel}?`}
                </h3>
              </div>
              <button
                type="button"
                disabled={loading}
                onClick={() => setConfirmAction(null)}
                aria-label="Tutup dialog konfirmasi"
                className="p-1 bg-[#eae6df] hover:bg-[#fde047] border-2 border-[#09090b] cursor-pointer disabled:opacity-50 transition-colors"
              >
                <X className="w-4 h-4 text-[#09090b]" aria-hidden="true" />
              </button>
            </div>

            <div className="space-y-2 text-xs text-[#18181b]">
              <p className="font-medium leading-relaxed">
                {confirmAction.type === "database"
                  ? "Database berikut akan dihapus permanen beserta seluruh tabel dan datanya:"
                  : confirmAction.type === "user"
                    ? "Akun user database berikut akan dihapus dari semua host (localhost, 127.0.0.1, %):"
                    : `Password untuk akun administrator '${adminLabel}' di ${engineLabel} akan dikosongkan untuk mode lokal.`}
              </p>
              {confirmAction.type !== "reset-admin-password" && (
                <div className="px-3 py-2 bg-[#fef2f2] border-2 border-[#09090b] font-mono font-black text-[#7f1d1d] break-all">
                  {confirmAction.type === "database"
                    ? confirmAction.name
                    : confirmAction.username}
                </div>
              )}
              <p className="text-[11px] text-[#52525b] font-semibold">
                Tindakan ini tidak dapat dibatalkan.
              </p>
            </div>

            <div className="flex items-center justify-end gap-2 pt-1">
              <button
                type="button"
                disabled={loading}
                onClick={() => setConfirmAction(null)}
                className="py-2 px-4 bg-[#ffffff] hover:bg-[#eae6df] text-[#09090b] border-2 border-[#09090b] text-xs font-black whitespace-nowrap cursor-pointer disabled:opacity-50 transition-colors"
              >
                Batal
              </button>
              <button
                type="button"
                disabled={loading}
                onClick={handleExecuteConfirm}
                className="py-2 px-4 bg-[#fecaca] hover:bg-[#fca5a5] text-[#7f1d1d] border-2 border-[#09090b] shadow-[2px_2px_0px_0px_#09090b] text-xs font-black inline-flex items-center gap-1.5 whitespace-nowrap cursor-pointer disabled:opacity-50 transition-colors"
              >
                {loading ? (
                  <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" aria-hidden="true" />
                ) : (
                  <Trash2 className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
                )}
                <span>
                  {loading
                    ? "Memproses..."
                    : confirmAction.type === "reset-admin-password"
                      ? "Ya, Kosongkan"
                      : "Hapus Permanen"}
                </span>
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
