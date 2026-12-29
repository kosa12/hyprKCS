//! The wallpaper HUD and its settings page.

use crate::harness::*;
use crate::{gui_test, CONF};
use gtk::{glib, prelude::*};
use gtk4 as gtk;
use std::time::Duration;

const HUD_CONF: &str = "hyprkcs/hud.conf";

/// Runs the HUD, calls `check` on its window from inside its main loop, then quits it.
/// `check` returns false as long as it wants to be called again.
fn with_hud(mut check: impl FnMut(&gtk::Window) -> bool + 'static) {
    let done = std::rc::Rc::new(std::cell::Cell::new(false));
    let done_c = done.clone();
    glib::timeout_add_local(Duration::from_millis(20), move || {
        let window = gtk::Window::list_toplevels()
            .into_iter()
            .find_map(|w| w.downcast::<gtk::Window>().ok())
            .filter(|w| w.is_mapped());
        if window.is_some_and(|w| check(&w)) {
            done_c.set(true);
            gtk::gio::Application::default().unwrap().quit();
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
    hyprKCS::ui::hud::run_hud();
    assert!(done.get(), "the HUD quit too early");
}

#[test]
fn shows_the_selected_binds() {
    let binds = "\
enabled=true
SUPER|Q|exec|kitty
|XF86AudioPlay|global|\"caelestia:launcher\"
SUPER|C|window.close|
SUPER|B|exec|grep '<b>' && echo \"a\" \"b\"
";
    run(
        "gui::hud::shows_the_selected_binds",
        &[(HUD_CONF, binds)],
        |env| {
            let pid_file = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap())
                .join("hyprkcs-hud.pid");
            let pid = pid_file.clone();
            let mut changed = false;
            with_hud(move |window| {
                if changed {
                    // It follows changes of the settings.
                    return texts(window) == ["hyprKCS HUD", "No keybinds selected"];
                }
                assert!(pid.exists());
                assert_eq!(
                    texts(window),
                    [
                        "hyprKCS HUD",
                        "SUPER + Q",
                        "kitty",
                        "XF86AudioPlay",
                        "caelestia:launcher",
                        "SUPER + C",
                        "window.close",
                        "SUPER + B",
                        "grep '<b>' && echo \"a\" \"b\"",
                    ]
                );
                env.write(HUD_CONF, "enabled=true\n");
                changed = true;
                false
            });
            assert!(!pid_file.exists());
        },
    );
}

gui_test!(
    settings_choose_binds,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.open_settings("hud");
        let check = |title: &str| -> gtk::CheckButton { ui.field(title) };
        check("SUPER + Q").set_active(true);
        check("left").set_active(true);
        assert!(ui
            .env
            .read(HUD_CONF)
            .ends_with("SUPER|Q|exec|kitty\n|left|resizeactive|-10 0\n"));
        check("SUPER + Q").set_active(false);
        assert!(!ui.env.read(HUD_CONF).contains("kitty"));

        let position = on_screen(&ui.window)
            .into_iter()
            .find_map(|w| w.downcast::<gtk::DropDown>().ok())
            .unwrap();
        ui.choose(&position, "Bottom Left");
        assert!(ui.env.read(HUD_CONF).contains("position=bottom-left\n"));

        ui.search("movewindow");
        wait_for("the filter", || !ui.shows("fullscreen"));
        ui.shows("movewindow");

        // Kept when the page is opened again.
        ui.click("Back");
        ui.open_settings("hud");
        assert!(check("left").is_active());
        assert!(!check("SUPER + Q").is_active());
    }
);

gui_test!(
    settings_change_the_look,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.open_settings("hud");
        let expander: libadwaita::ExpanderRow = find(&ui.window).unwrap();
        libadwaita::prelude::ExpanderRowExt::set_expanded(&expander, true);
        ui.wait_for_text("Font Size (px)");
        ui.field::<gtk::SpinButton>("Font Size (px)")
            .set_value(20.0);
        ui.field::<gtk::SpinButton>("Border Radius (px)")
            .set_value(3.0);
        ui.field::<gtk::Scale>("Opacity").set_value(0.5);
        assert!(ui.shows("50%"));
        let saved = ui.env.read(HUD_CONF);
        assert!(
            saved.contains("opacity=0.5\nborder_radius=3\nfont_size=20\n"),
            "{saved}"
        );
    }
);

gui_test!(
    a_dead_hud_is_shown_as_off,
    [
        ("hypr/hyprland.conf", CONF),
        (HUD_CONF, "enabled=true\nSUPER|Q|exec|kitty\n")
    ],
    |ui| {
        ui.open_settings("hud");
        assert!(!find::<gtk::Switch>(&ui.window).unwrap().is_active());
        let saved = ui.env.read(HUD_CONF);
        assert!(saved.starts_with("enabled=false\n"));
        assert!(saved.ends_with("SUPER|Q|exec|kitty\n"));
    }
);
