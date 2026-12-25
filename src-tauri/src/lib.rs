use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

pub mod config;
pub mod commands;
pub mod platform;


pub fn create_hidden_command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd
}

#[cfg(target_os = "linux")]
mod linux_elevated {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, OnceLock};

    struct ElevatedWorker {
        child: Child,
        stdin: ChildStdin,
        stdout: BufReader<ChildStdout>,
    }

    static WORKER: OnceLock<Mutex<Option<ElevatedWorker>>> = OnceLock::new();
    static CMD_SEQ: AtomicU64 = AtomicU64::new(1);

    fn shell_escape(arg: &str) -> String {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }

    fn is_wsl() -> bool {
        std::env::var("WSL_DISTRO_NAME").is_ok()
            || std::fs::read_to_string("/proc/version")
                .map(|v| v.to_lowercase().contains("microsoft"))
                .unwrap_or(false)
    }

    fn spawn_worker() -> Result<ElevatedWorker, std::io::Error> {
        let program = if is_wsl() {
            if std::path::Path::new("/usr/bin/sudo").exists() {
                "/usr/bin/sudo"
            } else {
                "sudo"
            }
        } else if std::path::Path::new("/usr/bin/pkexec").exists() {
            "/usr/bin/pkexec"
        } else {
            "pkexec"
        };

        let mut child = Command::new(program)
            .args(&["/bin/sh", "-s"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Other, "No stdin on elevated worker"))?;
        let stdout_pipe = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Other, "No stdout on elevated worker"))?;
        let mut stdout = BufReader::new(stdout_pipe);

        // Verify authentication succeeded immediately via handshake
        stdin.write_all(b"echo __ENVKU_WORKER_READY__\n")?;
        stdin.flush()?;

        let mut line = String::new();
        loop {
            line.clear();
            let n = stdout.read_line(&mut line)?;
            if n == 0 {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "Autentikasi administrator dibatalkan atau gagal.",
                ));
            }
            if line.trim() == "__ENVKU_WORKER_READY__" {
                break;
            }
        }

        Ok(ElevatedWorker {
            child,
            stdin,
            stdout,
        })
    }

    pub fn is_active() -> bool {
        if let Some(lock) = WORKER.get() {
            if let Ok(mut guard) = lock.lock() {
                if let Some(ref mut w) = *guard {
                    return matches!(w.child.try_wait(), Ok(None));
                }
            }
        }
        false
    }

    pub fn init_session() -> Result<(), std::io::Error> {
        let lock = WORKER.get_or_init(|| Mutex::new(None));
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref mut w) = *guard {
            if let Ok(None) = w.child.try_wait() {
                return Ok(());
            }
            *guard = None;
        }
        let worker = spawn_worker()?;
        *guard = Some(worker);
        Ok(())
    }

    pub fn run_command(args: &[&str]) -> Result<Output, std::io::Error> {
        if args.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Empty command",
            ));
        }

        let lock = WORKER.get_or_init(|| Mutex::new(None));
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());

        // Ensure worker is alive
        let needs_spawn = match *guard {
            Some(ref mut w) => !matches!(w.child.try_wait(), Ok(None)),
            None => true,
        };
        if needs_spawn {
            *guard = Some(spawn_worker()?);
        }

        let worker = guard.as_mut().unwrap();
        let seq = CMD_SEQ.fetch_add(1, Ordering::SeqCst);
        let marker_prefix = format!("__ENVKU_DONE_{}_", seq);

        let escaped_cmd: String = args
            .iter()
            .map(|a| shell_escape(a))
            .collect::<Vec<_>>()
            .join(" ");

        let script = format!(
            "{{ {}; }} 2>&1\nprintf '\\n{}%d__\\n' $?\n",
            escaped_cmd, marker_prefix
        );

        if let Err(e) = worker.stdin.write_all(script.as_bytes()).and_then(|_| worker.stdin.flush()) {
            *guard = None;
            return Err(e);
        }

        let mut output_bytes = Vec::new();
        let mut line = String::new();
        let exit_code: i32;

        loop {
            line.clear();
            match worker.stdout.read_line(&mut line) {
                Ok(0) => {
                    *guard = None;
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::BrokenPipe,
                        "Elevated worker terminated unexpectedly",
                    ));
                }
                Ok(_) => {
                    let trimmed = line.trim();
                    if let Some(rest) = trimmed.strip_prefix(&marker_prefix) {
                        if let Some(code_str) = rest.strip_suffix("__") {
                            exit_code = code_str.parse::<i32>().unwrap_or(1);
                            break;
                        }
                    }
                    output_bytes.extend_from_slice(line.as_bytes());
                }
                Err(e) => {
                    *guard = None;
                    return Err(e);
                }
            }
        }

        let stderr_bytes = if exit_code != 0 {
            output_bytes.clone()
        } else {
            Vec::new()
        };

        Ok(Output {
            status: std::process::ExitStatus::from_raw(exit_code << 8),
            stdout: output_bytes,
            stderr: stderr_bytes,
        })
    }
}

