use crate::config::get_server_dir_path;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitStatus {
    pub installed: bool,
    pub source: String, // "envku" | "system" | "none"
    pub version: String,
    pub path: String,
    pub user_name: String,
    pub user_email: String,
    pub default_branch: String,
    pub autocrlf: String,
    pub core_editor: String,
    pub ssh_key_exists: bool,
    pub ssh_public_key: String,
    pub ssh_key_path: String,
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

fn find_git_binary() -> Option<(PathBuf, String)> {
    let server_dir = get_server_dir_path();

    #[cfg(target_os = "windows")]
    {
        let envku_git = server_dir.join("git").join("cmd").join("git.exe");
        let sys_candidates = [
            PathBuf::from("C:\\Program Files\\Git\\cmd\\git.exe"),
            PathBuf::from("C:\\Program Files (x86)\\Git\\cmd\\git.exe"),
        ];

        // Cek git di PATH sistem terlebih dahulu
        if let Ok(out) = make_cmd(Path::new("git")).arg("--version").output() {
            if out.status.success() {
                if envku_git.exists() {
                    if let Ok(where_out) = make_cmd(Path::new("where")).arg("git").output() {
                        let first_line = String::from_utf8_lossy(&where_out.stdout)
                            .lines()
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if !first_line.is_empty() {
                            let src = if first_line
                                .to_lowercase()
                                .starts_with(&server_dir.to_string_lossy().to_lowercase())
                            {
                                "envku"
                            } else {
                                "system"
                            };
                            return Some((PathBuf::from(first_line), src.to_string()));
                        }
                    }
                }
                return Some((PathBuf::from("git"), "system".to_string()));
            }
        }

        for candidate in &sys_candidates {
            if candidate.exists() {
                return Some((candidate.clone(), "system".to_string()));
            }
        }

        if envku_git.exists() {
            return Some((envku_git, "envku".to_string()));
        }
        None
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(out) = make_cmd(Path::new("git")).arg("--version").output() {
            if out.status.success() {
                return Some((PathBuf::from("git"), "system".to_string()));
            }
        }
        let usr_git = PathBuf::from("/usr/bin/git");
        if usr_git.exists() {
            return Some((usr_git, "system".to_string()));
        }
        None
    }
}

fn find_ssh_keygen_binary() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let server_dir = get_server_dir_path();
        let envku_keygen = server_dir
            .join("git")
            .join("usr")
            .join("bin")
            .join("ssh-keygen.exe");
        let win_builtin = PathBuf::from("C:\\Windows\\System32\\OpenSSH\\ssh-keygen.exe");
        let git_sys_keygen = PathBuf::from("C:\\Program Files\\Git\\usr\\bin\\ssh-keygen.exe");
        if win_builtin.exists() {
            win_builtin
        } else if envku_keygen.exists() {
            envku_keygen
        } else if git_sys_keygen.exists() {
            git_sys_keygen
        } else {
            PathBuf::from("ssh-keygen")
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        PathBuf::from("ssh-keygen")
    }
}

fn ssh_dir_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\Default".to_string());
        PathBuf::from(home).join(".ssh")
    }

    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
        PathBuf::from(home).join(".ssh")
    }
}

fn read_git_config(git_bin: &Path, key: &str) -> String {
    make_cmd(git_bin)
        .args(&["config", "--global", "--get", key])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn set_git_config(git_bin: &Path, key: &str, value: &str) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        let _ = make_cmd(git_bin)
            .args(&["config", "--global", "--unset", key])
            .output();
        return Ok(());
    }
    let out = make_cmd(git_bin)
        .args(&["config", "--global", key, trimmed])
        .output()
        .map_err(|e| format!("Gagal menjalankan git config {}: {}", key, e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("Gagal menyimpan konfigurasi '{}'.", key)
        } else {
            err
        });
    }
    Ok(())
}

