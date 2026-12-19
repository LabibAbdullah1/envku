use crate::config::get_server_dir_path;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct DbCredentials {
    #[serde(default)]
    mysql_root_password: String,
    #[serde(default)]
    pgsql_postgres_password: String,
    #[serde(default)]
    mysql_users: HashMap<String, String>,
    #[serde(default)]
    pgsql_users: HashMap<String, String>,
    #[serde(default)]
    mysql_db_users: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbInfo {
    pub name: String,
    pub size_mb: String,
    pub table_count: u64,
    pub is_system: bool,
    pub assigned_user: Option<String>,
    pub has_user_sso: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbUserInfo {
    pub username: String,
    pub host: String,
    pub has_saved_password: bool,
    pub is_admin: bool,
    pub assigned_db: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbOverview {
    pub engine: String,
    pub connected: bool,
    pub error: Option<String>,
    pub admin_user: String,
    pub has_admin_password: bool,
    pub databases: Vec<DbInfo>,
    pub users: Vec<DbUserInfo>,
}

fn creds_path() -> PathBuf {
    get_server_dir_path().join("config").join("db_creds.json")
}

fn load_creds() -> DbCredentials {
    let p = creds_path();
    if let Ok(raw) = fs::read_to_string(&p) {
        if let Ok(c) = serde_json::from_str::<DbCredentials>(&raw) {
            return c;
        }
    }
    DbCredentials::default()
}

fn save_creds(creds: &DbCredentials) -> Result<(), String> {
    let p = creds_path();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Gagal membuat folder config: {}", e))?;
    }
    let json = serde_json::to_string_pretty(creds)
        .map_err(|e| format!("Gagal serialisasi kredensial DB: {}", e))?;
    fs::write(&p, json).map_err(|e| format!("Gagal menyimpan kredensial DB: {}", e))
}

fn is_valid_ident(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.chars().next().unwrap().is_ascii_digit()
}

fn escape_sql_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

fn escape_pg_str(s: &str) -> String {
    s.replace('\'', "''")
}

fn default_db_username(db_name: &str) -> String {
    let suffix = "_user";
    let max_prefix = 32 - suffix.len();
    let prefix = if db_name.len() > max_prefix {
        &db_name[..max_prefix]
    } else {
        db_name
    };
    format!("{}{}", prefix, suffix)
}

fn generate_db_password(len: usize) -> String {
    const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    let mut state = nanos ^ (pid.wrapping_mul(0x9e3779b97f4a7c15_u128)) ^ 0xbf58476d1ce4e5b9_u128;
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        state = state
            .wrapping_mul(6364136223846793005_u128)
            .wrapping_add(1442695040888963407_u128);
        let idx = ((state >> 32) as usize) % CHARSET.len();
        out.push(CHARSET[idx] as char);
    }
    out
}

fn provision_mysql_user_for_db(
    clean_user: &str,
    password: &str,
    clean_db: &str,
    creds: &DbCredentials,
) -> Result<(), String> {
    let pw_esc = escape_sql_str(password);
    let scope = if clean_db.is_empty() || clean_db == "*" {
        "*.*".to_string()
    } else {
        format!("`{}`.*", clean_db)
    };

    // Sinkronkan password untuk host '%' jika akun @% sudah ada sebelumnya
    let has_wildcard = run_mysql_query(
        &format!(
            "SELECT COUNT(*) FROM mysql.user WHERE User = '{}' AND Host = '%';",
            escape_sql_str(clean_user)
        ),
        creds,
    )
    .ok()
    .and_then(|c| c.trim().parse::<u64>().ok())
    .unwrap_or(0)
        > 0;

    let wildcard_native = if has_wildcard {
        format!(
            "ALTER USER '{u}'@'%' IDENTIFIED WITH mysql_native_password BY '{p}'; \
             GRANT ALL PRIVILEGES ON {s} TO '{u}'@'%'; ",
            u = clean_user,
            p = pw_esc,
            s = scope
        )
    } else {
        String::new()
    };
    let wildcard_fallback = if has_wildcard {
        format!(
            "ALTER USER '{u}'@'%' IDENTIFIED BY '{p}'; \
             GRANT ALL PRIVILEGES ON {s} TO '{u}'@'%'; ",
            u = clean_user,
            p = pw_esc,
            s = scope
        )
    } else {
        String::new()
    };

    let sql_native = format!(
        "CREATE USER IF NOT EXISTS '{u}'@'localhost' IDENTIFIED WITH mysql_native_password BY '{p}'; \
         ALTER USER '{u}'@'localhost' IDENTIFIED WITH mysql_native_password BY '{p}'; \
         CREATE USER IF NOT EXISTS '{u}'@'127.0.0.1' IDENTIFIED WITH mysql_native_password BY '{p}'; \
         ALTER USER '{u}'@'127.0.0.1' IDENTIFIED WITH mysql_native_password BY '{p}'; \
         GRANT ALL PRIVILEGES ON {s} TO '{u}'@'localhost'; \
         GRANT ALL PRIVILEGES ON {s} TO '{u}'@'127.0.0.1'; \
         {w}FLUSH PRIVILEGES;",
        u = clean_user,
        p = pw_esc,
        s = scope,
        w = wildcard_native
    );
    let sql_fallback = format!(
        "CREATE USER IF NOT EXISTS '{u}'@'localhost' IDENTIFIED BY '{p}'; \
         ALTER USER '{u}'@'localhost' IDENTIFIED BY '{p}'; \
         CREATE USER IF NOT EXISTS '{u}'@'127.0.0.1' IDENTIFIED BY '{p}'; \
         ALTER USER '{u}'@'127.0.0.1' IDENTIFIED BY '{p}'; \
         GRANT ALL PRIVILEGES ON {s} TO '{u}'@'localhost'; \
         GRANT ALL PRIVILEGES ON {s} TO '{u}'@'127.0.0.1'; \
         {w}FLUSH PRIVILEGES;",
        u = clean_user,
        p = pw_esc,
        s = scope,
        w = wildcard_fallback
    );
    if run_mysql_query(&sql_native, creds).is_err() {
        run_mysql_query(&sql_fallback, creds)?;
    }
    Ok(())
}

fn drop_all_mysql_user_hosts(clean_user: &str, creds: &DbCredentials) -> Result<(), String> {
    let hosts_out = run_mysql_query(
        &format!(
            "SELECT Host FROM mysql.user WHERE User = '{}';",
            escape_sql_str(clean_user)
        ),
        creds,
    )
    .unwrap_or_default();

    let mut stmts = Vec::new();
    for h in hosts_out.lines() {
        let h_trim = h.trim();
        if !h_trim.is_empty() {
            stmts.push(format!(
                "DROP USER IF EXISTS '{}'@'{}';",
                escape_sql_str(clean_user),
                escape_sql_str(h_trim)
            ));
        }
    }
    // Pastikan host umum ikut dibersihkan
    for fallback_h in ["localhost", "127.0.0.1", "%"] {
        let s = format!(
            "DROP USER IF EXISTS '{}'@'{}';",
            escape_sql_str(clean_user),
            fallback_h
        );
        if !stmts.contains(&s) {
            stmts.push(s);
        }
    }
    stmts.push("FLUSH PRIVILEGES;".to_string());
    run_mysql_query(&stmts.join(" "), creds)?;
    Ok(())
}

fn cleanup_expired_sso_tokens(temp_dir: &Path) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(entries) = fs::read_dir(temp_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if name.starts_with("pma_sso_") && name.ends_with(".json") {
                    let is_expired = entry
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|mt| mt.duration_since(UNIX_EPOCH).ok())
                        .map(|d| now.saturating_sub(d.as_secs()) > 90)
                        .unwrap_or(true);
                    if is_expired {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }
    }
}