pub fn is_elevated_session_active() -> bool {
    #[cfg(target_os = "linux")]
    {
        let is_root = std::process::Command::new("id")
            .arg("-u")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
            .unwrap_or(false);
        is_root || linux_elevated::is_active()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

pub fn init_elevated_session() {
    #[cfg(target_os = "linux")]
    {
        let is_root = std::process::Command::new("id")
            .arg("-u")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
            .unwrap_or(false);
        if !is_root {
            let _ = linux_elevated::init_session();
        }
    }
}

pub fn execute_elevated_command(args: &[&str]) -> Result<std::process::Output, std::io::Error> {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new(args[0]);
        cmd.args(&args[1..]);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        cmd.output()
    }

    #[cfg(target_os = "linux")]
    {
        // 1. Check if we are already root
        let is_root = std::process::Command::new("id")
            .arg("-u")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
            .unwrap_or(false);

        if is_root {
            let mut cmd = Command::new(args[0]);
            cmd.args(&args[1..]);
            return cmd.output();
        }

        // 2. Use persistent elevated root worker (prompts only once per app session)
        linux_elevated::run_command(args)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let mut cmd = Command::new(args[0]);
        cmd.args(&args[1..]);
        cmd.output()
    }
}

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            use tauri::Manager;
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            use tauri::Manager;
            if let Some(webview_window) = app.get_webview_window("main") {
                let _ = webview_window.clear_all_browsing_data();
            }
            if let Some(splash_window) = app.get_webview_window("splashscreen") {
                let _ = splash_window.clear_all_browsing_data();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet, 
            config::get_server_dir,
            commands::env::check_and_init_environment,
            commands::env::check_directories_exist,
            commands::env::open_terminal,
            commands::env::create_desktop_shortcut,
            commands::env::uninstall_envku,
            commands::downloader::download_and_extract,
            commands::downloader::delete_component,
            commands::services::check_service_installed,
            commands::services::control_service,
            commands::services::install_service,
            commands::services::ping_port,
            commands::services::clear_redis_cache,
            commands::services::get_detailed_services_status,
            commands::services::get_managed_ports,
            commands::services::scan_custom_port,
            commands::services::terminate_port_pid,
            commands::projects::add_project,
            commands::projects::create_laravel_project,
            commands::projects::optimize_laravel_project,
            commands::projects::edit_project,
            commands::projects::delete_project,
            commands::projects::get_virtual_hosts,
            commands::php::switch_php_version,
            commands::php::get_active_php_version,
            commands::php::get_php_extensions,
            commands::php::toggle_php_extension,
            commands::node::get_nvm_versions,
            commands::node::switch_node_version,
            commands::node::install_node_version,
            commands::node::install_nvm,
            commands::common::select_directory,
            commands::common::open_in_browser,
            commands::common::close_splashscreen,
            commands::pre_flight::check_pre_flight,
            commands::pre_flight::resolve_port_conflict,
            commands::database::db_sync_overview,
            commands::database::db_create_database,
            commands::database::db_drop_database,
            commands::database::db_create_user,
            commands::database::db_update_user,
            commands::database::db_rename_database,
            commands::database::db_get_env_snippet,
            commands::database::db_assign_database_user,
            commands::database::db_drop_user,
            commands::database::db_update_admin_password,
            commands::database::db_export_sql,
            commands::database::db_import_sql,
            commands::database::db_open_phpmyadmin_sso,
            commands::git::git_get_status,
            commands::git::git_save_config,
            commands::git::git_generate_ssh_key
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
