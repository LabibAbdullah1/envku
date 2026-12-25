#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process::Command;

/// Mendapatkan base path server (C:\server di Windows, /opt/server di Linux).
pub fn get_server_dir_path() -> PathBuf {
    if let Ok(val) = std::env::var("ENVKU_SERVER_DIR") {
        return PathBuf::from(val);
    }

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok(key) = hkcu.open_subkey("Software\\envku\\Envku") {
            if let Ok(val) = key.get_value::<String, _>("ServerDir") {
                if !val.is_empty() {
                    return PathBuf::from(val);
                }
            }
        }
        PathBuf::from("C:\\server")
    }

    #[cfg(target_os = "linux")]
    {
        PathBuf::from("/opt/server")
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        PathBuf::from("/opt/server")
    }
}

/// Membuat smart shim `php.bat` & `composer.bat` (Windows) atau `php` & `composer` (Linux)
/// yang otomatis membaca file `.envku-php` / `.php-version` dari folder aktif ke atas.
pub fn ensure_php_shim() -> Result<(), String> {
    let server_dir = get_server_dir_path();
    let bin_dir = server_dir.join("bin");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("Gagal membuat folder bin shim ({}): {}", bin_dir.display(), e))?;

    #[cfg(target_os = "windows")]
    {
        let server_str = server_dir.to_string_lossy().to_string();
        let active_php = crate::commands::php::get_active_php_version().unwrap_or_default();
        let global_php_line = if !active_php.is_empty() && active_php != "unknown" {
            format!(
                "if exist \"{}\\php.exe\" set \"TARGET_PHP={}\\php.exe\"",
                server_dir.join(&active_php).display(),
                server_dir.join(&active_php).display()
            )
        } else {
            String::new()
        };

        let php_bat = format!(
r#"@echo off
setlocal enabledelayedexpansion
set "DIR=%CD%"
set "TARGET_PHP="

:find_marker
if exist "!DIR!\.envku-php" (
  set /p RAW_VER=<"!DIR!\.envku-php"
  goto resolve_ver
)
if exist "!DIR!\.php-version" (
  set /p RAW_VER=<"!DIR!\.php-version"
  goto resolve_ver
)
for %%I in ("!DIR!\..") do set "PARENT=%%~fI"
if /I "!PARENT!"=="!DIR!" goto use_global
set "DIR=!PARENT!"
goto find_marker

:resolve_ver
set "RAW_VER=!RAW_VER: =!"
set "RAW_VER=!RAW_VER:.=!"
if /I "!RAW_VER:~0,3!"=="php" (
  set "VER_DIR=!RAW_VER!"
) else (
  set "VER_DIR=php!RAW_VER!"
)
if exist "{server}\!VER_DIR!\php.exe" (
  set "TARGET_PHP={server}\!VER_DIR!\php.exe"
  goto run_php
)

:use_global
{global_line}
if not defined TARGET_PHP (
  for %%V in (php85 php84 php83 php82 php86) do (
    if not defined TARGET_PHP (
      if exist "{server}\%%V\php.exe" set "TARGET_PHP={server}\%%V\php.exe"
    )
  )
)

:run_php
if not defined TARGET_PHP (
  echo [Envku] Biner PHP tidak ditemukan di {server}
  exit /b 1
)
endlocal & "%TARGET_PHP%" %*
"#,
            server = server_str,
            global_line = global_php_line
        );

        let composer_bat = format!(
            "@echo off\r\n\"%~dp0php.bat\" \"{}\\composer\\composer.phar\" %*\r\n",
            server_str
        );

        std::fs::write(bin_dir.join("php.bat"), php_bat)
            .map_err(|e| format!("Gagal menulis php.bat: {}", e))?;
        std::fs::write(bin_dir.join("composer.bat"), composer_bat)
            .map_err(|e| format!("Gagal menulis composer.bat: {}", e))?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        let server_str = server_dir.to_string_lossy().to_string();
        let php_sh = format!(
r#"#!/usr/bin/env bash
DIR="$PWD"
TARGET_PHP=""
while [ "$DIR" != "/" ]; do
  for MARKER in "$DIR/.envku-php" "$DIR/.php-version"; do
    if [ -f "$MARKER" ]; then
      RAW_VER="$(tr -d ' \r\n\t' < "$MARKER" | tr -d '.')"
      case "$RAW_VER" in
        php*) VER_DIR="$RAW_VER" ;;
        *) VER_DIR="php$RAW_VER" ;;
      esac
      if [ -x "{server}/$VER_DIR/bin/php" ]; then
        TARGET_PHP="{server}/$VER_DIR/bin/php"
        break 2
      fi
    fi
  done
  DIR="$(dirname "$DIR")"