fn find_mysql_bin(name: &str) -> PathBuf {
    let server_dir = get_server_dir_path();
    if cfg!(target_os = "windows") {
        server_dir.join("mysql").join("bin").join(format!("{}.exe", name))
    } else {
        let local = server_dir.join("mysql").join("bin").join(name);
        if local.exists() {
            local
        } else {
            PathBuf::from(format!("/usr/bin/{}", name))
        }
    }
}

fn find_pgsql_bin(name: &str) -> PathBuf {
    let server_dir = get_server_dir_path();
    if cfg!(target_os = "windows") {
        server_dir.join("pgsql").join("bin").join(format!("{}.exe", name))
    } else {
        let local = server_dir.join("pgsql").join("bin").join(name);
        if local.exists() {
            local
        } else {
            PathBuf::from(format!("/usr/bin/{}", name))
        }
    }
}

fn make_cmd(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

fn run_mysql_query(sql: &str, creds: &DbCredentials) -> Result<String, String> {
    let bin = find_mysql_bin("mysql");
    if !bin.exists() {
        return Err("Biner MySQL (mysql) tidak ditemukan. Pastikan MySQL sudah terinstal.".to_string());
    }
    let mut cmd = make_cmd(&bin);
    cmd.args(&["-h", "127.0.0.1", "-P", "3306", "-u", "root", "-N", "-B"]);
    if !creds.mysql_root_password.is_empty() {
        cmd.env("MYSQL_PWD", &creds.mysql_root_password);
    }
    cmd.args(&["-e", sql]);

    let out = cmd
        .output()
        .map_err(|e| format!("Gagal menjalankan MySQL CLI: {}", e))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            "Gagal terhubung ke MySQL server (pastikan service aktif).".to_string()
        } else {
            stderr
        })
    }
}

fn run_pgsql_query(sql: &str, db: &str, creds: &DbCredentials) -> Result<String, String> {
    let bin = find_pgsql_bin("psql");
    if !bin.exists() {
        return Err("Biner PostgreSQL (psql) tidak ditemukan. Pastikan PostgreSQL sudah terinstal.".to_string());
    }
    let mut cmd = make_cmd(&bin);
    cmd.args(&[
        "-h", "127.0.0.1", "-p", "5432", "-U", "postgres", "-d", db, "-t", "-A", "-F", "\t", "-c",
        sql,
    ]);
    if !creds.pgsql_postgres_password.is_empty() {
        cmd.env("PGPASSWORD", &creds.pgsql_postgres_password);
    } else {
        cmd.arg("-w");
    }

    let out = cmd
        .output()
        .map_err(|e| format!("Gagal menjalankan psql CLI: {}", e))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            "Gagal terhubung ke PostgreSQL server (pastikan service aktif).".to_string()
        } else {
            stderr
        })
    }
}

