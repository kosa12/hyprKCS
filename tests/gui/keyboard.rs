//! The visual keyboard.

use crate::harness::*;
use crate::{gui_test, CONF};
use gtk::prelude::*;
use gtk4 as gtk;

fn key(ui: &Ui, name: &str) -> gtk::Button {
    on_screen(&ui.window)
        .into_iter()
        .filter(|w| w.widget_name() == name)
        .find_map(|w| w.downcast().ok())
        .unwrap_or_else(|| panic!("no key '{name}'"))
}

/// The action shown on a key, if it is highlighted.
fn action(ui: &Ui, name: &str) -> Option<String> {
    let key = key(ui, name);
    key.has_css_class("accent")
        .then(|| key.tooltip_text().unwrap().to_string())
}

fn toggle(ui: &Ui, label: &str) {
    let button = ui.button(label).downcast::<gtk::ToggleButton>().unwrap();
    button.set_active(!button.is_active());
}

gui_test!(
    highlights_keys_of_the_chosen_modifiers,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.click("Visual Keyboard");
        ui.wait_for_page("keyboard");
        assert_eq!(action(ui, "q").as_deref(), Some("exec (kitty)"));
        assert_eq!(action(ui, "1"), None);
        assert_eq!(action(ui, "left"), None);

        toggle(ui, "SHIFT");
        assert_eq!(action(ui, "q"), None);
        assert_eq!(action(ui, "1").as_deref(), Some("movetoworkspace (1)"));

        toggle(ui, "SHIFT");
        toggle(ui, "SUPER");
        assert_eq!(action(ui, "left"), None);
        let submap: gtk::DropDown = find(&ui.window).unwrap();
        ui.choose(&submap, "resize");
        assert_eq!(action(ui, "left").as_deref(), Some("resizeactive (-10 0)"));

        ui.click("Back to List");
        ui.wait_for_page("home");
    }
);

gui_test!(
    density_map_counts_combinations,
    [(
        "hypr/hyprland.conf",
        "bind = SUPER, Q, killactive\nbind = SUPER SHIFT, Q, exit\nbind = ALT, W, pin\n"
    )],
    |ui| {
        ui.click("Visual Keyboard");
        toggle(ui, "Density Map");
        assert!(key(ui, "q").has_css_class("density-warm"));
        assert!(key(ui, "w").has_css_class("density-cold"));
        assert!(key(ui, "e").has_css_class("density-free"));
        assert!(!key(ui, "q").has_css_class("accent"));
        toggle(ui, "Density Map");
        assert!(!key(ui, "q").has_css_class("density-warm"));
        assert_eq!(action(ui, "q").as_deref(), Some("killactive"));
    }
);
