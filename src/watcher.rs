use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

pub fn create_config_watcher(sender: Sender<()>) -> Option<RecommendedWatcher> {
    let paths = match crate::parser::watch_paths() {
        Ok(f) if !f.is_empty() => f,
        _ => crate::parser::get_config_path()
            .map(|p| vec![p])
            .unwrap_or_default(),
    };

    let (glob_dirs, files): (Vec<_>, Vec<_>) = paths
        .into_iter()
        .map(|path| path.canonicalize().unwrap_or(path))
        .partition(|path| path.is_dir());
    let mut dirs_to_watch: Vec<_> = files
        .iter()
        .filter_map(|path| path.parent().map(PathBuf::from))
        .chain(glob_dirs.iter().cloned())
        .collect();
    dirs_to_watch.sort();
    dirs_to_watch.dedup();

    let mut final_dirs: Vec<PathBuf> = Vec::new();
    for dir in dirs_to_watch {
        if !final_dirs.iter().any(|parent| dir.starts_with(parent)) {
            final_dirs.push(dir);
        }
    }

    let mut watcher = match RecommendedWatcher::new(
        move |res: Result<notify::Event, _>| match res {
            Ok(event) => {
                if event.kind.is_access() {
                    return;
                }
                let relevant = event.paths.iter().any(|p| {
                    files.contains(p)
                        || p.parent()
                            .is_some_and(|parent| glob_dirs.iter().any(|dir| dir == parent))
                });

                if relevant {
                    let _ = sender.send(());
                }
            }
            Err(e) => eprintln!("Watch error: {:?}", e),
        },
        Config::default(),
    ) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("Failed to create file watcher: {}", e);
            return None;
        }
    };

    for dir in final_dirs {
        if let Err(e) = watcher.watch(&dir, RecursiveMode::Recursive) {
            eprintln!("Failed to start recursive watcher on {:?}: {}", dir, e);
        }
    }

    Some(watcher)
}