#[tauri::command]
pub async fn db_sync_overview(engine: String) -> Result<DbOverview, String> {
    tokio::task::spawn_blocking(move || {
        let creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            let db_sql = "SELECT s.SCHEMA_NAME, ROUND(COALESCE(SUM(t.DATA_LENGTH + t.INDEX_LENGTH), 0) / 1024 / 1024, 2), COUNT(t.TABLE_NAME) FROM information_schema.SCHEMATA s LEFT JOIN information_schema.TABLES t ON s.SCHEMA_NAME = t.TABLE_SCHEMA GROUP BY s.SCHEMA_NAME ORDER BY s.SCHEMA_NAME;";
            let sys_dbs = ["information_schema", "mysql", "performance_schema", "sys"];

            let mut databases = Vec::new();
            let mut users = Vec::new();

            match run_mysql_query(db_sql, &creds) {
                Ok(out) => {
                    // Auto-detect existing per-database user mappings from mysql.db
                    let mut detected_db_users: HashMap<String, String> = HashMap::new();
                    let map_sql = "SELECT DISTINCT Db, User FROM mysql.db WHERE User <> 'root' AND User NOT IN ('mysql.infoschema','mysql.session','mysql.sys') ORDER BY Db, User;";
                    if let Ok(m_out) = run_mysql_query(map_sql, &creds) {
                        for line in m_out.lines() {
                            let cols: Vec<&str> = line.split('\t').collect();
                            if cols.len() >= 2 {
                                let db_n = cols[0].trim().replace("\\_", "_");
                                let usr = cols[1].trim().to_string();
                                detected_db_users.entry(db_n).or_insert(usr);
                            }
                        }
                    }

                    for line in out.lines() {
                        let cols: Vec<&str> = line.split('\t').collect();
                        if cols.len() >= 3 {
                            let name = cols[0].trim().to_string();
                            let size_mb = cols[1].trim().to_string();
                            let table_count = cols[2].trim().parse::<u64>().unwrap_or(0);
                            let is_system = sys_dbs.contains(&name.as_str());
                            let assigned_user = if is_system {
                                None
                            } else {
                                creds
                                    .mysql_db_users
                                    .get(&name)
                                    .cloned()
                                    .or_else(|| detected_db_users.get(&name).cloned())
                            };
                            let has_user_sso = assigned_user
                                .as_ref()
                                .map(|u| creds.mysql_users.contains_key(u))
                                .unwrap_or(false);
                            databases.push(DbInfo {
                                name,
                                size_mb,
                                table_count,
                                is_system,
                                assigned_user,
                                has_user_sso,
                            });
                        }
                    }

                    // Satu baris bersih per username (deduplikasi @localhost, @127.0.0.1, @%)
                    let mut user_to_db: HashMap<String, String> = HashMap::new();
                    for (db_n, usr) in &creds.mysql_db_users {
                        user_to_db.entry(usr.clone()).or_insert_with(|| db_n.clone());
                    }
                    for (db_n, usr) in &detected_db_users {
                        user_to_db.entry(usr.clone()).or_insert_with(|| db_n.clone());
                    }

                    let user_sql = "SELECT DISTINCT User FROM mysql.user WHERE User NOT IN ('mysql.infoschema','mysql.session','mysql.sys') ORDER BY User;";
                    if let Ok(u_out) = run_mysql_query(user_sql, &creds) {
                        for line in u_out.lines() {
                            let username = line.trim().to_string();
                            if username.is_empty() {
                                continue;
                            }
                            let is_admin = username == "root";
                            let has_saved_password =
                                is_admin || creds.mysql_users.contains_key(&username);
                            let assigned_db = if is_admin {
                                None
                            } else {
                                user_to_db.get(&username).cloned()
                            };
                            users.push(DbUserInfo {
                                username,
                                host: String::new(),
                                has_saved_password,
                                is_admin,
                                assigned_db,
                            });
                        }
                    }

                    Ok(DbOverview {
                        engine: "mysql".to_string(),
                        connected: true,
                        error: None,
                        admin_user: "root".to_string(),
                        has_admin_password: !creds.mysql_root_password.is_empty(),
                        databases,
                        users,
                    })
                }
                Err(e) => Ok(DbOverview {
                    engine: "mysql".to_string(),
                    connected: false,
                    error: Some(e),
                    admin_user: "root".to_string(),
                    has_admin_password: !creds.mysql_root_password.is_empty(),
                    databases,
                    users,
                }),
            }
        } else if eng == "pgsql" || eng == "postgresql" {
            let db_sql = "SELECT d.datname, ROUND(pg_database_size(d.datname)::numeric / 1024 / 1024, 2) FROM pg_database d WHERE d.datistemplate = false ORDER BY d.datname;";
            let mut databases = Vec::new();
            let mut users = Vec::new();

            match run_pgsql_query(db_sql, "postgres", &creds) {
                Ok(out) => {
                    for line in out.lines() {
                        let cols: Vec<&str> = line.split('\t').collect();
                        if cols.len() >= 2 {
                            let name = cols[0].trim().to_string();
                            let size_mb = cols[1].trim().to_string();
                            let is_system = name == "postgres";
                            let table_count = run_pgsql_query(
                                "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = 'public';",
                                &name,
                                &creds,
                            )
                            .ok()
                            .and_then(|c| c.trim().parse::<u64>().ok())
                            .unwrap_or(0);
                            databases.push(DbInfo {
                                name,
                                size_mb,
                                table_count,
                                is_system,
                                assigned_user: None,
                                has_user_sso: false,
                            });
                        }
                    }

                    let user_sql = "SELECT rolname, rolsuper FROM pg_roles WHERE rolcanlogin = true ORDER BY rolname;";
                    if let Ok(u_out) = run_pgsql_query(user_sql, "postgres", &creds) {
                        for line in u_out.lines() {
                            let cols: Vec<&str> = line.split('\t').collect();
                            if cols.len() >= 2 {
                                let username = cols[0].trim().to_string();
                                let is_admin = username == "postgres" || cols[1].trim() == "t";
                                let has_saved_password =
                                    username == "postgres" || creds.pgsql_users.contains_key(&username);
                                users.push(DbUserInfo {
                                    username,
                                    host: String::new(),
                                    has_saved_password,
                                    is_admin,
                                    assigned_db: None,
                                });
                            }
                        }
                    }

                    Ok(DbOverview {
                        engine: "pgsql".to_string(),
                        connected: true,
                        error: None,
                        admin_user: "postgres".to_string(),
                        has_admin_password: !creds.pgsql_postgres_password.is_empty(),
                        databases,
                        users,
                    })
                }
                Err(e) => Ok(DbOverview {
                    engine: "pgsql".to_string(),
                    connected: false,
                    error: Some(e),
                    admin_user: "postgres".to_string(),
                    has_admin_password: !creds.pgsql_postgres_password.is_empty(),
                    databases,
                    users,
                }),
            }
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal sinkronisasi database: {}", e))?
}

#[tauri::command]
pub async fn db_create_database(
    engine: String,
    name: String,
    charset: Option<String>,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let clean = name.trim().to_string();
        if !is_valid_ident(&clean) {
            return Err("Nama database hanya boleh huruf, angka, dan underscore (tidak diawali angka).".to_string());
        }
        let mut creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            let cs = charset.unwrap_or_else(|| "utf8mb4".to_string());
            let collation = if cs == "utf8mb4" { "utf8mb4_unicode_ci" } else { "utf8_general_ci" };
            let sql = format!(
                "CREATE DATABASE `{}` CHARACTER SET {} COLLATE {};",
                clean, cs, collation
            );
            run_mysql_query(&sql, &creds)?;

            // Otomatis buatkan 1 user khusus untuk database baru ini (1 DB = 1 User)
            let db_user = default_db_username(&clean);
            let db_pw = generate_db_password(16);
            provision_mysql_user_for_db(&db_user, &db_pw, &clean, &creds)?;
            creds.mysql_users.insert(db_user.clone(), db_pw);
            creds.mysql_db_users.insert(clean.clone(), db_user.clone());
            let _ = save_creds(&creds);

            Ok(format!(
                "Database MySQL '{}' & user '{}' berhasil dibuat.",
                clean, db_user
            ))
        } else if eng == "pgsql" || eng == "postgresql" {
            let sql = format!("CREATE DATABASE \"{}\" ENCODING 'UTF8';", clean);
            run_pgsql_query(&sql, "postgres", &creds)?;
            Ok(format!("Database PostgreSQL '{}' berhasil dibuat.", clean))
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal membuat database: {}", e))?
}

#[tauri::command]
pub async fn db_drop_database(engine: String, name: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let clean = name.trim().to_string();
        if !is_valid_ident(&clean) {
            return Err("Nama database tidak valid.".to_string());
        }
        let protected = [
            "information_schema",
            "mysql",
            "performance_schema",
            "sys",
            "postgres",
            "template0",
            "template1",
        ];
        if protected.contains(&clean.as_str()) {
            return Err(format!("Database sistem '{}' tidak boleh dihapus.", clean));
        }

        let mut creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            run_mysql_query(&format!("DROP DATABASE `{}`;", clean), &creds)?;
            // Bersihkan user khusus eksklusif yang hanya terikat ke database ini (cegah orphan user)
            if let Some(mapped_user) = creds.mysql_db_users.remove(&clean) {
                let still_used_elsewhere = creds
                    .mysql_db_users
                    .values()
                    .any(|u| u == &mapped_user);
                if !still_used_elsewhere && mapped_user != "root" {
                    let _ = drop_all_mysql_user_hosts(&mapped_user, &creds);
                    creds.mysql_users.remove(&mapped_user);
                }
                let _ = save_creds(&creds);
            }
            Ok(format!("Database MySQL '{}' berhasil dihapus.", clean))
        } else if eng == "pgsql" || eng == "postgresql" {
            let _ = run_pgsql_query(
                &format!(
                    "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{}' AND pid <> pg_backend_pid();",
                    clean
                ),
                "postgres",
                &creds,
            );
            run_pgsql_query(&format!("DROP DATABASE \"{}\";", clean), "postgres", &creds)?;
            Ok(format!("Database PostgreSQL '{}' berhasil dihapus.", clean))
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal menghapus database: {}", e))?
}

#[tauri::command]
pub async fn db_create_user(
    engine: String,
    username: String,
    password: String,
    target_db: Option<String>,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let clean_user = username.trim().to_string();
        if !is_valid_ident(&clean_user) {
            return Err("Username hanya boleh huruf, angka, dan underscore (tidak diawali angka).".to_string());
        }
        let mut creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            if password.is_empty() {
                return Err("Password user database wajib diisi agar Auto-Login phpMyAdmin berfungsi.".to_string());
            }
            let db_target = target_db
                .as_deref()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && *s != "*");
            if let Some(db) = db_target {
                if !is_valid_ident(db) {
                    return Err("Nama database target tidak valid.".to_string());
                }
                provision_mysql_user_for_db(&clean_user, &password, db, &creds)?;
                creds.mysql_db_users.insert(db.to_string(), clean_user.clone());
            } else {
                provision_mysql_user_for_db(&clean_user, &password, "*", &creds)?;
            }
            creds.mysql_users.insert(clean_user.clone(), password);
            let _ = save_creds(&creds);
            Ok(format!("User MySQL '{}' berhasil dibuat & disimpan untuk Auto-Login phpMyAdmin.", clean_user))
        } else if eng == "pgsql" || eng == "postgresql" {
            let pw_esc = escape_pg_str(&password);
            let sql = format!(
                "DO $$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '{u}') THEN CREATE ROLE \"{u}\" WITH LOGIN PASSWORD '{p}'; ELSE ALTER ROLE \"{u}\" WITH LOGIN PASSWORD '{p}'; END IF; END $$;",
                u = clean_user,
                p = pw_esc
            );
            run_pgsql_query(&sql, "postgres", &creds)?;
            if let Some(db) = target_db.as_deref() {
                let db_clean = db.trim();
                if !db_clean.is_empty() && db_clean != "*" && is_valid_ident(db_clean) {
                    let _ = run_pgsql_query(
                        &format!("GRANT ALL PRIVILEGES ON DATABASE \"{}\" TO \"{}\";", db_clean, clean_user),
                        "postgres",
                        &creds,
                    );
                    let _ = run_pgsql_query(
                        &format!("GRANT ALL ON SCHEMA public TO \"{}\";", clean_user),
                        db_clean,
                        &creds,
                    );
                }
            }
            creds.pgsql_users.insert(clean_user.clone(), password);
            let _ = save_creds(&creds);
            Ok(format!("Role/User PostgreSQL '{}' berhasil dibuat.", clean_user))
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal membuat user database: {}", e))?
}

#[tauri::command]
pub async fn db_drop_user(
    engine: String,
    username: String,
    _host: Option<String>,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let clean_user = username.trim().to_string();
        if !is_valid_ident(&clean_user) {
            return Err("Username tidak valid.".to_string());
        }
        if clean_user == "root" || clean_user == "postgres" {
            return Err(format!("User administrator '{}' tidak boleh dihapus.", clean_user));
        }

        let mut creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            // Hapus SEMUA host (localhost, 127.0.0.1, %, dll.) untuk username ini
            drop_all_mysql_user_hosts(&clean_user, &creds)?;
            creds.mysql_users.remove(&clean_user);
            creds.mysql_db_users.retain(|_, v| v != &clean_user);
            let _ = save_creds(&creds);
            Ok(format!("User MySQL '{}' berhasil dihapus dari semua host.", clean_user))
        } else if eng == "pgsql" || eng == "postgresql" {
            run_pgsql_query(&format!("DROP ROLE IF EXISTS \"{}\";", clean_user), "postgres", &creds)?;
            creds.pgsql_users.remove(&clean_user);
            let _ = save_creds(&creds);
            Ok(format!("User PostgreSQL '{}' berhasil dihapus.", clean_user))
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal menghapus user: {}", e))?
}

#[tauri::command]
pub async fn db_assign_database_user(
    engine: String,
    db_name: String,
    username: String,
    password: String,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let clean_db = db_name.trim().to_string();
        let clean_user = username.trim().to_string();
        if !is_valid_ident(&clean_db) {
            return Err("Nama database tidak valid.".to_string());
        }
        if !is_valid_ident(&clean_user) {
            return Err("Username hanya boleh huruf, angka, dan underscore (tidak diawali angka).".to_string());
        }
        if clean_user == "root" || clean_user == "postgres" {
            return Err("Gunakan username khusus database, bukan akun administrator (root/postgres).".to_string());
        }
        if password.is_empty() {
            return Err("Password user database wajib diisi agar Auto-Login phpMyAdmin berfungsi.".to_string());
        }

        let mut creds = load_creds();
        let eng = engine.to_lowercase();
        if eng == "mysql" {
            provision_mysql_user_for_db(&clean_user, &password, &clean_db, &creds)?;
            creds.mysql_users.insert(clean_user.clone(), password);
            creds.mysql_db_users.insert(clean_db.clone(), clean_user.clone());
            let _ = save_creds(&creds);
            Ok(format!(
                "User '{}' berhasil dihubungkan ke database '{}'.",
                clean_user, clean_db
            ))
        } else {
            Err("Pengikatan user otomatis untuk SSO phpMyAdmin hanya berlaku untuk MySQL.".to_string())
        }
    })
    .await
    .map_err(|e| format!("Gagal menghubungkan user database: {}", e))?
}