#[tauri::command]
pub async fn git_get_status() -> Result<GitStatus, String> {
    tokio::task::spawn_blocking(|| {
        let ssh_dir = ssh_dir_path();
        let pub_key_path = ssh_dir.join("id_ed25519.pub");
        let ssh_key_exists = pub_key_path.exists();
        let ssh_public_key = if ssh_key_exists {
            fs::read_to_string(&pub_key_path)
                .unwrap_or_default()
                .trim()
                .to_string()
        } else {
            String::new()
        };

        let found = find_git_binary();
        if let Some((git_bin, source)) = found {
            let version = make_cmd(&git_bin)
                .arg("--version")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();

            let user_name = read_git_config(&git_bin, "user.name");
            let user_email = read_git_config(&git_bin, "user.email");
            let default_branch = read_git_config(&git_bin, "init.defaultBranch");
            let autocrlf = read_git_config(&git_bin, "core.autocrlf");
            let core_editor = read_git_config(&git_bin, "core.editor");

            Ok(GitStatus {
                installed: true,
                source,
                version,
                path: git_bin.to_string_lossy().to_string(),
                user_name,
                user_email,
                default_branch: if default_branch.is_empty() {
                    "main".to_string()
                } else {
                    default_branch
                },
                autocrlf: if autocrlf.is_empty() {
                    if cfg!(target_os = "windows") {
                        "true".to_string()
                    } else {
                        "input".to_string()
                    }
                } else {
                    autocrlf
                },
                core_editor,
                ssh_key_exists,
                ssh_public_key,
                ssh_key_path: pub_key_path.to_string_lossy().to_string(),
            })
        } else {
            Ok(GitStatus {
                installed: false,
                source: "none".to_string(),
                version: String::new(),
                path: String::new(),
                user_name: String::new(),
                user_email: String::new(),
                default_branch: "main".to_string(),
                autocrlf: if cfg!(target_os = "windows") {
                    "true".to_string()
                } else {
                    "input".to_string()
                },
                core_editor: String::new(),
                ssh_key_exists,
                ssh_public_key,
                ssh_key_path: pub_key_path.to_string_lossy().to_string(),
            })
        }
    })
    .await
    .map_err(|e| format!("Gagal membaca status Git: {}", e))?
}

#[tauri::command]
pub async fn git_save_config(
    user_name: String,
    user_email: String,
    default_branch: String,
    autocrlf: String,
    core_editor: String,
) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let name_clean = user_name.trim();
        let email_clean = user_email.trim();
        if name_clean.is_empty() {
            return Err("Nama developer (user.name) wajib diisi.".to_string());
        }
        if email_clean.is_empty() || !email_clean.contains('@') || !email_clean.contains('.') {
            return Err("Masukkan alamat email yang valid untuk user.email.".to_string());
        }

        let (git_bin, _) = find_git_binary().ok_or_else(|| {
            "Git belum terpasang. Silakan pasang Git terlebih dahulu di tab Downloader.".to_string()
        })?;

        let branch_clean = if default_branch.trim().is_empty() {
            "main"
        } else {
            default_branch.trim()
        };
        let autocrlf_clean = match autocrlf.trim() {
            "true" | "input" | "false" => autocrlf.trim(),
            _ => if cfg!(target_os = "windows") { "true" } else { "input" },
        };

        set_git_config(&git_bin, "user.name", name_clean)?;
        set_git_config(&git_bin, "user.email", email_clean)?;
        set_git_config(&git_bin, "init.defaultBranch", branch_clean)?;
        set_git_config(&git_bin, "core.autocrlf", autocrlf_clean)?;
        set_git_config(&git_bin, "core.editor", core_editor.trim())?;

        Ok("Konfigurasi global Git berhasil disimpan!".to_string())
    })
    .await
    .map_err(|e| format!("Gagal menyimpan konfigurasi Git: {}", e))?
}

#[tauri::command]
pub async fn git_generate_ssh_key(email: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || {
        let email_clean = email.trim();
        if email_clean.is_empty() || !email_clean.contains('@') {
            return Err("Masukkan email yang valid sebelum membuat SSH key.".to_string());
        }

        let ssh_dir = ssh_dir_path();
        fs::create_dir_all(&ssh_dir)
            .map_err(|e| format!("Gagal membuat folder ~/.ssh: {}", e))?;

        let key_path = ssh_dir.join("id_ed25519");
        let pub_path = ssh_dir.join("id_ed25519.pub");

        if pub_path.exists() {
            return fs::read_to_string(&pub_path)
                .map(|s| s.trim().to_string())
                .map_err(|e| format!("Gagal membaca SSH public key yang sudah ada: {}", e));
        }

        let keygen = find_ssh_keygen_binary();
        let out = make_cmd(&keygen)
            .args(&[
                "-t",
                "ed25519",
                "-C",
                email_clean,
                "-N",
                "",
                "-f",
                &key_path.to_string_lossy(),
            ])
            .output()
            .map_err(|e| format!("Gagal menjalankan ssh-keygen: {}", e))?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                "Gagal membuat SSH key ed25519.".to_string()
            } else {
                err
            });
        }

        fs::read_to_string(&pub_path)
            .map(|s| s.trim().to_string())
            .map_err(|e| format!("SSH key dibuat, tetapi gagal membaca file .pub: {}", e))
    })
    .await
    .map_err(|e| format!("Gagal membuat SSH key: {}", e))?
}
