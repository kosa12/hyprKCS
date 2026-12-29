use hyprKCS::ui::utils::backup::*;
use std::fs;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

static ENV_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

fn lock_env() -> std::sync::MutexGuard<'static, ()> {
    match ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

struct TempConfigDir {
    path: PathBuf,
}

impl TempConfigDir {
    fn new() -> Self {
        let mut path = std::env::temp_dir();
        let dirname = format!(
            "hyprkcs_test_config_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        path.push(dirname);
        fs::create_dir_all(&path).expect("Failed to create temp config dir");
        std::env::set_var("XDG_CONFIG_HOME", &path);
        hyprKCS::config::StyleConfig::invalidate_cache();
        Self { path }
    }

    fn hypr_dir(&self) -> PathBuf {
        self.path.join("hypr")
    }

    fn backup_dir(&self) -> PathBuf {
        self.hypr_dir().join("backups")
    }
}

impl Drop for TempConfigDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn test_backup_and_restore() {
    let _guard = lock_env();
    let temp = TempConfigDir::new();

    let hypr_dir = temp.hypr_dir();
    fs::create_dir_all(&hypr_dir).unwrap();

    let conf_path = hypr_dir.join("hyprland.conf");
    fs::write(&conf_path, "bind = SUPER, Q, exec, kitty").unwrap();

    let sub_dir = hypr_dir.join("configs");
    fs::create_dir_all(&sub_dir).unwrap();
    fs::write(sub_dir.join("other.conf"), "source = something").unwrap();

    let result = perform_backup(true).expect("Backup failed");
    assert!(result.contains("Backed up 2 files"));

    let backups = list_backups(None).expect("Failed to list backups");
    assert_eq!(backups.len(), 1);
    let backup_path = &backups[0];

    fs::write(&conf_path, "modified").unwrap();

    let restore_result = restore_backup(backup_path).expect("Restore failed");
    assert!(restore_result.contains("Restored 2 files successfully"));