#[tauri::command]
pub async fn db_update_user(
    engine: String,
    old_username: String,
    new_username: String,
    new_password: String,
    target_db: Option<String>,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let old_u = old_username.trim().to_string();
        let new_u = new_username.trim().to_string();
        if !is_valid_ident(&old_u) || !is_valid_ident(&new_u) {
            return Err("Username hanya boleh huruf, angka, dan underscore (tidak diawali angka).".to_string());
        }
        if old_u == "root" || old_u == "postgres" || new_u == "root" || new_u == "postgres" {
            return Err("Gunakan tab Password Admin untuk mengubah akun administrator.".to_string());
        }

        let mut creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            let effective_pw = if !new_password.is_empty() {
                new_password.clone()
            } else if let Some(saved) = creds.mysql_users.get(&old_u) {
                saved.clone()
            } else {
                return Err("Password baru wajib diisi untuk user ini.".to_string());
            };

            let db_target = target_db
                .as_deref()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && *s != "*");
            if let Some(db) = db_target {
                if !is_valid_ident(db) {
                    return Err("Nama database target tidak valid.".to_string());
                }
            }

            // Jika username berubah, hapus user lama dari semua host setelah user baru dibuat
            provision_mysql_user_for_db(
                &new_u,
                &effective_pw,
                db_target.unwrap_or("*"),
                &creds,
            )?;
            if old_u != new_u {
                let _ = drop_all_mysql_user_hosts(&old_u, &creds);
                creds.mysql_users.remove(&old_u);
            }
            creds.mysql_users.insert(new_u.clone(), effective_pw);

            // Perbarui mapping database -> user
            creds.mysql_db_users.retain(|_, v| v != &old_u && v != &new_u);
            if let Some(db) = db_target {
                creds.mysql_db_users.insert(db.to_string(), new_u.clone());
            }
            let _ = save_creds(&creds);

            Ok(if old_u != new_u {
                format!("User MySQL '{}' berhasil diperbarui menjadi '{}'.", old_u, new_u)
            } else {
                format!("User MySQL '{}' berhasil diperbarui.", new_u)
            })
        } else if eng == "pgsql" || eng == "postgresql" {
            if old_u != new_u {
                run_pgsql_query(
                    &format!("ALTER ROLE \"{}\" RENAME TO \"{}\";", old_u, new_u),
                    "postgres",
                    &creds,
                )?;
                if let Some(pw) = creds.pgsql_users.remove(&old_u) {
                    creds.pgsql_users.insert(new_u.clone(), pw);
                }
            }
            if !new_password.is_empty() {
                run_pgsql_query(
                    &format!(
                        "ALTER ROLE \"{}\" WITH LOGIN PASSWORD '{}';",
                        new_u,
                        escape_pg_str(&new_password)
                    ),
                    "postgres",
                    &creds,
                )?;
                creds.pgsql_users.insert(new_u.clone(), new_password);
            }
            let _ = save_creds(&creds);
            Ok(format!("User PostgreSQL '{}' berhasil diperbarui.", new_u))
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal memperbarui user database: {}", e))?
}

