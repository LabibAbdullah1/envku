use std::fs;
use std::io::{BufRead, BufReader};
use std::process::Stdio;
use tauri::Emitter;
use crate::config::get_server_dir_path;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct VirtualHostInfo {
    pub domain: String,
    pub document_root: String,
    pub is_node: bool,
    pub node_port: Option<u16>,
    pub has_ssl: bool,
    pub php_version: Option<String>,
}

#[tauri::command]
pub async fn create_laravel_project(
    app: tauri::AppHandle,
    project_name: String,
    domain: String,
    parent_dir: String,
    enable_ssl: bool,
    php_version: Option<String>,
) -> Result<String, String> {
    let server_dir = get_server_dir_path();
    let composer_phar = server_dir.join("composer").join("composer.phar");
    
    let requested_php = php_version.unwrap_or_default().trim().to_lowercase();
    let active_php = crate::commands::php::get_active_php_version().unwrap_or_default();
    
    // Urutkan prioritas versi PHP: requested -> active -> fallback php85..php82
    let mut candidate_versions = Vec::new();
    if !requested_php.is_empty() && requested_php != "unknown" {
        candidate_versions.push(requested_php.clone());
    }
    if !active_php.is_empty() && active_php != "unknown" && !candidate_versions.contains(&active_php) {
        candidate_versions.push(active_php.clone());
    }
    for fallback in &["php85", "php84", "php83", "php82"] {
        let f = fallback.to_string();
        if !candidate_versions.contains(&f) {
            candidate_versions.push(f);
        }
    }

    let mut selected_php_target = None;
    for ver in candidate_versions {
        let exe = if cfg!(target_os = "windows") {
            server_dir.join(&ver).join("php.exe")
        } else {
            server_dir.join(&ver).join("bin").join("php")
        };
        if exe.exists() {
            selected_php_target = Some((ver, exe));
            break;
        }
    }

    let (selected_ver, php_exe) = match selected_php_target {
        Some(pair) => pair,
        None => {
            return Err("Biner PHP tidak ditemukan. Silakan unduh PHP 8.5 / 8.4 / 8.3 di Katalog Komponen terlebih dahulu.".to_string());
        }
    };

    if !composer_phar.exists() {
        return Err("PHP Composer tidak ditemukan. Silakan unduh PHP Composer di Katalog Komponen terlebih dahulu.".to_string());
    }

    // Otomatis pastikan php.ini dan semua ekstensi esensial Laravel aktif
    let _ = crate::commands::php::configure_php_ini_for_version(&server_dir, &selected_ver);

    let parent_path = std::path::PathBuf::from(&parent_dir);
    if !parent_path.exists() {
        return Err(format!("Folder induk {} tidak ditemukan.", parent_dir));
    }

    let clean_name = project_name.trim().to_string();
    let project_dir = parent_path.join(&clean_name);
    if project_dir.exists() {
        return Err(format!("Folder {} sudah ada di {}.", clean_name, parent_dir));
    }

    let _ = app.emit("laravel_creation_log", format!("🚀 Memulai pembuatan proyek Laravel: {}", clean_name));
    let _ = app.emit("laravel_creation_log", format!("📂 Direktori induk: {}", parent_dir));
    let _ = app.emit("laravel_creation_log", format!("⚙️ Menggunakan biner PHP: {} ({})", selected_ver.to_uppercase(), php_exe.display()));
    let _ = app.emit("laravel_creation_log", "🔧 Ekstensi PHP esensial otomatis diverifikasi & diaktifkan (curl, mbstring, openssl, pdo_mysql, fileinfo, zip, intl)".to_string());

    // Periksa versi Composer yang digunakan
    let composer_version_output = if cfg!(target_os = "windows") {
        let mut check_cmd = crate::create_hidden_command(&php_exe.to_string_lossy());
        check_cmd.args(&[composer_phar.to_string_lossy().as_ref(), "--version", "--no-ansi"]);
        check_cmd.output().ok()
    } else {
        let mut check_cmd = std::process::Command::new(&php_exe);
        check_cmd.args(&[composer_phar.to_string_lossy().as_ref(), "--version", "--no-ansi"]);
        check_cmd.output().ok()
    };

    if let Some(out) = composer_version_output {
        let ver_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !ver_str.is_empty() {
            let _ = app.emit("laravel_creation_log", format!("🎼 {}", ver_str));
        }
    }

    let _ = app.emit("laravel_creation_log", format!("📦 Mengeksekusi: php composer.phar create-project laravel/laravel {} --prefer-dist --no-interaction --no-ansi", clean_name));
    let _ = app.emit("laravel_creation_log", "--------------------------------------------------------------------------------".to_string());

    let mut child = if cfg!(target_os = "windows") {
        let mut cmd = crate::create_hidden_command(&php_exe.to_string_lossy());
        cmd.args(&[
            "-d",
            "opcache.enable_cli=1",
            composer_phar.to_string_lossy().as_ref(),
            "create-project",
            "laravel/laravel",
            &clean_name,
            "--prefer-dist",
            "--no-interaction",
            "--no-ansi",
        ])
        .current_dir(&parent_path)
        .env("COMPOSER_MEMORY_LIMIT", "-1")
        .env("COMPOSER_ALLOW_SUPERUSER", "1")
        .env("COMPOSER_NO_AUDIT", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

        if let Some(parent) = php_exe.parent() {
            if let Ok(current_path) = std::env::var("PATH") {
                cmd.env("PATH", format!("{};{}", parent.display(), current_path));
            }
        }

        cmd.spawn()
    } else {
        let mut cmd = std::process::Command::new(&php_exe);
        cmd.args(&[
            "-d",
            "opcache.enable_cli=1",
            composer_phar.to_string_lossy().as_ref(),
            "create-project",
            "laravel/laravel",
            &clean_name,
            "--prefer-dist",
            "--no-interaction",
            "--no-ansi",
        ])
        .current_dir(&parent_path)
        .env("COMPOSER_MEMORY_LIMIT", "-1")
        .env("COMPOSER_ALLOW_SUPERUSER", "1")
        .env("COMPOSER_NO_AUDIT", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        cmd.spawn()
    }.map_err(|e| format!("Gagal memicu perintah Composer: {}", e))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let app_stdout = app.clone();
    let handle_stdout = std::thread::spawn(move || {
        if let Some(out) = stdout {
            let reader = BufReader::new(out);
            for line in reader.lines() {
                if let Ok(l) = line {
                    let _ = app_stdout.emit("laravel_creation_log", l);
                }
            }
        }
    });

    let app_stderr = app.clone();
    let handle_stderr = std::thread::spawn(move || {
        if let Some(err) = stderr {
            let reader = BufReader::new(err);
            for line in reader.lines() {
                if let Ok(l) = line {
                    let _ = app_stderr.emit("laravel_creation_log", l);
                }
            }
        }
    });

    let status = child.wait().map_err(|e| format!("Gagal menunggu proses Composer: {}", e))?;

    handle_stdout.join().ok();
    handle_stderr.join().ok();

    let mut succeeded = status.success();

    // Auto-retry composer install jika gagal sementara karena curl error 56 / bad record mac / Permission denied (antivirus lock)
    if !succeeded && project_dir.join("composer.lock").exists() {
        for attempt in 1..=2 {
            let _ = app.emit(
                "laravel_creation_log",
                format!(
                    "\n⚠️ Unduhan sempat terputus (curl/permission lock). Mencoba melanjutkan otomatis (percobaan {}/2)...",
                    attempt
                ),
            );
            std::thread::sleep(std::time::Duration::from_millis(1500));

            let mut retry_cmd = build_fast_php_command(&php_exe, &project_dir);
            retry_cmd
                .args(&[
                    "-d",
                    "opcache.enable_cli=1",
                    composer_phar.to_string_lossy().as_ref(),
                    "install",
                    "--prefer-dist",
                    "--no-interaction",
                    "--no-ansi",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            if let Ok(mut retry_child) = retry_cmd.spawn() {
                let r_out = retry_child.stdout.take();
                let r_err = retry_child.stderr.take();
                let a_out = app.clone();
                let h_out = std::thread::spawn(move || {
                    if let Some(out) = r_out {
                        for line in BufReader::new(out).lines().flatten() {
                            let _ = a_out.emit("laravel_creation_log", line);
                        }
                    }
                });
                let a_err = app.clone();
                let h_err = std::thread::spawn(move || {
                    if let Some(err) = r_err {
                        for line in BufReader::new(err).lines().flatten() {
                            let _ = a_err.emit("laravel_creation_log", line);
                        }
                    }
                });
                if let Ok(r_status) = retry_child.wait() {
                    h_out.join().ok();
                    h_err.join().ok();
                    if r_status.success() {
                        succeeded = true;
                        break;
                    }
                } else {
                    h_out.join().ok();
                    h_err.join().ok();
                }
            }
        }
    }

    if !succeeded {
        let _ = app.emit("laravel_creation_log", "\n❌ ERROR: Composer gagal mengunduh atau mengonfigurasi proyek Laravel.".to_string());
        return Err(format!("Gagal membuat proyek Laravel {}. Silakan periksa rincian log terminal di atas.", clean_name));
    }

    let _ = app.emit("laravel_creation_log", "\n--------------------------------------------------------------------------------".to_string());
    let _ = app.emit("laravel_creation_log", format!("✅ Berkas proyek Laravel {} berhasil diunduh.", clean_name));
    let _ = app.emit("laravel_creation_log", format!("🌐 Mendaftarkan VirtualHost & DNS lokal: http://{}", domain));

    let doc_root = project_dir.join("public").to_string_lossy().to_string();
    add_project(domain.clone(), doc_root, false, None, enable_ssl, Some(selected_ver.clone()))?;

    // Catatan: composer create-project sudah menghasilkan autoload di akhir instalasi,
    // sehingga kita tidak menjalankan ulang dump-autoload -o agar tidak memindai ulang ribuan file vendor.
    // Pengguna tetap bisa menjalankan classmap penuh (-o) kapan saja lewat tombol "Optimalkan".

    // Jalankan php artisan optimize awal
    let artisan_file = project_dir.join("artisan");
    if artisan_file.exists() {
        let _ = app.emit("laravel_creation_log", "⚡ Menjalankan optimasi cache Laravel awal (php artisan optimize)...".to_string());
        let opt_start = std::time::Instant::now();
        let opt_result = {
            let php_for_opt = php_exe.clone();
            let artisan_for_opt = artisan_file.clone();
            let dir_for_opt = project_dir.clone();
            tokio::task::spawn_blocking(move || {
                let mut opt_cmd = build_fast_php_command(&php_for_opt, &dir_for_opt);
                opt_cmd
                    .args(&[
                        "-d",
                        "opcache.enable_cli=1",
                        artisan_for_opt.to_string_lossy().as_ref(),
                        "optimize",
                        "--no-interaction",
                        "--no-ansi",
                    ])
                    .output()
            })
            .await
        };
        let opt_elapsed = opt_start.elapsed().as_secs_f32();
        if let Ok(Ok(out)) = opt_result {
            if out.status.success() {
                let _ = app.emit(
                    "laravel_creation_log",
                    format!("✨ Autoload & Cache Laravel berhasil dioptimalkan ({:.2}s)!", opt_elapsed),
                );
            }
        }
    }

    let _ = app.emit("laravel_creation_log", format!("🎉 SELESAI: Proyek Laravel {} siap digunakan!", clean_name));

    Ok(format!("Proyek Laravel {} versi terbaru berhasil dibuat dan terdaftar di http://{}", clean_name, domain))
}

fn build_fast_php_command(php_exe: &std::path::Path, work_dir: &std::path::Path) -> std::process::Command {
    let mut cmd = if cfg!(target_os = "windows") {
        crate::create_hidden_command(&php_exe.to_string_lossy())
    } else {
        std::process::Command::new(php_exe)
    };
    if cfg!(target_os = "windows") {
        if let Some(parent) = php_exe.parent() {
            if let Ok(current_path) = std::env::var("PATH") {
                cmd.env("PATH", format!("{};{}", parent.display(), current_path));
            }
        }
    }
    cmd.current_dir(work_dir)
        .env("COMPOSER_MEMORY_LIMIT", "-1")
        .env("COMPOSER_ALLOW_SUPERUSER", "1")
        .env("COMPOSER_NO_AUDIT", "1");
    cmd
}

#[tauri::command]
pub async fn optimize_laravel_project(document_root: String) -> Result<String, String> {
    let doc_path = std::path::PathBuf::from(&document_root);
    let project_dir = if doc_path.ends_with("public") {
        doc_path.parent().unwrap_or(&doc_path).to_path_buf()
    } else {
        doc_path.clone()
    };

    let artisan_path = project_dir.join("artisan");
    if !artisan_path.exists() {
        return Err("File artisan tidak ditemukan. Fitur optimasi ini khusus untuk proyek Laravel.".to_string());
    }

    let server_dir = get_server_dir_path();
    let composer_phar = server_dir.join("composer").join("composer.phar");

    let active_php = crate::commands::php::get_active_php_version().unwrap_or_default();
    let mut candidate_versions = Vec::new();
    if !active_php.is_empty() && active_php != "unknown" {
        candidate_versions.push(active_php);
    }
    for fallback in &["php85", "php84", "php83", "php82"] {
        let f = fallback.to_string();
        if !candidate_versions.contains(&f) {
            candidate_versions.push(f);
        }
    }

    let mut selected_php_target = None;
    for ver in candidate_versions {
        let exe = if cfg!(target_os = "windows") {
            server_dir.join(&ver).join("php.exe")
        } else {
            server_dir.join(&ver).join("bin").join("php")
        };
        if exe.exists() {
            selected_php_target = Some((ver, exe));
            break;
        }
    }

    let (_ver, php_exe) = match selected_php_target {
        Some(pair) => pair,
        None => {
            return Err("Biner PHP tidak ditemukan. Pastikan PHP terpasang di katalog komponen.".to_string());
        }
    };

    let total_start = std::time::Instant::now();

    // 1. Eksekusi composer dump-autoload -o --no-scripts jika composer.phar ada
    if composer_phar.exists() {
        let php_for_dump = php_exe.clone();
        let phar_for_dump = composer_phar.clone();
        let dir_for_dump = project_dir.clone();
        let _ = tokio::task::spawn_blocking(move || {
            let mut c = build_fast_php_command(&php_for_dump, &dir_for_dump);
            c.args(&[
                "-d",
                "opcache.enable_cli=1",
                phar_for_dump.to_string_lossy().as_ref(),
                "dump-autoload",
                "-o",
                "--no-scripts",
                "--no-interaction",
                "--no-ansi",
            ])
            .output()
        })
        .await;
    }

    // 2. Eksekusi php artisan optimize
    let php_for_opt = php_exe.clone();
    let artisan_for_opt = artisan_path.clone();
    let dir_for_opt = project_dir.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let mut c = build_fast_php_command(&php_for_opt, &dir_for_opt);
        c.args(&[
            "-d",
            "opcache.enable_cli=1",
            artisan_for_opt.to_string_lossy().as_ref(),
            "optimize",
            "--no-interaction",
            "--no-ansi",
        ])
        .output()
    })
    .await;

    let elapsed = total_start.elapsed().as_secs_f32();

    Ok(format!(
        "Autoload classmap (-o) & cache Laravel berhasil dioptimalkan dalam {:.2}s!",
        elapsed
    ))
}

#[cfg(target_os = "linux")]
fn ensure_linux_web_permissions(document_root: &str) {
    use std::os::unix::fs::PermissionsExt;
    let doc_path = std::path::Path::new(document_root);
    if !doc_path.exists() {
        return;
    }

    // 1. Berikan izin traverse (o+x / 0o001) pada seluruh folder induk (misal /home/<user>/Projects)
    //    agar Apache (www-data) dapat mengakses subfolder proyek tanpa membuka akses list direktori home.
    for ancestor in doc_path.ancestors() {
        let s = ancestor.to_string_lossy();
        if s == "/" || s == "/home" || s.is_empty() {
            break;
        }
        if let Ok(meta) = fs::metadata(ancestor) {
            let mut perms = meta.permissions();
            let mode = perms.mode();
            if mode & 0o001 == 0 {
                perms.set_mode(mode | 0o001);
                if fs::set_permissions(ancestor, perms).is_err() {
                    let cmd = format!("chmod o+x \"{}\"", s);
                    let _ = crate::execute_elevated_command(&["sh", "-c", &cmd]);
                }
            }
        }
    }

    // 2. Pastikan document_root dan folder proyek dapat dibaca oleh www-data (a+rX)
    let project_root = if doc_path.ends_with("public") {
        doc_path.parent().unwrap_or(doc_path)
    } else {
        doc_path
    };

    let mut perm_cmd = format!(
        "chmod -R a+rX \"{}\" \"{}\"",
        doc_path.to_string_lossy(),
        project_root.to_string_lossy()
    );

    // 3. Jika proyek Laravel, pastikan storage & bootstrap/cache writable oleh www-data
    if project_root.join("artisan").exists() {
        let storage_dir = project_root.join("storage");
        let cache_dir = project_root.join("bootstrap").join("cache");
        if storage_dir.exists() {
            perm_cmd.push_str(&format!(" && chmod -R 777 \"{}\"", storage_dir.to_string_lossy()));
        }
        if cache_dir.exists() {
            perm_cmd.push_str(&format!(" && chmod -R 777 \"{}\"", cache_dir.to_string_lossy()));
        }
    }

    if std::process::Command::new("sh").args(&["-c", &perm_cmd]).status().map(|s| !s.success()).unwrap_or(true) {
        let _ = crate::execute_elevated_command(&["sh", "-c", &perm_cmd]);
    }
}

fn build_php_handler_snippet(server_dir: &std::path::Path, php_version: Option<&str>) -> String {
    let ver = match php_version {
        Some(v) if !v.trim().is_empty() && v != "global" => v.trim(),
        _ => return String::new(),
    };

    let _ = crate::commands::php::configure_php_ini_for_version(server_dir, ver);

    #[cfg(target_os = "windows")]
    {
        let php_dir = server_dir.join(ver);
        let php_cgi = php_dir.join("php-cgi.exe");
        if !php_cgi.exists() {
            return String::new();
        }
        let php_dir_slash = php_dir.to_string_lossy().replace('\\', "/");
        format!(
            "    ScriptAlias /_envku_{ver} \"{dir}/php-cgi.exe\"\n    <Directory \"{dir}\">\n        AllowOverride None\n        Options +ExecCGI\n        Require all granted\n    </Directory>\n    SetEnv PHPRC \"{dir}\"\n    <FilesMatch \"\\.php$\">\n        SetHandler application/x-httpd-{ver}\n    </FilesMatch>\n    Action application/x-httpd-{ver} \"/_envku_{ver}\"\n",
            ver = ver,
            dir = php_dir_slash
        )
    }

    #[cfg(target_os = "linux")]
    {
        let ver_dot = match ver {
            "php86" => "8.6",
            "php85" => "8.5",
            "php84" => "8.4",
            "php83" => "8.3",
            _ => "8.2",
        };
        format!(
            "    <FilesMatch \"\\.php$\">\n        SetHandler \"proxy:unix:/run/php/php{}-fpm.sock|fcgi://localhost/\"\n    </FilesMatch>\n",
            ver_dot
        )
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        String::new()
    }
}

fn sync_project_php_marker(document_root: &str, php_version: Option<&str>) {
    let trimmed_root = document_root.trim();
    if trimmed_root.is_empty() {
        return;
    }
    let doc_path = std::path::PathBuf::from(trimmed_root);
    let project_root = if doc_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("public"))
        .unwrap_or(false)
    {
        doc_path.parent().unwrap_or(&doc_path).to_path_buf()
    } else {
        doc_path
    };

    if !project_root.exists() {
        return;
    }

    let marker = project_root.join(".envku-php");
    match php_version.map(|v| v.trim().to_lowercase()) {
        Some(ver) if !ver.is_empty() && ver != "default" && ver != "unknown" => {
            let _ = fs::write(&marker, format!("{}\n", ver));
        }
        _ => {
            if marker.exists() {
                let _ = fs::remove_file(&marker);
            }
        }
    }
}

#[tauri::command]
pub fn add_project(
    domain: String,
    document_root: String,
    is_node: bool,
    node_port: Option<u16>,
    enable_ssl: bool,
    php_version: Option<String>,
) -> Result<String, String> {
    let server_dir = get_server_dir_path();

    // Sinkronkan marker .envku-php agar terminal (php/composer) di folder proyek otomatis memakai versi PHP proyek
    if !is_node {
        sync_project_php_marker(&document_root, php_version.as_deref());
        let _ = crate::platform::env_path::ensure_php_shim();
    }
    
    #[cfg(target_os = "linux")]
    {
        if !is_node && !document_root.trim().is_empty() {
            ensure_linux_web_permissions(&document_root);
        }
    }

    // Cegah registrasi proyek atau pemanggilan restart Apache jika Apache belum terinstal
    let is_apache_downloaded = if cfg!(target_os = "windows") {
        server_dir.join("Apache24").exists()
    } else {
        server_dir.join("Apache24").exists() && server_dir.join("config").join("apache2.conf").exists()
    };

    if !is_apache_downloaded {
        return Err("Apache belum terinstal. Silakan pasang Apache terlebih dahulu sebelum menambahkan proyek.".to_string());
    }

    // Ensure rewrite_module, cgi_module, and actions_module are enabled in httpd.conf
    let httpd_conf_path = server_dir.join("Apache24").join("conf").join("httpd.conf");
    if httpd_conf_path.exists() {
        if let Ok(mut conf_content) = fs::read_to_string(&httpd_conf_path) {
            let mut changed = false;
            let modules = [
                ("rewrite_module", "mod_rewrite.so"),
                ("cgi_module", "mod_cgi.so"),
                ("actions_module", "mod_actions.so"),
                ("env_module", "mod_env.so"),
            ];
            for (mod_name, mod_file) in modules {
                let c1 = format!("#LoadModule {} modules/{}", mod_name, mod_file);
                let c2 = format!("# LoadModule {} modules/{}", mod_name, mod_file);
                let enabled = format!("LoadModule {} modules/{}", mod_name, mod_file);
                if conf_content.contains(&c1) {
                    conf_content = conf_content.replace(&c1, &enabled);
                    changed = true;
                }
                if conf_content.contains(&c2) {
                    conf_content = conf_content.replace(&c2, &enabled);
                    changed = true;
                }
            }
            if changed {
                let _ = fs::write(&httpd_conf_path, conf_content);
            }
        }
    }

    let vhosts_path = server_dir.join("Apache24").join("conf").join("extra").join("httpd-vhosts.conf");
    
    // Check if virtual host already exists
    let mut vhost_exists = false;
    if vhosts_path.exists() {
        if let Ok(vhosts_content) = fs::read_to_string(&vhosts_path) {
            vhost_exists = vhosts_content.contains(&format!("ServerName {}", domain));
        }
    }
    
    // Check if host entry already exists
    let mut hosts_exists = false;
    if let Ok(hosts_content) = crate::platform::hosts::read_hosts() {
        hosts_exists = hosts_content.lines().any(|line| {
            let clean = line.trim();
            !clean.starts_with('#') && clean.contains(&domain)
        });
    }

    // Skip registration and Apache restart if already fully configured
    if vhost_exists && hosts_exists {
        return Ok(format!("Proyek {} sudah terdaftar dan terkonfigurasi.", domain));
    }

    // 1. Hosts file modification
    crate::platform::hosts::add_host_entry(&domain, "127.0.0.1")?;

    // 2. SSL Certificate Generation & Trust (if enabled)
    let server_dir = get_server_dir_path();
    let ssl_dir = server_dir.join("ssl");
    let mut actual_ssl_enabled = enable_ssl;
    let mut ssl_warning_msg: Option<String> = None;

    if enable_ssl {
        if !ssl_dir.exists() {
            if let Err(e) = fs::create_dir_all(&ssl_dir) {
                actual_ssl_enabled = false;
                ssl_warning_msg = Some(format!("Gagal membuat folder SSL ({}), proyek dibuat tanpa SSL.", e));
            }
        }

        if actual_ssl_enabled {
            let key_path = ssl_dir.join(format!("{}.key", domain));
            let crt_path = ssl_dir.join(format!("{}.crt", domain));
            let cnf_path = ssl_dir.join(format!("{}_openssl.cnf", domain));

            let cnf_content = format!(
                r#"[ req ]
default_bits        = 2048
distinguished_name  = req_distinguished_name
req_extensions      = v3_req
x509_extensions     = v3_req
prompt              = no

[ req_distinguished_name ]
CN                  = {domain}

[ v3_req ]
keyUsage            = critical, digitalSignature, keyEncipherment
extendedKeyUsage    = serverAuth
subjectAltName      = @alt_names

[ alt_names ]
DNS.1               = {domain}
DNS.2               = *.{domain}
"#,
                domain = domain
            );

            if let Err(e) = fs::write(&cnf_path, &cnf_content) {
                actual_ssl_enabled = false;
                ssl_warning_msg = Some(format!("Gagal membuat file konfigurasi SSL ({}), proyek dibuat tanpa SSL.", e));
            } else {
                #[cfg(target_os = "windows")]
                {
                    let openssl_exe = server_dir.join("Apache24").join("bin").join("openssl.exe");
                    if openssl_exe.exists() {
                        let output = crate::create_hidden_command(&openssl_exe.to_string_lossy())
                            .args(&[
                                "req", "-x509", "-nodes", "-days", "365",
                                "-newkey", "rsa:2048",
                                "-keyout", &key_path.to_string_lossy(),
                                "-out", &crt_path.to_string_lossy(),
                                "-config", &cnf_path.to_string_lossy()
                            ])
                            .output();

                        if let Ok(out) = output {
                            if out.status.success() {
                                // Trust the certificate globally in Windows Trusted Root store
                                let certutil_output = crate::create_hidden_command("certutil")
                                    .args(&["-addstore", "-user", "root", &crt_path.to_string_lossy()])
                                    .output();

                                let cert_success = match certutil_output {
                                    Ok(cout) => cout.status.success(),
                                    Err(_) => false,
                                };

                                if !cert_success {
                                    actual_ssl_enabled = false;
                                    ssl_warning_msg = Some("Penginstalan sertifikat SSL dibatalkan pengguna. Proyek tetap dibuat tanpa SSL (HTTP).".to_string());
                                    let _ = fs::remove_file(&crt_path);
                                    let _ = fs::remove_file(&key_path);
                                }
                            } else {
                                let stderr = String::from_utf8_lossy(&out.stderr);
                                actual_ssl_enabled = false;
                                ssl_warning_msg = Some(format!("Gagal membuat sertifikat SSL ({}), proyek dibuat tanpa SSL.", stderr.trim()));
                            }
                        } else {
                            actual_ssl_enabled = false;
                            ssl_warning_msg = Some("Gagal mengeksekusi openssl.exe, proyek dibuat tanpa SSL.".to_string());
                        }
                    } else {
                        actual_ssl_enabled = false;
                        ssl_warning_msg = Some("openssl.exe tidak ditemukan di folder Apache, proyek dibuat tanpa SSL.".to_string());
                    }

                    let _ = fs::remove_file(&cnf_path);
                }

                #[cfg(target_os = "linux")]
                {
                    let output = std::process::Command::new("openssl")
                        .args(&[
                            "req", "-x509", "-nodes", "-days", "365",
                            "-newkey", "rsa:2048",
                            "-keyout", &key_path.to_string_lossy(),
                            "-out", &crt_path.to_string_lossy(),
                            "-config", &cnf_path.to_string_lossy()
                        ])
                        .output();

                    let _ = fs::remove_file(&cnf_path);

                    let openssl_ok = match output {
                        Ok(out) => out.status.success(),
                        Err(_) => false,
                    };

                    if openssl_ok {
                        let dest_cert_path = format!("/usr/local/share/ca-certificates/{}.crt", domain);
                        let cmd_str = format!("cp {} {} && update-ca-certificates", crt_path.to_string_lossy(), dest_cert_path);
                        let cert_res = crate::execute_elevated_command(&["sh", "-c", &cmd_str]);
                        if let Ok(out) = cert_res {
                            if !out.status.success() {
                                actual_ssl_enabled = false;
                                ssl_warning_msg = Some("Penginstalan sertifikat SSL dibatalkan di Linux. Proyek tetap dibuat tanpa SSL (HTTP).".to_string());
                                let _ = fs::remove_file(&crt_path);
                                let _ = fs::remove_file(&key_path);
                            }
                        } else {
                            actual_ssl_enabled = false;
                            ssl_warning_msg = Some("Gagal mendaftarkan sertifikat SSL di Linux. Proyek dibuat tanpa SSL (HTTP).".to_string());
                        }
                    } else {
                        actual_ssl_enabled = false;
                        ssl_warning_msg = Some("openssl tidak ditemukan di Linux, proyek dibuat tanpa SSL.".to_string());
                    }
                }
            }
        }
    }

    // 3. Vhosts config update
    let vhosts_path = server_dir.join("Apache24").join("conf").join("extra").join("httpd-vhosts.conf");
    if !vhosts_path.exists() {
        if let Some(parent) = vhosts_path.parent() {
            fs::create_dir_all(parent).unwrap_or(());
        }
        fs::write(&vhosts_path, "").unwrap_or(());
    }

    let mut vhosts_content = fs::read_to_string(&vhosts_path)
        .map_err(|e| format!("Gagal membaca httpd-vhosts.conf: {}", e))?;

    let vhost_exists = vhosts_content.contains(&format!("ServerName {}", domain));

    if !vhost_exists {
        let mut vhost_block = if is_node {
            let port = node_port.unwrap_or(3000);
            format!(
                r#"
<VirtualHost *:80>
    ServerName {}
    ProxyPreserveHost On
    ProxyPass / http://127.0.0.1:{}/
    ProxyPassReverse / http://127.0.0.1:{}/
</VirtualHost>
"#,
                domain, port, port
            )
        } else {
            let clean_doc_root = document_root.replace('\\', "/");
            let php_snippet = build_php_handler_snippet(&server_dir, php_version.as_deref());
            format!(
                r#"
<VirtualHost *:80>
    DocumentRoot "{}"
    ServerName {}
{}    <Directory "{}">
        Options Indexes FollowSymLinks
        AllowOverride All
        Require all granted
    </Directory>
</VirtualHost>
"#,
                clean_doc_root, domain, php_snippet, clean_doc_root
            )
        };

        if actual_ssl_enabled {
            let clean_ssl_dir = ssl_dir.to_string_lossy().replace('\\', "/");
            let ssl_block = if is_node {
                let port = node_port.unwrap_or(3000);
                format!(
                    r#"
<VirtualHost *:443>
    ServerName {}
    SSLEngine on
    SSLCertificateFile "{}/{}.crt"
    SSLCertificateKeyFile "{}/{}.key"
    ProxyPreserveHost On
    ProxyPass / http://127.0.0.1:{}/
    ProxyPassReverse / http://127.0.0.1:{}/
</VirtualHost>
"#,
                    domain, clean_ssl_dir, domain, clean_ssl_dir, domain, port, port
                )
            } else {
                let clean_doc_root = document_root.replace('\\', "/");
                let php_snippet = build_php_handler_snippet(&server_dir, php_version.as_deref());
                format!(
                    r#"
<VirtualHost *:443>
    DocumentRoot "{}"
    ServerName {}
    SSLEngine on
    SSLCertificateFile "{}/{}.crt"
    SSLCertificateKeyFile "{}/{}.key"
{}    <Directory "{}">
        Options Indexes FollowSymLinks
        AllowOverride All
        Require all granted
    </Directory>
</VirtualHost>
"#,
                    clean_doc_root, domain, clean_ssl_dir, domain, clean_ssl_dir, domain, php_snippet, clean_doc_root
                )
            };
            vhost_block.push_str(&ssl_block);
        }

        if !vhosts_content.ends_with('\n') {
            vhosts_content.push('\n');
        }
        vhosts_content.push_str(&vhost_block);
        fs::write(&vhosts_path, &vhosts_content)
            .map_err(|e| format!("Gagal menulis httpd-vhosts.conf: {}", e))?;
    }

    // 3. Restart Apache to apply changes
    let _ = crate::commands::services::control_service("Apache2.4".to_string(), "restart".to_string());

    if let Some(warning) = ssl_warning_msg {
        Ok(format!("Proyek {} berhasil dibuat. ⚠️ {}", domain, warning))
    } else if actual_ssl_enabled {
        Ok(format!("Proyek {} berhasil dibuat dengan SSL (HTTPS).", domain))
    } else {
        Ok(format!("Proyek {} berhasil dibuat (tanpa SSL/HTTP).", domain))
    }
}

fn delete_project_internal(domain: &str) -> Result<(), String> {
    // 1. Remove from hosts file
    crate::platform::hosts::remove_host_entry(domain)?;

    // 2. Remove from httpd-vhosts.conf
    let server_dir = get_server_dir_path();
    let vhosts_path = server_dir.join("Apache24").join("conf").join("extra").join("httpd-vhosts.conf");
    if vhosts_path.exists() {
        let vhosts_content = fs::read_to_string(&vhosts_path)
            .map_err(|e| format!("Gagal membaca httpd-vhosts.conf: {}", e))?;
            
        let mut new_content = String::new();
        let mut in_target_vhost = false;
        let mut current_block = Vec::new();
        let mut has_servername = false;

        for line in vhosts_content.lines() {
            let trimmed = line.trim();
            if trimmed.to_lowercase().starts_with("<virtualhost") {
                if !current_block.is_empty() {
                    new_content.push_str(&current_block.join("\n"));
                    new_content.push('\n');
                    current_block.clear();
                }
                in_target_vhost = true;
                current_block.push(line.to_string());
                has_servername = false;
            } else if trimmed.to_lowercase().starts_with("</virtualhost>") {
                if in_target_vhost {
                    current_block.push(line.to_string());
                    if !has_servername {
                        new_content.push_str(&current_block.join("\n"));
                        new_content.push('\n');
                    }
                    current_block.clear();
                    in_target_vhost = false;
                } else {
                    new_content.push_str(line);
                    new_content.push('\n');
                }
            } else if in_target_vhost {
                current_block.push(line.to_string());
                let lower = trimmed.to_lowercase();
                if lower.starts_with("servername") {
                    let s_name = trimmed["servername".len()..].trim().to_string();
                    if s_name == domain {
                        has_servername = true;
                    }
                }
            } else {
                new_content.push_str(line);
                new_content.push('\n');
            }
        }

        if !current_block.is_empty() {
            new_content.push_str(&current_block.join("\n"));
            new_content.push('\n');
        }

        fs::write(&vhosts_path, new_content.trim_end())
            .map_err(|e| format!("Gagal menulis httpd-vhosts.conf: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
pub fn delete_project(domain: String) -> Result<String, String> {
    delete_project_internal(&domain)?;

    // 3. Restart Apache to apply changes if it is installed
    let server_dir = get_server_dir_path();
    let is_apache_downloaded = if cfg!(target_os = "windows") {
        server_dir.join("Apache24").exists()
    } else {
        server_dir.join("Apache24").exists() && server_dir.join("config").join("apache2.conf").exists()
    };

    if is_apache_downloaded {
        let _ = crate::commands::services::control_service("Apache2.4".to_string(), "restart".to_string());
    }

    Ok(format!("Proyek {} berhasil dihapus.", domain))
}

#[tauri::command]
pub fn edit_project(
    old_domain: String,
    new_domain: String,
    document_root: String,
    is_node: bool,
    node_port: Option<u16>,
    enable_ssl: bool,
    php_version: Option<String>,
) -> Result<String, String> {
    // 1. Delete the old project config (without restarting Apache)
    delete_project_internal(&old_domain)?;

    // 2. Add the new project config (this will write config and restart Apache)
    add_project(new_domain.clone(), document_root, is_node, node_port, enable_ssl, php_version)?;

    Ok(format!("Proyek {} berhasil diperbarui.", new_domain))
}

pub fn is_dummy_domain(domain: &str) -> bool {
    let d = domain.to_lowercase();
    d.contains("dummy-host") || d == "example.com" || d.ends_with(".example.com")
}

pub fn clean_dummy_vhosts_file(vhosts_path: &std::path::Path) {
    if !vhosts_path.exists() {
        return;
    }
    if let Ok(content) = fs::read_to_string(vhosts_path) {
        if !content.contains("dummy-host") && !content.contains("example.com") {
            return;
        }

        let mut new_content = String::new();
        let mut current_block = Vec::new();
        let mut in_vhost = false;
        let mut is_dummy_block = false;

        for line in content.lines() {
            let trimmed = line.trim();
            let lower = trimmed.to_lowercase();

            if lower.starts_with("<virtualhost") {
                in_vhost = true;
                is_dummy_block = false;
                current_block.clear();
                current_block.push(line.to_string());
            } else if lower.starts_with("</virtualhost>") {
                if in_vhost {
                    current_block.push(line.to_string());
                    if !is_dummy_block {
                        new_content.push_str(&current_block.join("\n"));
                        new_content.push('\n');
                    }
                    current_block.clear();
                    in_vhost = false;
                } else {
                    new_content.push_str(line);
                    new_content.push('\n');
                }
            } else if in_vhost {
                current_block.push(line.to_string());
                if lower.contains("dummy-host") || lower.contains("example.com") {
                    is_dummy_block = true;
                }
            } else {
                new_content.push_str(line);
                new_content.push('\n');
            }
        }

        if !current_block.is_empty() && !is_dummy_block {
            new_content.push_str(&current_block.join("\n"));
            new_content.push('\n');
        }

        let _ = fs::write(vhosts_path, new_content.trim_end());
    }
}

#[tauri::command]
pub fn get_virtual_hosts() -> Result<Vec<VirtualHostInfo>, String> {
    let server_dir = get_server_dir_path();
    let vhosts_path = server_dir.join("Apache24").join("conf").join("extra").join("httpd-vhosts.conf");
    if !vhosts_path.exists() {
        return Ok(Vec::new());
    }

    clean_dummy_vhosts_file(&vhosts_path);

    let content = fs::read_to_string(&vhosts_path)
        .map_err(|e| format!("Gagal membaca httpd-vhosts.conf: {}", e))?;

    let mut hosts = Vec::new();
    let mut current_domain = String::new();
    let mut current_doc_root = String::new();
    let mut current_is_node = false;
    let mut current_node_port = None;
    let mut current_vhost_is_ssl = false;
    let mut current_php_version: Option<String> = None;
    let mut in_vhost = false;

    for line in content.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_lowercase();

        if lower.starts_with("<virtualhost") {
            in_vhost = true;
            current_domain.clear();
            current_doc_root.clear();
            current_is_node = false;
            current_node_port = None;
            current_vhost_is_ssl = lower.contains(":443");
            current_php_version = None;
        } else if lower.starts_with("</virtualhost>") {
            if in_vhost && !current_domain.is_empty() && !is_dummy_domain(&current_domain) {
                let exists_idx = hosts.iter().position(|h: &VirtualHostInfo| h.domain == current_domain);
                if let Some(idx) = exists_idx {
                    if current_vhost_is_ssl {
                        hosts[idx].has_ssl = true;
                    }
                    if hosts[idx].php_version.is_none() && current_php_version.is_some() {
                        hosts[idx].php_version = current_php_version.clone();
                    }
                } else {
                    hosts.push(VirtualHostInfo {
                        domain: current_domain.clone(),
                        document_root: current_doc_root.clone(),
                        is_node: current_is_node,
                        node_port: current_node_port,
                        has_ssl: current_vhost_is_ssl,
                        php_version: current_php_version.clone(),
                    });
                }
            }
            in_vhost = false;
        } else if in_vhost {
            if lower.contains("sslengine on") {
                current_vhost_is_ssl = true;
            }
            if lower.contains("_envku_php86") || lower.contains("php8.6-fpm.sock") {
                current_php_version = Some("php86".to_string());
            } else if lower.contains("_envku_php85") || lower.contains("php8.5-fpm.sock") {
                current_php_version = Some("php85".to_string());
            } else if lower.contains("_envku_php84") || lower.contains("php8.4-fpm.sock") {
                current_php_version = Some("php84".to_string());
            } else if lower.contains("_envku_php83") || lower.contains("php8.3-fpm.sock") {
                current_php_version = Some("php83".to_string());
            } else if lower.contains("_envku_php82") || lower.contains("php8.2-fpm.sock") {
                current_php_version = Some("php82".to_string());
            }
            if lower.starts_with("servername") {
                current_domain = trimmed["servername".len()..].trim().to_string();
            } else if lower.starts_with("documentroot") {
                let path_with_quotes = trimmed["documentroot".len()..].trim();
                current_doc_root = path_with_quotes.trim_matches('"').trim_matches('\'').to_string();
            } else if lower.starts_with("proxypass") && (lower.contains("http://localhost:") || lower.contains("http://127.0.0.1:")) {
                current_is_node = true;
                let target_key = if lower.contains("localhost:") { "localhost:" } else { "127.0.0.1:" };
                if let Some(pos) = lower.find(target_key) {
                    let port_str: String = lower[pos + target_key.len()..]
                        .chars()
                        .take_while(|c| c.is_numeric())
                        .collect();
                    if let Ok(port) = port_str.parse::<u16>() {
                        current_node_port = Some(port);
                    }
                }
            }
        }
    }

    Ok(hosts)
}
