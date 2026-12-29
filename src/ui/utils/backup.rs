use crate::config::constants;
use crate::config::StyleConfig;
use anyhow::{Context, Result};
use chrono::Local;
use std::fs;
use std::path::{Path, PathBuf};

const TIMESTAMP_FORMAT: &str = "%Y-%m-%d_%H-%M-%S";

fn expand_tilde(path_str: &str) -> PathBuf {
    if let Some(stripped) = path_str.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(stripped);
        }
    } else if path_str == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    }
    PathBuf::from(path_str)
}

/// Folder that backups are taken from and restored to, plus the main config file in it.
fn get_config_root() -> Result<(PathBuf, PathBuf)> {
    let config_path = std::path::absolute(crate::parser::get_config_path()?)?;
    let root = config_path
        .parent()
        .context("Config path has no parent folder")?
        .to_path_buf();
    Ok((root, config_path))
}

/// A config file directly in $HOME or ~/.config must not make us copy everything next to it.
fn is_shared_dir(dir: &Path) -> bool {
    [dirs::home_dir(), dirs::config_dir()]
        .iter()
        .flatten()
        .any(|d| d.starts_with(dir))
}

pub fn get_backup_root(config: Option<&StyleConfig>) -> Result<PathBuf> {
    // 1. Check CLI/Env override
    if let Ok(env_path) = std::env::var("HYPRKCS_BACKUP_PATH") {
        return Ok(expand_tilde(&env_path));
    }

    // 2. Check Config setting
    if let Some(cfg) = config {
        if let Some(alt_path) = &cfg.alternative_backup_path {
            if !alt_path.trim().is_empty() {
                return Ok(expand_tilde(alt_path));
            }
        }
        // If config is provided but no alt path, fall through to default
    } else {
        // Only load if not provided
        let cfg = StyleConfig::load();
        if let Some(alt_path) = cfg.alternative_backup_path {
            if !alt_path.trim().is_empty() {
                return Ok(expand_tilde(&alt_path));
            }
        }
    }

    // 3. Default: next to the config
    let (config_root, _) = get_config_root()?;
    if is_shared_dir(&config_root) {
        let config_dir = dirs::config_dir().context("Could not find config directory")?;
        return Ok(config_dir
            .join(constants::HYPRKCS_DIR)
            .join(constants::BACKUP_DIR));
    }
    Ok(config_root.join(constants::BACKUP_DIR))
}

/// Whether a folder name is one we generate: `2026-01-26_12-00-01`, the same with a `-1` suffix,
/// or the unix timestamp used by old versions.
fn is_backup_name(name: &str) -> bool {
    let is_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if name.len() >= 9 && is_digits(name) {
        return true;
    }
    let (Some(stamp), Some(suffix)) = (name.get(..19), name.get(19..)) else {
        return false;
    };
    chrono::NaiveDateTime::parse_from_str(stamp, TIMESTAMP_FORMAT).is_ok()
        && (suffix.is_empty() || suffix.strip_prefix('-').is_some_and(is_digits))
}

/// Call this before changing the config, so the backup holds the state to go back to.
pub fn perform_backup(force: bool) -> Result<String> {
    let config = StyleConfig::load();

    if !force && !config.auto_backup {
        return Ok("Auto-backup disabled".to_string());
    }

    let (count, name) = create_backup(&config)?;
    prune_if_enabled(&config);

    Ok(format!("Backed up {} files to {}", count, name))
}

pub fn backup_before_edit(overlay: &libadwaita::ToastOverlay) -> bool {
    if let Err(e) = perform_backup(false) {
        let message = gtk4::glib::markup_escape_text(&format!("Auto-backup failed: {e}"));
        overlay.add_toast(libadwaita::Toast::new(&message));
        return false;
    }
    true
}