#[tauri::command]
pub async fn db_rename_database(
    engine: String,
    old_name: String,
    new_name: String,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let old_db = old_name.trim().to_string();
        let new_db = new_name.trim().to_string();
        if !is_valid_ident(&old_db) || !is_valid_ident(&new_db) {
            return Err("Nama database hanya boleh huruf, angka, dan underscore (tidak diawali angka).".to_string());
        }
        if old_db == new_db {
            return Ok("Tidak ada perubahan nama database.".to_string());
        }
        let protected = [
            "information_schema",
            "mysql",
            "performance_schema",
            "sys",
            "postgres",
            "template0",
            "template1",
        ];
        if protected.contains(&old_db.as_str()) {
            return Err("Database sistem tidak boleh diubah namanya.".to_string());
        }

        let mut creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            let dump_bin = find_mysql_bin("mysqldump");
            let mysql_bin = find_mysql_bin("mysql");
            if !dump_bin.exists() || !mysql_bin.exists() {
                return Err("Biner mysqldump/mysql tidak ditemukan.".to_string());
            }

            // 1. Buat database baru terlebih dahulu
            run_mysql_query(
                &format!(
                    "CREATE DATABASE `{}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;",
                    new_db
                ),
                &creds,
            )?;

            // 2. Salin struktur & data via dump ke file sementara agar aman (DB lama tidak dihapus jika gagal)
            let temp_sql = get_server_dir_path()
                .join("temp")
                .join(format!("rename_{}_{}.sql", old_db, std::process::id()));
            let _ = fs::create_dir_all(temp_sql.parent().unwrap_or(Path::new(".")));

            let mut dump_cmd = make_cmd(&dump_bin);
            dump_cmd.args(&[
                "-h", "127.0.0.1", "-P", "3306", "-u", "root", "--routines", "--triggers", &old_db,
            ]);
            if !creds.mysql_root_password.is_empty() {
                dump_cmd.env("MYSQL_PWD", &creds.mysql_root_password);
            }
            let dump_out = dump_cmd
                .output()
                .map_err(|e| format!("Gagal dump database lama: {}", e))?;
            if !dump_out.status.success() {
                let _ = run_mysql_query(&format!("DROP DATABASE IF EXISTS `{}`;", new_db), &creds);
                return Err(format!(
                    "Gagal menyalin data database: {}",
                    String::from_utf8_lossy(&dump_out.stderr).trim()
                ));
            }
            fs::write(&temp_sql, &dump_out.stdout)
                .map_err(|e| format!("Gagal menulis file sementara: {}", e))?;

            let f = fs::File::open(&temp_sql)
                .map_err(|e| format!("Gagal membaca file sementara: {}", e))?;
            let mut imp_cmd = make_cmd(&mysql_bin);
            imp_cmd
                .args(&["-h", "127.0.0.1", "-P", "3306", "-u", "root", &new_db])
                .stdin(Stdio::from(f));
            if !creds.mysql_root_password.is_empty() {
                imp_cmd.env("MYSQL_PWD", &creds.mysql_root_password);
            }
            let imp_out = imp_cmd
                .output()
                .map_err(|e| format!("Gagal import ke database baru: {}", e))?;
            let _ = fs::remove_file(&temp_sql);

            if !imp_out.status.success() {
                let _ = run_mysql_query(&format!("DROP DATABASE IF EXISTS `{}`;", new_db), &creds);
                return Err(format!(
                    "Gagal mengimpor ke database baru: {}",
                    String::from_utf8_lossy(&imp_out.stderr).trim()
                ));
            }

            // 3. Pindahkan hak akses user yang terikat ke DB lama -> DB baru
            if let Some(mapped_user) = creds.mysql_db_users.remove(&old_db) {
                if let Some(pw) = creds.mysql_users.get(&mapped_user).cloned() {
                    let _ = provision_mysql_user_for_db(&mapped_user, &pw, &new_db, &creds);
                }
                creds.mysql_db_users.insert(new_db.clone(), mapped_user);
                let _ = save_creds(&creds);
            }

            // 4. Hapus DB lama setelah salinan 100% sukses
            run_mysql_query(&format!("DROP DATABASE `{}`;", old_db), &creds)?;
            Ok(format!("Database MySQL '{}' berhasil diubah namanya menjadi '{}'.", old_db, new_db))
        } else if eng == "pgsql" || eng == "postgresql" {
            let _ = run_pgsql_query(
                &format!(
                    "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '{}' AND pid <> pg_backend_pid();",
                    old_db
                ),
                "postgres",
                &creds,
            );
            run_pgsql_query(
                &format!("ALTER DATABASE \"{}\" RENAME TO \"{}\";", old_db, new_db),
                "postgres",
                &creds,
            )?;
            Ok(format!("Database PostgreSQL '{}' berhasil diubah namanya menjadi '{}'.", old_db, new_db))
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal mengubah nama database: {}", e))?
}