done
if [ -z "$TARGET_PHP" ]; then
  TARGET_PHP="$(command -v php || true)"
fi
exec "$TARGET_PHP" "$@"
"#,
            server = server_str
        );
        let php_path = bin_dir.join("php");
        std::fs::write(&php_path, php_sh)
            .map_err(|e| format!("Gagal menulis php shim: {}", e))?;
        if let Ok(meta) = std::fs::metadata(&php_path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(&php_path, perms);
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Ok(())
    }
}

/// Menambahkan daftar path folder biner ke system PATH.
pub fn register_system_paths() -> Result<(), String> {
    let server_dir = get_server_dir_path();
    let _ = ensure_php_shim();

    #[cfg(target_os = "windows")]
    {
        use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ};
        use winreg::RegKey;

        let bin_shim_path = server_dir.join("bin");
        let apache_bin_path = server_dir.join("Apache24").join("bin");
        let composer_path = server_dir.join("composer");
        let mysql_bin_path = server_dir.join("mysql").join("bin");
        let pgsql_bin_path = server_dir.join("pgsql").join("bin");
        let redis_path = server_dir.join("redis");
        let git_cmd_path = server_dir.join("git").join("cmd");

        let mut paths_to_add = Vec::new();
        if bin_shim_path.exists() {
            paths_to_add.push(bin_shim_path.to_string_lossy().to_string());
        }
        if apache_bin_path.exists() {
            paths_to_add.push(apache_bin_path.to_string_lossy().to_string());
        }
        if composer_path.exists() {
            paths_to_add.push(composer_path.to_string_lossy().to_string());
        }
        if mysql_bin_path.exists() {
            paths_to_add.push(mysql_bin_path.to_string_lossy().to_string());
        }
        if pgsql_bin_path.exists() {
            paths_to_add.push(pgsql_bin_path.to_string_lossy().to_string());
        }
        if redis_path.exists() {
            paths_to_add.push(redis_path.to_string_lossy().to_string());
        }
        if git_cmd_path.exists() {
            paths_to_add.push(git_cmd_path.to_string_lossy().to_string());
        }

        if paths_to_add.is_empty() {
            return Ok(());
        }

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let env_key = hklm.open_subkey_with_flags(
            "System\\CurrentControlSet\\Control\\Session Manager\\Environment",
            KEY_READ | KEY_ALL_ACCESS
        ).map_err(|e| format!("Gagal membuka registry PATH System: {}. Pastikan dijalankan sebagai Administrator.", e))?;

        let path_val: String = env_key.get_value("Path").unwrap_or_default();
        let existing_paths: Vec<String> = path_val.split(';').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        let mut updated_paths = existing_paths.clone();
        let mut changed = false;

        let bin_lower = bin_shim_path.to_string_lossy().to_lowercase();
        for path in paths_to_add {
            let path_lower = path.to_lowercase();
            let already_exists = updated_paths.iter().any(|p| p.to_lowercase() == path_lower);
            if !already_exists {
                if path_lower == bin_lower {
                    // Letakkan C:\server\bin PALING DEPAN agar shim per-folder mengoverride PHP global
                    updated_paths.insert(0, path);
                } else {
                    updated_paths.push(path);
                }
                changed = true;
            }
        }
        // Pastikan C:\server\bin selalu berada sebelum folder C:\server\phpXX
        if let Some(bin_idx) = updated_paths.iter().position(|p| p.to_lowercase() == bin_lower) {
            if bin_idx > 0 {
                let entry = updated_paths.remove(bin_idx);
                updated_paths.insert(0, entry);
                changed = true;
            }
        }

        if changed {
            let new_path_val = updated_paths.join(";");
            env_key.set_value("Path", &new_path_val)
                .map_err(|e| format!("Gagal menulis PATH baru ke registry System: {}", e))?;

            // Refresh environment
            let _ = crate::create_hidden_command("powershell.exe")
                .args(&[
                    "-Command",
                    "$signature = @'\n[DllImport(\"user32.dll\", SetLastError = true, CharSet = CharSet.Auto)]\npublic static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, IntPtr wParam, string lParam, uint fuFlags, uint uTimeout, out IntPtr lpdwResult);\n'@\n$type = Add-Type -MemberDefinition $signature -Name \"Win32\" -Namespace \"Env\" -PassThru\n$type::SendMessageTimeout(0xffff, 0x001A, 0, \"Environment\", 2, 2000, [ref][IntPtr]::Zero) | Out-Null"
                ])
                .output();
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        // Di Linux, kita tambahkan '/opt/server/bin' ke dalam shell startup files (~/.bashrc dan ~/.zshrc)
        let home = std::env::var("HOME").map_err(|e| format!("Gagal mendapatkan HOME dir: {}", e))?;
        let bin_path = server_dir.join("bin");
        let path_line = format!("export PATH=\"{}:$PATH\"", bin_path.to_string_lossy());
        
        let shell_files = vec![
            format!("{}/.bashrc", home),
            format!("{}/.zshrc", home),
            format!("{}/.profile", home),
        ];

        for file_path in shell_files {
            let path = Path::new(&file_path);
            if path.exists() {
                let content = fs::read_to_string(path).unwrap_or_default();
                if !content.contains(&bin_path.to_string_lossy().to_string()) {
                    let mut file_content = content;
                    if !file_content.ends_with('\n') && !file_content.is_empty() {
                        file_content.push('\n');
                    }
                    file_content.push_str("\n# Added by Envku\n");
                    file_content.push_str(&path_line);
                    file_content.push('\n');
                    let _ = fs::write(path, file_content);
                }
            }
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Ok(())
    }
}

/// Helper untuk mengaktifkan versi PHP tertentu melalui link simbolik di Linux.
#[cfg(target_os = "linux")]
pub fn set_php_symlink(php_version_dir: &str) -> Result<(), String> {
    let server_dir = get_server_dir_path();
    let bin_dir = server_dir.join("bin");
    let target_php_bin = server_dir.join(php_version_dir).join("bin").join("php");
    let symlink_php_bin = bin_dir.join("php");

    // Pastikan folder bin ada
    if !bin_dir.exists() {
        fs::create_dir_all(&bin_dir)
            .map_err(|e| format!("Gagal membuat direktori bin: {}", e))?;
    }

    // Hapus symlink lama jika ada
    if symlink_php_bin.exists() || symlink_php_bin.is_symlink() {
        let _ = fs::remove_file(&symlink_php_bin);
    }

    if target_php_bin.exists() {
        // Buat symlink baru
        std::os::unix::fs::symlink(&target_php_bin, &symlink_php_bin)
            .map_err(|e| format!("Gagal membuat symlink PHP: {}", e))?;

        let ln_php = format!(
            "ln -sf \"{}\" /usr/local/bin/php",
            symlink_php_bin.to_string_lossy()
        );
        let _ = crate::execute_elevated_command(&["sh", "-c", &ln_php]);
    }

    // Buat juga wrapper & symlink global untuk Composer jika ada (meskipun PHP di-install belakangan)
    let target_composer = server_dir.join("composer").join("composer.phar");
    let symlink_composer = bin_dir.join("composer");
    if target_composer.exists() {
        let _ = Command::new("chmod")
            .args(&["+x", &target_composer.to_string_lossy()])
            .status();

        if symlink_composer.exists() || symlink_composer.is_symlink() {
            let _ = fs::remove_file(&symlink_composer);
        }

        let php_exec = if symlink_php_bin.exists() {
            symlink_php_bin.to_string_lossy().to_string()
        } else {
            "php".to_string()
        };
        let wrapper_content = format!(
            "#!/bin/sh\nexec \"{}\" \"{}\" \"$@\"\n",
            php_exec,
            target_composer.to_string_lossy()
        );
        fs::write(&symlink_composer, wrapper_content)
            .map_err(|e| format!("Gagal menulis wrapper composer: {}", e))?;

        // Set execute permission
        let _ = Command::new("chmod")
            .args(&["+x", &symlink_composer.to_string_lossy()])
            .status();

        let ln_composer = format!(
            "chmod +x \"{0}\" \"{1}\" && ln -sf \"{1}\" /usr/local/bin/composer",
            target_composer.to_string_lossy(),
            symlink_composer.to_string_lossy()
        );
        let _ = crate::execute_elevated_command(&["sh", "-c", &ln_composer]);
    }
    
    Ok(())
}
