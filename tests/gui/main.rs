//! End-to-end tests of the GUI. See `harness.rs` for how they run.

mod forms;
mod harness;
mod home;
mod hud;
mod keyboard;
mod lua;
mod settings;
mod wizards;

/// A small hyprland.conf used by most tests.
const CONF: &str = "\
$mainMod = SUPER
bind = $mainMod, Q, exec, kitty
bind = $mainMod, F, fullscreen, 0
bind = SUPER SHIFT, 1, movetoworkspace, 1 # Move there
bindm = SUPER, mouse:272, movewindow
submap = resize
binde = , left, resizeactive, -10 0
submap = reset
";

/// `CONF` as listed by the app, sorted by key.
const BINDS: [&str; 5] = [
    "SUPER SHIFT 1 movetoworkspace 1",
    "SUPER F fullscreen 0",
    "left resizeactive -10 0",
    "SUPER mouse:272 movewindow",
    "SUPER Q exec kitty",
];