#[tauri::command]
pub fn db_get_env_snippet(engine: String, db_name: String) -> Result<String, String> {
    let creds = load_creds();
    let clean_db = db_name.trim();
    let eng = engine.to_lowercase();
    if eng == "mysql" {
        let user = creds
            .mysql_db_users
            .get(clean_db)
            .cloned()
            .unwrap_or_else(|| "root".to_string());
        let password = if user == "root" {
            creds.mysql_root_password.clone()
        } else {
            creds.mysql_users.get(&user).cloned().unwrap_or_default()
        };
        Ok(format!(
            "DB_CONNECTION=mysql\nDB_HOST=127.0.0.1\nDB_PORT=3306\nDB_DATABASE={}\nDB_USERNAME={}\nDB_PASSWORD={}",
            clean_db, user, password
        ))
    } else if eng == "pgsql" || eng == "postgresql" {
        Ok(format!(
            "DB_CONNECTION=pgsql\nDB_HOST=127.0.0.1\nDB_PORT=5432\nDB_DATABASE={}\nDB_USERNAME=postgres\nDB_PASSWORD={}",
            clean_db, creds.pgsql_postgres_password
        ))
    } else {
        Err(format!("Engine database '{}' tidak dikenal.", engine))
    }
}

#[tauri::command]
pub async fn db_update_admin_password(engine: String, new_password: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let mut creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            let pw_esc = escape_sql_str(&new_password);
            let sql_native = format!(
                "ALTER USER 'root'@'localhost' IDENTIFIED WITH mysql_native_password BY '{p}'; \
                 CREATE USER IF NOT EXISTS 'root'@'127.0.0.1' IDENTIFIED WITH mysql_native_password BY '{p}'; \
                 ALTER USER 'root'@'127.0.0.1' IDENTIFIED WITH mysql_native_password BY '{p}'; \
                 GRANT ALL PRIVILEGES ON *.* TO 'root'@'127.0.0.1' WITH GRANT OPTION; \
                 FLUSH PRIVILEGES;",
                p = pw_esc
            );
            let sql_fallback = format!(
                "ALTER USER 'root'@'localhost' IDENTIFIED BY '{p}'; \
                 CREATE USER IF NOT EXISTS 'root'@'127.0.0.1' IDENTIFIED BY '{p}'; \
                 ALTER USER 'root'@'127.0.0.1' IDENTIFIED BY '{p}'; \
                 GRANT ALL PRIVILEGES ON *.* TO 'root'@'127.0.0.1' WITH GRANT OPTION; \
                 FLUSH PRIVILEGES;",
                p = pw_esc
            );
            if run_mysql_query(&sql_native, &creds).is_err() {
                run_mysql_query(&sql_fallback, &creds)?;
            }
            creds.mysql_root_password = new_password.clone();
            save_creds(&creds)?;
            Ok(if new_password.is_empty() {
                "Password root MySQL berhasil dikosongkan.".to_string()
            } else {
                "Password root MySQL berhasil diperbarui & tersimpan di Envku.".to_string()
            })
        } else if eng == "pgsql" || eng == "postgresql" {
            let pw_esc = escape_pg_str(&new_password);
            let sql = if new_password.is_empty() {
                "ALTER USER postgres WITH PASSWORD NULL;".to_string()
            } else {
                format!("ALTER USER postgres WITH PASSWORD '{}';", pw_esc)
            };
            run_pgsql_query(&sql, "postgres", &creds)?;

            // Update pg_hba.conf on Windows
            #[cfg(target_os = "windows")]
            {
                let hba = get_server_dir_path().join("pgsql").join("data").join("pg_hba.conf");
                if hba.exists() {
                    if let Ok(mut content) = fs::read_to_string(&hba) {
                        let target_auth = if new_password.is_empty() { "trust" } else { "scram-sha-256" };
                        let old_auth = if new_password.is_empty() { "scram-sha-256" } else { "trust" };
                        content = content.replace(&format!(" {}", old_auth), &format!(" {}", target_auth));
                        content = content.replace(&format!("\t{}", old_auth), &format!("\t{}", target_auth));
                        let _ = fs::write(&hba, content);
                        let _ = run_pgsql_query("SELECT pg_reload_conf();", "postgres", &creds);
                    }
                }
            }

            creds.pgsql_postgres_password = new_password.clone();
            save_creds(&creds)?;
            Ok(if new_password.is_empty() {
                "Password postgres berhasil dikosongkan (mode trust).".to_string()
            } else {
                "Password postgres berhasil diperbarui & tersimpan di Envku.".to_string()
            })
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal mengubah password admin: {}", e))?
}