/// Copies the config into a new backup folder. Fails if any file could not be copied.
fn create_backup(config: &StyleConfig) -> Result<(usize, String)> {
    let (config_root, config_path) = get_config_root()?;
    let backup_root = std::path::absolute(get_backup_root(Some(config))?)?;
    fs::create_dir_all(&backup_root)?;

    let timestamp = Local::now().format(TIMESTAMP_FORMAT).to_string();
    let mut name = timestamp.clone();
    let mut suffix = 0;
    // Two backups in the same second must not be merged into one folder
    while let Err(e) = fs::create_dir(backup_root.join(&name)) {
        if e.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(e.into());
        }
        suffix += 1;
        name = format!("{}-{}", timestamp, suffix);
    }
    let dest_root = backup_root.join(&name);

    let mut count = 0;
    let mut errors = Vec::new();

    fn backup_recursive(
        current_dir: &Path,
        dest_dir: &Path,
        backup_root: &Path,
        count: &mut usize,
        errors: &mut Vec<String>,
    ) {
        let entries = match fs::read_dir(current_dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => {
                errors.push(format!("Failed to read {:?}: {}", current_dir, e));
                return;
            }
        };

        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    errors.push(format!("Failed to read {:?}: {}", current_dir, e));
                    continue;
                }
            };
            let path = entry.path();
            let file_name = entry.file_name();
            let file_name_str = file_name.to_string_lossy();

            // Skip backups and hidden files/directories (like .git)
            if file_name == constants::BACKUP_DIR
                || file_name_str.starts_with('.')
                || path == backup_root
                || (current_dir == backup_root && is_backup_name(&file_name_str))
            {
                continue;
            }

            // Dangling symlink, there is nothing to save
            if !path.exists() {
                continue;
            }

            let dest = dest_dir.join(&file_name);
            if path.is_dir() {
                backup_recursive(&path, &dest, backup_root, count, errors);
            } else if let Err(e) = copy_file(&path, &dest) {
                errors.push(format!("Failed to backup {:?}: {}", path, e));
            } else {
                *count += 1;
            }
        }
    }

    if is_shared_dir(&config_root) {
        if let Some(file_name) = config_path.file_name().filter(|_| config_path.exists()) {
            match copy_file(&config_path, &dest_root.join(file_name)) {
                Ok(()) => count += 1,
                Err(e) => errors.push(format!("Failed to backup {:?}: {}", config_path, e)),
            }
        }
    } else {
        backup_recursive(
            &config_root,
            &dest_root,
            &backup_root,
            &mut count,
            &mut errors,
        );
    }

    if !errors.is_empty() {
        for err in &errors {
            eprintln!("{}", err);
        }
        anyhow::bail!(
            "{} files could not be backed up ({})",
            errors.len(),
            errors[0]
        );
    }

    Ok((count, name))
}

fn copy_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(from, to).map(|_| ())
}

fn prune_if_enabled(config: &StyleConfig) {
    if !config.max_backups_enabled {
        return;
    }
    let max_count = config.max_backups_count.max(1) as usize;
    if let Err(e) = get_backup_root(Some(config)).and_then(|root| prune_backups(&root, max_count)) {
        eprintln!("Failed to prune backups: {}", e);
    }
}

/// Backs up the current files first, so a restore can be undone.
pub fn restore_backup(backup_path: &Path) -> Result<String> {
    if !backup_path.exists() || !backup_path.is_dir() {
        return Err(anyhow::anyhow!("Invalid backup path"));
    }

    let (hypr_dir, _) = get_config_root()?;

    let config = StyleConfig::load();
    let (_, saved_as) =
        create_backup(&config).context("Nothing restored, could not save the current files")?;

    let mut restored_count = 0;
    let mut errors = Vec::new();

    // Helper to recursively walk and restore
    fn restore_recursive(
        current_dir: &Path,
        backup_root: &Path,
        target_root: &Path,
        count: &mut i32,
        errors: &mut Vec<String>,
    ) -> Result<()> {
        for entry in fs::read_dir(current_dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_name = entry.file_name();
            let file_name_str = file_name.to_string_lossy();

            // Skip hidden files/directories
            if file_name_str.starts_with('.') {
                continue;
            }

            if path.is_dir() {
                restore_recursive(&path, backup_root, target_root, count, errors)?;
            } else if let Ok(rel_path) = path.strip_prefix(backup_root) {
                let dest = target_root.join(rel_path);

                if let Some(parent) = dest.parent() {
                    if let Err(e) = fs::create_dir_all(parent) {
                        errors.push(format!("Failed to create dir {:?}: {}", parent, e));
                        continue;
                    }
                }

                if let Err(e) = fs::copy(&path, &dest) {
                    errors.push(format!("Failed to copy {:?} to {:?}: {}", path, dest, e));
                } else {
                    *count += 1;
                }
            }
        }
        Ok(())
    }

    if let Err(e) = restore_recursive(
        backup_path,
        backup_path,
        &hypr_dir,
        &mut restored_count,
        &mut errors,
    ) {
        return Err(anyhow::anyhow!("Restore process encountered error: {}", e));
    }

    crate::parser::invalidate_parser_cache();
    prune_if_enabled(&config);

    if !errors.is_empty() {
        for err in &errors {
            eprintln!("{}", err);
        }
        return Ok(format!(
            "Restored {} files with {} errors",
            restored_count,
            errors.len()
        ));
    }

    Ok(format!(
        "Restored {} files successfully, previous files saved as {}",
        restored_count, saved_as
    ))
}

