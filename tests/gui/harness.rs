//! Drives the real application window on a private, invisible display.
//!
//! Every test runs in its own process with its own `gtk4-broadwayd` (GTK's built-in display
//! server), home directory and fake `hyprctl`. That keeps tests independent of each other, of the
//! app's global caches, and away from the developer's config and Hyprland session.

use gtk::{gdk, gio, glib, prelude::*};
use gtk4 as gtk;
use hyprKCS::keybind_object::KeybindObject;
use libadwaita as adw;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

const CHILD_ENV: &str = "HYPRKCS_GUI_TEST_DIR";
/// How long to wait for the UI to react. Only reached when something is broken.
const PATIENCE: Duration = Duration::from_secs(10);

/// Defines a test that gets a running app: `gui_test!(name, [("hypr/hyprland.conf", "...")], |ui| { ... });`
/// Paths are relative to the config directory (`~/.config`).
#[macro_export]
macro_rules! gui_test {
    ($name:ident, $files:expr, |$ui:ident| $body:block) => {
        #[test]
        fn $name() {
            let name = concat!(module_path!(), "::", stringify!($name));
            $crate::harness::run(name, &$files, |env| {
                let $ui = &$crate::harness::Ui::start(env);
                $body
            });
        }
    };
}

/// Directories of one test.
pub struct Env {
    root: PathBuf,
}

impl Env {
    pub fn config(&self, path: &str) -> PathBuf {
        self.root.join("config").join(path)
    }

    pub fn read(&self, path: &str) -> String {
        let path = self.config(path);
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"))
    }

    pub fn write(&self, path: &str, content: &str) {
        let path = self.config(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// Commands the app sent to Hyprland, one per line.
    pub fn hyprctl_calls(&self) -> String {
        fs::read_to_string(self.root.join("hyprctl.log")).unwrap_or_default()
    }

    /// Backup folders, oldest first.
    pub fn backups(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = fs::read_dir(self.config("hypr/backups"))
            .map(|entries| entries.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default();
        dirs.sort();
        dirs
    }
}

/// Runs `test` in a child process that sees only the environment prepared here.
pub fn run(name: &str, files: &[(&str, &str)], test: impl FnOnce(Env)) {
    if let Some(root) = std::env::var_os(CHILD_ENV) {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(60));
            eprintln!("GUI test hangs");
            std::process::exit(101);
        });
        return test(Env { root: root.into() });
    }

    let test_name = name.split_once("::").unwrap().1;
    // Kept short: the display's socket is in here, and socket paths are limited to 108 bytes.
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let env = Env {
        root: std::env::temp_dir().join(format!("hyprkcs-gui-{}-{id}", std::process::id())),
    };
    let _ = fs::remove_dir_all(&env.root);
    let (bin, runtime) = (env.root.join("bin"), env.root.join("run"));
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&runtime).unwrap();
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
    for (path, content) in files {
        env.write(path, content);
    }

    let log = env.root.join("hyprctl.log");
    let hyprctl = format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\n", log.display());
    // The app marks binds as broken when their program is not installed.
    let programs = [
        ("hyprctl", hyprctl.as_str()),
        ("kitty", "#!/bin/sh\n"),
        ("foot", "#!/bin/sh\n"),
    ];
    for (program, script) in programs {
        fs::write(bin.join(program), script).unwrap();
        fs::set_permissions(bin.join(program), fs::Permissions::from_mode(0o755)).unwrap();
    }

    let display = Display::start(&runtime);
    let mut path = vec![bin];
    path.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let output = Command::new(std::env::current_exe().unwrap())
        .args([test_name, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD_ENV, &env.root)
        .env("PATH", std::env::join_paths(path).unwrap())
        .env("HOME", &env.root)
        .env("XDG_CONFIG_HOME", env.root.join("config"))
        .env("XDG_DATA_HOME", env.root.join("data"))
        .env("XDG_CACHE_HOME", env.root.join("cache"))
        .env("XDG_RUNTIME_DIR", &runtime)
        .env("GDK_BACKEND", "broadway")
        .env("BROADWAY_DISPLAY", ":0")
        .env("GSK_RENDERER", "cairo")
        .env("GTK_A11Y", "none")
        .env("GSETTINGS_BACKEND", "memory")
        // No session bus: the app must neither find a running instance nor desktop services.
        .env("DBUS_SESSION_BUS_ADDRESS", "disabled:")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .env_remove("HYPRLAND_INSTANCE_SIGNATURE")
        .env_remove("HYPRKCS_CONFIG")
        .env_remove("HYPRKCS_BACKUP_PATH")
        .output()
        .unwrap();
    drop(display);
    let _ = fs::remove_dir_all(&env.root);

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{}\n{stdout}",
        String::from_utf8_lossy(&output.stderr)
    );
}

struct Display(Child);