#[tauri::command]
pub async fn db_export_sql(
    engine: String,
    db_name: String,
    output_path: String,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let clean_db = db_name.trim().to_string();
        if !is_valid_ident(&clean_db) {
            return Err("Nama database tidak valid.".to_string());
        }
        let creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            let bin = find_mysql_bin("mysqldump");
            if !bin.exists() {
                return Err("Biner mysqldump tidak ditemukan.".to_string());
            }
            let mut cmd = make_cmd(&bin);
            cmd.args(&["-h", "127.0.0.1", "-P", "3306", "-u", "root", &clean_db]);
            if !creds.mysql_root_password.is_empty() {
                cmd.env("MYSQL_PWD", &creds.mysql_root_password);
            }
            let out = cmd.output().map_err(|e| format!("Gagal menjalankan mysqldump: {}", e))?;
            if !out.status.success() {
                return Err(format!("Export gagal: {}", String::from_utf8_lossy(&out.stderr).trim()));
            }
            fs::write(&output_path, &out.stdout)
                .map_err(|e| format!("Gagal menyimpan file SQL: {}", e))?;
            Ok(format!("Database '{}' berhasil diekspor ke {}", clean_db, output_path))
        } else if eng == "pgsql" || eng == "postgresql" {
            let bin = find_pgsql_bin("pg_dump");
            if !bin.exists() {
                return Err("Biner pg_dump tidak ditemukan.".to_string());
            }
            let mut cmd = make_cmd(&bin);
            cmd.args(&[
                "-h", "127.0.0.1", "-p", "5432", "-U", "postgres", "-d", &clean_db, "-f",
                &output_path,
            ]);
            if !creds.pgsql_postgres_password.is_empty() {
                cmd.env("PGPASSWORD", &creds.pgsql_postgres_password);
            } else {
                cmd.arg("-w");
            }
            let out = cmd.output().map_err(|e| format!("Gagal menjalankan pg_dump: {}", e))?;
            if !out.status.success() {
                return Err(format!("Export gagal: {}", String::from_utf8_lossy(&out.stderr).trim()));
            }
            Ok(format!("Database '{}' berhasil diekspor ke {}", clean_db, output_path))
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal mengekspor database: {}", e))?
}

#[tauri::command]
pub async fn db_import_sql(
    engine: String,
    db_name: String,
    sql_path: String,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let clean_db = db_name.trim().to_string();
        if !is_valid_ident(&clean_db) {
            return Err("Nama database tidak valid.".to_string());
        }
        let sql_file = Path::new(&sql_path);
        if !sql_file.exists() {
            return Err("File SQL tidak ditemukan.".to_string());
        }
        let creds = load_creds();
        let eng = engine.to_lowercase();

        if eng == "mysql" {
            let bin = find_mysql_bin("mysql");
            if !bin.exists() {
                return Err("Biner mysql tidak ditemukan.".to_string());
            }
            let f = fs::File::open(sql_file).map_err(|e| format!("Gagal membuka file SQL: {}", e))?;
            let mut cmd = make_cmd(&bin);
            cmd.args(&["-h", "127.0.0.1", "-P", "3306", "-u", "root", &clean_db])
                .stdin(Stdio::from(f));
            if !creds.mysql_root_password.is_empty() {
                cmd.env("MYSQL_PWD", &creds.mysql_root_password);
            }
            let out = cmd.output().map_err(|e| format!("Gagal menjalankan import MySQL: {}", e))?;
            if !out.status.success() {
                return Err(format!("Import gagal: {}", String::from_utf8_lossy(&out.stderr).trim()));
            }
            Ok(format!("File SQL berhasil diimpor ke database MySQL '{}'.", clean_db))
        } else if eng == "pgsql" || eng == "postgresql" {
            let bin = find_pgsql_bin("psql");
            if !bin.exists() {
                return Err("Biner psql tidak ditemukan.".to_string());
            }
            let mut cmd = make_cmd(&bin);
            cmd.args(&[
                "-h", "127.0.0.1", "-p", "5432", "-U", "postgres", "-d", &clean_db, "-f", &sql_path,
            ]);
            if !creds.pgsql_postgres_password.is_empty() {
                cmd.env("PGPASSWORD", &creds.pgsql_postgres_password);
            } else {
                cmd.arg("-w");
            }
            let out = cmd.output().map_err(|e| format!("Gagal menjalankan import PostgreSQL: {}", e))?;
            if !out.status.success() {
                return Err(format!("Import gagal: {}", String::from_utf8_lossy(&out.stderr).trim()));
            }
            Ok(format!("File SQL berhasil diimpor ke database PostgreSQL '{}'.", clean_db))
        } else {
            Err(format!("Engine database '{}' tidak dikenal.", engine))
        }
    })
    .await
    .map_err(|e| format!("Gagal mengimpor database: {}", e))?
}