use similar::{ChangeTag, TextDiff};

pub fn generate_diff(backup_path: &Path) -> Result<String> {
    let (hypr_dir, _) = get_config_root()?;

    let mut diff_output = String::new();
    let mut errors = Vec::new();

    fn diff_recursive(
        current_backup_dir: &Path,
        backup_root: &Path,
        hypr_root: &Path,
        output: &mut String,
        _errors: &mut Vec<String>,
    ) -> Result<()> {
        for entry in fs::read_dir(current_backup_dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_name = entry.file_name();
            let file_name_str = file_name.to_string_lossy();

            if file_name_str.starts_with('.') {
                continue;
            }

            if path.is_dir() {
                diff_recursive(&path, backup_root, hypr_root, output, _errors)?;
            } else if let Ok(rel_path) = path.strip_prefix(backup_root) {
                let current_file = hypr_root.join(rel_path);
                let backup_content = fs::read_to_string(&path).unwrap_or_default();
                let current_content = if current_file.exists() {
                    fs::read_to_string(&current_file).unwrap_or_default()
                } else {
                    String::new()
                };

                if backup_content != current_content {
                    output.push_str(&format!("--- {:?}\n", rel_path));
                    output.push_str(&format!("+++ {:?}\n", rel_path));

                    let diff = TextDiff::from_lines(&current_content, &backup_content);
                    for change in diff.iter_all_changes() {
                        let sign = match change.tag() {
                            ChangeTag::Delete => "-",
                            ChangeTag::Insert => "+",
                            ChangeTag::Equal => " ",
                        };
                        output.push_str(&format!("{}{}", sign, change));
                    }
                    output.push('\n');
                }
            }
        }
        Ok(())
    }

    diff_recursive(
        backup_path,
        backup_path,
        &hypr_dir,
        &mut diff_output,
        &mut errors,
    )?;

    if diff_output.is_empty() {
        return Ok("No differences found.".to_string());
    }

    Ok(diff_output)
}

pub fn list_backups(config: Option<&StyleConfig>) -> Result<Vec<PathBuf>> {
    let backup_root = get_backup_root(config)?;

    if !backup_root.exists() {
        return Ok(Vec::new());
    }

    let mut entries: Vec<PathBuf> = fs::read_dir(backup_root)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();

    // Sort newest first (descending)
    entries.sort_by(|a, b| b.cmp(a));

    Ok(entries)
}

fn prune_backups(backup_root: &Path, max_count: usize) -> Result<()> {
    if !backup_root.exists() {
        return Ok(());
    }

    let mut entries: Vec<PathBuf> = fs::read_dir(backup_root)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        // The folder can be shared with other things, never delete those
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| is_backup_name(&n.to_string_lossy()))
        })
        .collect();

    // Sort by name (which is timestamp, so lexicographical sort works for ISO-like dates)
    // Oldest first.
    entries.sort();

    if entries.len() > max_count {
        let to_remove = entries.len() - max_count;
        for path in entries.iter().take(to_remove) {
            if let Err(e) = fs::remove_dir_all(path) {
                eprintln!("Failed to remove old backup {:?}: {}", path, e);
            }
        }
    }

    Ok(())
}