    let restored_content = fs::read_to_string(&conf_path).unwrap();
    assert_eq!(restored_content, "bind = SUPER, Q, exec, kitty");
}

#[test]
fn test_prune_backups() {
    let _guard = lock_env();
    let temp = TempConfigDir::new();
    let backup_root = temp.backup_dir();
    fs::create_dir_all(&backup_root).unwrap();

    for i in 1..=5 {
        let dir = backup_root.join(format!("2026-01-26_12-00-0{}", i));
        fs::create_dir_all(dir).unwrap();
        let timestamp_dir = backup_root.join(format!("2026-01-26_12-00-0{}", i));
        fs::write(timestamp_dir.join("hyprland.conf"), "test").unwrap();
    }

    let hyprkcs_dir = temp.path.join("hyprkcs");
    fs::create_dir_all(&hyprkcs_dir).unwrap();
    fs::write(
        hyprkcs_dir.join("hyprkcs.conf"),
        "maxBackupsEnabled = true\nmaxBackupsCount = 3\nautoBackup = true",
    )
    .unwrap();

    fs::create_dir_all(temp.hypr_dir()).unwrap();
    fs::write(temp.hypr_dir().join("hyprland.conf"), "test").unwrap();

    perform_backup(false).expect("Backup failed");

    let backups = list_backups(None).expect("Failed to list backups");
    assert_eq!(backups.len(), 3);
}

#[test]
fn test_generate_diff() {
    let _guard = lock_env();
    let temp = TempConfigDir::new();
    let hypr_dir = temp.hypr_dir();
    fs::create_dir_all(&hypr_dir).unwrap();

    let conf_path = hypr_dir.join("hyprland.conf");
    fs::write(&conf_path, "line1\nline2\n").unwrap();

    perform_backup(true).unwrap();
    let backups = list_backups(None).unwrap();
    let backup_path = &backups[0];

    fs::write(&conf_path, "line1\nline2 modified\nline3\n").unwrap();

    let diff = generate_diff(backup_path).expect("Failed to generate diff");

    assert!(diff.contains("-line2 modified"));
    assert!(diff.contains("+line2"));
    assert!(diff.contains("-line3"));
}

/// Sets HYPRKCS_CONFIG and clears it again, also when the test fails.
struct ConfigOverride;

impl ConfigOverride {
    fn new(path: &std::path::Path) -> Self {
        std::env::set_var("HYPRKCS_CONFIG", path);
        Self
    }
}

impl Drop for ConfigOverride {
    fn drop(&mut self) {
        std::env::remove_var("HYPRKCS_CONFIG");
    }
}

#[test]
fn test_custom_config_path_leaves_default_folder_alone() {
    let _guard = lock_env();
    let temp = TempConfigDir::new();
    fs::create_dir_all(temp.hypr_dir()).unwrap();
    let real = temp.hypr_dir().join("hyprland.conf");
    fs::write(&real, "real").unwrap();

    let custom_dir = temp.path.join("custom");
    fs::create_dir_all(&custom_dir).unwrap();
    let custom = custom_dir.join("hyprland.conf");
    fs::write(&custom, "custom").unwrap();
    let _env = ConfigOverride::new(&custom_dir);

    perform_backup(true).unwrap();
    let backups = list_backups(None).unwrap();
    assert!(backups[0].starts_with(custom_dir.join("backups")));

    fs::write(&custom, "changed").unwrap();
    assert!(generate_diff(&backups[0]).unwrap().contains("-changed"));
    restore_backup(&backups[0]).unwrap();

    assert_eq!(fs::read_to_string(&custom).unwrap(), "custom");
    assert_eq!(fs::read_to_string(&real).unwrap(), "real");
    assert!(!temp.backup_dir().exists());
}

#[test]
fn test_config_in_shared_folder_backs_up_only_that_file() {
    let _guard = lock_env();
    let temp = TempConfigDir::new();
    let conf = temp.path.join("my-hypr.conf");
    fs::write(&conf, "bind").unwrap();
    fs::write(temp.path.join("unrelated.txt"), "private").unwrap();
    let _env = ConfigOverride::new(&conf);

    let result = perform_backup(true).unwrap();
    assert!(result.contains("Backed up 1 files"));
    let backups = list_backups(None).unwrap();
    assert!(backups[0].join("my-hypr.conf").exists());
}

#[test]
fn test_restore_saves_current_files_and_survives_pruning() {
    let _guard = lock_env();
    let temp = TempConfigDir::new();
    fs::create_dir_all(temp.hypr_dir()).unwrap();
    let conf = temp.hypr_dir().join("hyprland.conf");
    fs::write(&conf, "old").unwrap();
    let hyprkcs_dir = temp.path.join("hyprkcs");
    fs::create_dir_all(&hyprkcs_dir).unwrap();
    fs::write(
        hyprkcs_dir.join("hyprkcs.conf"),
        "maxBackupsEnabled = true\nmaxBackupsCount = 1",
    )
    .unwrap();

    // Same second on purpose: the safety backup must not end up in the folder being restored
    perform_backup(true).unwrap();
    fs::write(&conf, "current").unwrap();
    restore_backup(&list_backups(None).unwrap()[0]).unwrap();

    assert_eq!(fs::read_to_string(&conf).unwrap(), "old");
    let backups = list_backups(None).unwrap();
    assert_eq!(backups.len(), 1);
    let saved = fs::read_to_string(backups[0].join("hyprland.conf")).unwrap();
    assert_eq!(saved, "current");
}

#[test]
fn test_prune_only_deletes_backups() {
    let _guard = lock_env();
    let temp = TempConfigDir::new();
    fs::create_dir_all(temp.hypr_dir()).unwrap();
    fs::write(temp.hypr_dir().join("hyprland.conf"), "test").unwrap();
    // Backup folder inside the config folder, shared with the user's own folders
    let root = temp.hypr_dir().join("saved");
    for name in ["2024", "Photos", "2026-01-26_12-00-01", "1700000000"] {
        fs::create_dir_all(root.join(name)).unwrap();
    }
    let hyprkcs_dir = temp.path.join("hyprkcs");
    fs::create_dir_all(&hyprkcs_dir).unwrap();
    fs::write(
        hyprkcs_dir.join("hyprkcs.conf"),
        format!(
            "maxBackupsEnabled = true\nmaxBackupsCount = 1\nalternativeBackupPath = {}",
            root.display()
        ),
    )
    .unwrap();

    let result = perform_backup(true).unwrap();
    assert!(result.contains("Backed up 1 files"));

    assert!(root.join("2024").exists());
    assert!(root.join("Photos").exists());
    assert!(!root.join("2026-01-26_12-00-01").exists());
    assert!(!root.join("1700000000").exists());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 3);
}