#[tauri::command]
pub fn db_open_phpmyadmin_sso(
    app: tauri::AppHandle,
    username: String,
    db_name: Option<String>,
) -> Result<String, String> {
    let server_dir = get_server_dir_path();
    let pma_dir = server_dir.join("www").join("phpmyadmin");
    if !pma_dir.exists() {
        return Err("phpMyAdmin belum terinstal. Silakan pasang di tab Downloader.".to_string());
    }

    let creds = load_creds();
    let clean_user = username.trim().to_string();
    let password = if clean_user == "root" {
        creds.mysql_root_password.clone()
    } else if let Some(pw) = creds.mysql_users.get(&clean_user) {
        pw.clone()
    } else {
        return Err(format!(
            "Password untuk user '{}' belum tersimpan di Envku. Silakan buat/perbarui user '{}' lewat halaman Kelola Database agar bisa Auto-Login phpMyAdmin.",
            clean_user, clean_user
        ));
    };

    // 1. Pastikan envku_sso.php tersedia
    let sso_php_path = pma_dir.join("envku_sso.php");
    let temp_dir_slash = server_dir.join("temp").to_string_lossy().replace('\\', "/");
    let sso_php = format!(
        r#"<?php
$remote = $_SERVER['REMOTE_ADDR'] ?? '';
if ($remote !== '127.0.0.1' && $remote !== '::1') {{
    http_response_code(403);
    exit('Forbidden: localhost only');
}}

$token = $_GET['token'] ?? '';
if (!preg_match('/^[a-f0-9]{{24,64}}$/', $token)) {{
    http_response_code(400);
    exit('Invalid SSO token');
}}

$tokenFile = '{temp_dir}/pma_sso_' . $token . '.json';
if (!is_file($tokenFile)) {{
    http_response_code(410);
    exit('SSO token expired or already used');
}}

$raw = @file_get_contents($tokenFile);
@unlink($tokenFile);
$data = json_decode($raw ?: '', true);
if (!$data || ($data['expires'] ?? 0) < time()) {{
    http_response_code(410);
    exit('SSO token expired');
}}

session_name('EnvkuPmaSSO');
$cookieParams = [
    'lifetime' => 0,
    'path' => '/',
    'httponly' => true,
    'samesite' => 'Lax',
];
session_set_cookie_params($cookieParams);
$ssoId = bin2hex(random_bytes(16));
session_id($ssoId);
session_start();
$_SESSION = [];
$_SESSION['PMA_single_signon_user'] = $data['user'] ?? 'root';
$_SESSION['PMA_single_signon_password'] = $data['password'] ?? '';
$_SESSION['PMA_single_signon_host'] = $data['host'] ?? '127.0.0.1';
$_SESSION['PMA_single_signon_port'] = (int)($data['port'] ?? 3306);
session_write_close();

header('Cache-Control: no-store, no-cache, must-revalidate, max-age=0');
header('Pragma: no-cache');

$db = $data['db'] ?? '';
$target = 'index.php?server=2';
if ($db !== '') {{
    $target .= '&route=/database/structure&db=' . urlencode($db);
}}
header('Location: ' . $target, true, 303);
exit;
"#,
        temp_dir = temp_dir_slash
    );
    fs::write(&sso_php_path, sso_php)
        .map_err(|e| format!("Gagal menulis envku_sso.php: {}", e))?;

    // 2. Pastikan config.inc.php memuat server SSO (index 2) tanpa mengganggu cookie login normal (index 1)
    let cfg_path = pma_dir.join("config.inc.php");
    if cfg_path.exists() {
        if let Ok(mut cfg) = fs::read_to_string(&cfg_path) {
            let mut cfg_changed = false;
            if cfg.contains("pmadb'] = 'phpmyadmin'") || cfg.contains("tracking'] = 'pma__tracking'") {
                cfg = cfg
                    .replace("pmadb'] = 'phpmyadmin'", "pmadb'] = ''")
                    .replace("tracking'] = 'pma__tracking'", "tracking'] = ''");
                cfg_changed = true;
            }
            if !cfg.contains("EnvkuPmaSSO") {
                cfg.push_str(
                    r#"

// Envku 1-Click SSO Server (Signon)
$cfg['Servers'][2]['auth_type'] = 'signon';
$cfg['Servers'][2]['SignonSession'] = 'EnvkuPmaSSO';
$cfg['Servers'][2]['SignonURL'] = 'index.php?server=1';
$cfg['Servers'][2]['host'] = '127.0.0.1';
$cfg['Servers'][2]['AllowNoPassword'] = true;
"#,
                );
                cfg_changed = true;
            }
            // Nonaktifkan pmadb/tracking/ZeroConf pada mode SSO agar user khusus 1 DB tidak kena error #1142 pma__tracking
            if !cfg.contains("Servers'][2]['pmadb']") {
                cfg.push_str(
                    "\n// Hindari error #1142 (pma__tracking) saat login sebagai user khusus 1 DB\n$cfg['ZeroConf'] = false;\n$cfg['Servers'][2]['pmadb'] = '';\n$cfg['Servers'][2]['tracking'] = '';\n",
                );
                cfg_changed = true;
            }
            // Sembunyikan dropdown 'Current server' di sidebar navigasi phpMyAdmin
            if !cfg.contains("NavigationDisplayServers") {
                cfg.push_str(
                    "\n// Sembunyikan dropdown 'Current server' di sidebar navigasi phpMyAdmin\n$cfg['NavigationDisplayServers'] = false;\n",
                );
                cfg_changed = true;
            }
            // Samakan SignonCookieParams agar browser tidak bentrok cookie HttpOnly/SameSite
            if !cfg.contains("SignonCookieParams") {
                cfg.push_str(
                    "\n// Samakan parameter cookie SSO dengan envku_sso.php\n$cfg['Servers'][2]['SignonCookieParams'] = ['lifetime' => 0, 'path' => '/', 'httponly' => true, 'samesite' => 'Lax'];\n",
                );
                cfg_changed = true;
            }
            if cfg_changed {
                let _ = fs::write(&cfg_path, cfg);
            }
        }
    }

    // 3. Bersihkan token SSO kedaluwarsa & buat one-time token (berlaku 60 detik)
    let temp_dir = server_dir.join("temp");
    let _ = fs::create_dir_all(&temp_dir);
    cleanup_expired_sso_tokens(&temp_dir);

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    let token = format!("{:032x}", nanos ^ (pid << 48) ^ 0x5f3759df_u128);
    let expires = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() + 60)
        .unwrap_or(0);

    let token_path = temp_dir.join(format!("pma_sso_{}.json", token));

    let payload = serde_json::json!({
        "user": clean_user,
        "password": password,
        "host": "127.0.0.1",
        "port": 3306,
        "db": db_name.unwrap_or_default(),
        "expires": expires,
    });
    fs::write(&token_path, payload.to_string())
        .map_err(|e| format!("Gagal membuat token SSO: {}", e))?;

    let url = format!("http://phpmyadmin.test/envku_sso.php?token={}", token);
    let _ = crate::commands::common::open_in_browser(app, url);
    Ok(format!("Membuka phpMyAdmin sebagai '{}' tanpa password...", clean_user))
}