impl Display {
    fn start(runtime: &Path) -> Self {
        // Without a browser attached it only answers GTK. The socket keeps it off the network.
        let child = Command::new("gtk4-broadwayd")
            .arg("--unixsocket")
            .arg(runtime.join("http.socket"))
            .arg(":0")
            .env("XDG_RUNTIME_DIR", runtime)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("GUI tests need gtk4-broadwayd, which is part of GTK 4 (Debian: libgtk-4-bin)");
        let display = Self(child);
        let start = Instant::now();
        while !fs::read_dir(runtime)
            .unwrap()
            .any(|e| e.unwrap().file_name() == "broadway1.socket")
        {
            assert!(start.elapsed() < PATIENCE, "gtk4-broadwayd did not start");
            std::thread::sleep(Duration::from_millis(5));
        }
        display
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Processes events until `condition` holds.
pub fn wait_for(what: &str, mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    loop {
        while glib::MainContext::default().iteration(false) {}
        if condition() {
            return;
        }
        assert!(start.elapsed() < PATIENCE, "Timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn collect(widget: &gtk::Widget, found: &mut Vec<gtk::Widget>) {
    found.push(widget.clone());
    let mut child = widget.first_child();
    while let Some(w) = child {
        collect(&w, found);
        child = w.next_sibling();
    }
}

/// All widgets below `root` that are currently on screen.
pub fn on_screen(root: &impl IsA<gtk::Widget>) -> Vec<gtk::Widget> {
    let mut found = Vec::new();
    collect(root.upcast_ref(), &mut found);
    found.retain(|w| w.is_mapped());
    found
}

pub fn find<T: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>) -> Option<T> {
    on_screen(root)
        .into_iter()
        .find_map(|w| w.downcast::<T>().ok())
}

pub fn texts(root: &impl IsA<gtk::Widget>) -> Vec<String> {
    on_screen(root)
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::Label>())
        .map(|l| l.text().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

pub fn click(button: &gtk::Button) {
    assert!(button.is_sensitive(), "button is disabled");
    button.emit_clicked();
}

/// Sends a key press to the handlers of `widget`. Returns whether one of them used it.
pub fn press(widget: &impl IsA<gtk::Widget>, key: gdk::Key, mods: gdk::ModifierType) -> bool {
    let controllers = widget.observe_controllers();
    (0..controllers.n_items())
        .filter_map(|i| {
            controllers
                .item(i)
                .and_downcast::<gtk::EventControllerKey>()
        })
        .any(|c| {
            c.emit_by_name::<bool>(
                "key-pressed",
                &[
                    &gtk::glib::translate::IntoGlib::into_glib(key),
                    &0u32,
                    &mods,
                ],
            )
        })
}

/// The running app.
pub struct Ui {
    pub env: Env,
    pub app: adw::Application,
    pub window: gtk::Window,
}

impl Ui {
    pub fn start(env: Env) -> Self {
        gtk::init().unwrap();
        gtk::Settings::default()
            .unwrap()
            .set_gtk_enable_animations(false);
        let app = adw::Application::builder()
            .application_id("com.github.hyprkcs.guitest")
            .build();
        app.connect_startup(|_| hyprKCS::ui::style::load_css());
        app.connect_activate(hyprKCS::ui::window::build_ui);
        app.register(gio::Cancellable::NONE).unwrap();
        app.activate();

        wait_for("the window", || {
            app.active_window().is_some_and(|w| w.is_mapped())
        });
        let window = app.active_window().unwrap();
        let ui = Self { env, app, window };
        // Binds are loaded in the background.
        wait_for("the keybind list", || {
            !ui.binds().is_empty()
                || ui.shows("No Keybinds Found")
                || ui.shows("Could Not Read the Config")
        });
        ui
    }

    /// Name of the page being shown, e.g. "home" or "edit".
    pub fn page(&self) -> String {
        let stack: gtk::Stack = find(&self.window).expect("no page stack");
        stack.visible_child_name().unwrap().to_string()
    }

    pub fn wait_for_page(&self, page: &str) {
        wait_for(&format!("page '{page}'"), || self.page() == page);
    }

    pub fn list(&self) -> gtk::ColumnView {
        let mut all = Vec::new();
        collect(self.window.upcast_ref(), &mut all);
        all.into_iter()
            .find_map(|w| w.downcast().ok())
            .expect("no keybind list")
    }

    pub fn bind_objects(&self) -> Vec<KeybindObject> {
        let model = self.list().model().unwrap();
        (0..model.n_items())
            .filter_map(|i| model.item(i).and_downcast())
            .collect()
    }

    /// Listed binds as "MODS KEY dispatcher args", in display order.
    pub fn binds(&self) -> Vec<String> {
        self.bind_objects()
            .iter()
            .map(|o| {
                let b = o.to_keybind();
                format!("{} {} {} {}", b.mods, b.key, b.dispatcher, b.args)
                    .trim()
                    .to_string()
            })
            .collect()
    }

    pub fn wait_for_binds(&self, expected: &[&str]) {
        let start = Instant::now();
        while self.binds() != expected {
            assert!(
                start.elapsed() < PATIENCE,
                "Expected binds {expected:#?}, listed are {:#?}",
                self.binds()
            );
            settle_once();
        }
    }

    /// Buttons can show a label or only an icon, so this also accepts the tooltip or icon name.
    pub fn buttons(&self, name: &str) -> Vec<gtk::Button> {
        on_screen(&self.window)
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Button>().ok())
            .filter(|b| {
                b.label().is_some_and(|l| l == name)
                    || b.tooltip_text().is_some_and(|t| t == name)
                    || b.icon_name().is_some_and(|i| i == name)
            })
            .collect()
    }

    pub fn button(&self, name: &str) -> gtk::Button {
        let mut found = self.buttons(name);
        assert_eq!(
            found.len(),
            1,
            "buttons named '{name}'; on screen: {:#?}",
            texts(&self.window)
        );
        found.remove(0)
    }

    pub fn click(&self, name: &str) {
        click(&self.button(name));
        settle_once();
    }

    /// The input belonging to a caption, e.g. `field::<gtk::Entry>("Key / Button:")`.
    /// Works for form groups and for settings rows.
    pub fn field<T: IsA<gtk::Widget>>(&self, caption: &str) -> T {
        let label = on_screen(&self.window)
            .into_iter()
            .find(|w| {
                w.downcast_ref::<gtk::Label>()
                    .is_some_and(|l| l.text() == caption)
            })
            .unwrap_or_else(|| {
                panic!("no '{caption}' on screen: {:#?}", texts(&self.window));
            });
        let row = label.ancestor(adw::ActionRow::static_type());
        let group = row.or_else(|| label.parent()).unwrap();
        find(&group).unwrap_or_else(|| panic!("'{caption}' has no such input"))
    }

    pub fn type_into(&self, caption: &str, text: &str) {
        self.field::<gtk::Entry>(caption).set_text(text);
    }

    /// The entry showing `placeholder` while empty.
    pub fn entry(&self, placeholder: &str) -> gtk::Entry {
        on_screen(&self.window)
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Entry>().ok())
            .find(|e| e.placeholder_text().is_some_and(|p| p == placeholder))
            .unwrap_or_else(|| panic!("no entry '{placeholder}'"))
    }

    pub fn with_tooltip<T: IsA<gtk::Widget>>(&self, tooltip: &str) -> T {
        on_screen(&self.window)
            .into_iter()
            .filter(|w| w.tooltip_text().is_some_and(|t| t == tooltip))
            .find_map(|w| w.downcast().ok())
            .unwrap_or_else(|| panic!("no widget with tooltip '{tooltip}'"))
    }

    /// Picks the entry named `item` of a dropdown.
    pub fn choose(&self, dropdown: &gtk::DropDown, item: &str) {
        let model = dropdown.model().unwrap();
        let index = (0..model.n_items())
            .find(|i| {
                let entry = model.item(*i).and_downcast::<gtk::StringObject>();
                entry.is_some_and(|s| s.string() == item)
            })
            .unwrap_or_else(|| panic!("dropdown has no '{item}'"));
        dropdown.set_selected(index);
        settle_once();
    }

    pub fn search(&self, text: &str) {
        find::<gtk::SearchEntry>(&self.window)
            .expect("no search field")
            .set_text(text);
    }

    pub fn activate_row(&self, title: &str) {
        let row = on_screen(&self.window)
            .into_iter()
            .filter_map(|w| w.downcast::<adw::ActionRow>().ok())
            .find(|r| libadwaita::prelude::PreferencesRowExt::title(r) == title)
            .unwrap_or_else(|| panic!("no row '{title}': {:#?}", texts(&self.window)));
        libadwaita::prelude::ActionRowExt::activate(&row);
        settle_once();
    }

    pub fn shows(&self, text: &str) -> bool {
        texts(&self.window).iter().any(|t| t.contains(text))
    }

    /// Waits until `text` is on screen, in a page or in a toast.
    pub fn wait_for_text(&self, text: &str) {
        let start = Instant::now();
        while !self.shows(text) {
            assert!(
                start.elapsed() < PATIENCE,
                "'{text}' did not appear; on screen: {:#?}",
                texts(&self.window)
            );
            settle_once();
        }
    }

    /// Opens the edit page of the bind listed as `bind`.
    pub fn open(&self, bind: &str) {
        let index = self
            .binds()
            .iter()
            .position(|b| b == bind)
            .unwrap_or_else(|| panic!("'{bind}' is not in {:#?}", self.binds()));
        self.list()
            .emit_by_name::<()>("activate", &[&(index as u32)]);
        self.wait_for_page("edit");
    }

    pub fn open_settings(&self, page: &str) {
        if self.page() != "settings" {
            self.click("Settings");
        }
        let sidebar: gtk::StackSidebar = find(&self.window).unwrap();
        sidebar.stack().unwrap().set_visible_child_name(page);
        settle_once();
    }
}

fn settle_once() {
    while glib::MainContext::default().iteration(false) {}
    std::thread::sleep(Duration::from_millis(2));
}
