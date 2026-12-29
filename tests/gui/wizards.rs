//! Bulk replace, conflict wizard, submap wizard, restoring backups.

use crate::harness::*;
use crate::{gui_test, CONF};
use gtk::prelude::*;
use gtk4 as gtk;

const APPLY: &str = "emblem-ok-symbolic";

fn conf(ui: &Ui) -> String {
    ui.env.read("hypr/hyprland.conf")
}

fn open_bulk(ui: &Ui, target: &str, find_text: &str, replace: &str) {
    ui.click("Bulk Replace");
    ui.wait_for_page("wizard");
    let page = ui.with_tooltip::<gtk::Button>("Back");
    let target_dropdown: gtk::DropDown = find(&page.parent().unwrap().parent().unwrap()).unwrap();
    ui.choose(&target_dropdown, target);
    ui.entry("Text to find...").set_text(find_text);
    ui.entry("New text...").set_text(replace);
}

gui_test!(bulk_replaces, [("hypr/hyprland.conf", CONF)], |ui| {
    open_bulk(ui, "Modifiers", "super", "ALT");
    ui.wait_for_text("Preview (4 matches)");
    ui.click(APPLY);
    ui.wait_for_page("home");
    ui.wait_for_text("Successfully updated 4 keybinds.");
    ui.wait_for_binds(&[
        "ALT SHIFT 1 movetoworkspace 1",
        "ALT F fullscreen 0",
        "left resizeactive -10 0",
        "ALT mouse:272 movewindow",
        "ALT Q exec kitty",
    ]);
    let text = conf(ui);
    assert!(text.contains("bind = ALT SHIFT, 1, movetoworkspace, 1 # Move there\n"));
    assert!(text.contains("bindm = ALT, mouse:272, movewindow\n"));
    assert!(text.contains("binde = , left, resizeactive, -10 0\n"));
    assert_eq!(ui.env.backups().len(), 1);
});

gui_test!(
    bulk_replace_previews_first,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_bulk(ui, "Arguments", "", "foot");
        assert!(!ui.button(APPLY).is_sensitive());
        ui.entry("Text to find...").set_text("KITTY");
        ui.wait_for_text("Preview (1 matches)");
        for text in ["SUPER + Q", "kitty", "foot"] {
            assert!(ui.shows(text), "{text}");
        }
        ui.entry("Text to find...").set_text("nothing");
        ui.wait_for_text("Preview (0 matches)");
        assert!(!ui.button(APPLY).is_sensitive());
        ui.click("Back");
        ui.wait_for_page("home");
        assert_eq!(conf(ui), CONF);
        assert!(ui.env.backups().is_empty());
    }
);

gui_test!(
    bulk_replace_keeps_descriptions_and_variables,
    [(
        "hypr/hyprland.conf",
        "$mod = SUPER\nbindd = $mod, Q, \"Open, a terminal\", exec, kitty\nbind = SUPER, W, exec, kitty # Same\n"
    )],
    |ui| {
        open_bulk(ui, "Arguments", "kitty", "foot");
        ui.click(APPLY);
        ui.wait_for_page("home");
        assert_eq!(
            conf(ui),
            "$mod = SUPER\nbindd = $mod, Q, \"Open, a terminal\", exec, foot\nbind = SUPER, W, exec, foot # Same\n"
        );
    }
);

const CONFLICTS: &str = "\
bind = SUPER, Q, exec, kitty
bind = SUPER, Q, killactive
bind = SUPER, W, pin
bind = SUPER, W, exec, foot
bind = SUPER, E, pin
";

gui_test!(
    conflict_wizard_steps_through_groups,
    [("hypr/hyprland.conf", CONFLICTS)],
    |ui| {
        ui.click("Resolve Conflicts (4 found)");
        ui.wait_for_page("wizard");
        assert!(ui.shows("Conflict 1 of 2: SUPER Q"));
        assert!(ui.shows("exec kitty"));
        assert!(ui.shows("hyprland.conf:1"));
        assert!(!ui.shows("pin"));
        ui.click("Next Group");
        assert!(ui.shows("Conflict 2 of 2: SUPER W"));
        ui.click("Next Group");
        assert!(ui.shows("Conflict 1 of 2: SUPER Q"));
        ui.click("Finish");
        ui.wait_for_page("home");
        assert_eq!(conf(ui), CONFLICTS);
    }
);

gui_test!(
    conflict_wizard_deletes,
    [("hypr/hyprland.conf", CONFLICTS)],
    |ui| {
        ui.click("Resolve Conflicts (4 found)");
        ui.wait_for_page("wizard");
        click(&ui.buttons("Delete this keybind")[1]);
        ui.wait_for_text("Conflict 1 of 1: SUPER W");
        assert_eq!(
            conf(ui),
            CONFLICTS.replace("bind = SUPER, Q, killactive\n", "")
        );
        click(&ui.buttons("Delete this keybind")[0]);
        ui.wait_for_text("No Conflicts Found");
        assert_eq!(
            conf(ui),
            "bind = SUPER, Q, exec, kitty\nbind = SUPER, W, exec, foot\nbind = SUPER, E, pin\n"
        );
        ui.click("Return Home");
        ui.wait_for_page("home");
        ui.wait_for_binds(&["SUPER E pin", "SUPER Q exec kitty", "SUPER W exec foot"]);
        assert!(ui.buttons("dialog-warning-symbolic").is_empty());
    }
);

gui_test!(
    conflict_wizard_edits,
    [("hypr/hyprland.conf", CONFLICTS)],
    |ui| {
        ui.click("Resolve Conflicts (4 found)");
        click(&ui.buttons("Edit this keybind")[1]);
        ui.wait_for_page("edit");
        assert_eq!(ui.field::<gtk::Entry>("Dispatcher:").text(), "killactive");
        ui.type_into("Key / Button:", "C");
        ui.click("Save Changes");
        ui.wait_for_page("home");
        wait_for("fewer conflicts", || {
            ui.buttons("Resolve Conflicts (2 found)").len() == 1
        });
    }
);

fn open_submap_wizard(ui: &Ui) {
    ui.open_settings("submaps");
    ui.activate_row("Add New Submap");
    ui.wait_for_page("wizard");
}

gui_test!(creates_a_submap, [("hypr/hyprland.conf", CONF)], |ui| {
    open_submap_wizard(ui);
    ui.click(APPLY);
    ui.wait_for_text("Submap name cannot be empty");
    assert_eq!(conf(ui), CONF);

    ui.entry("e.g. resize").set_text("games");
    ui.entry("e.g. SUPER").set_text("SUPER");
    ui.entry("e.g. R").set_text("G");
    ui.entry("e.g. escape").set_text("escape");
    ui.click(APPLY);
    ui.wait_for_page("settings");
    ui.wait_for_text("Submap 'games' created successfully");
    assert_eq!(
        conf(ui),
        format!(
            "{CONF}\nsubmap = games\nbind = , escape, submap, reset\nsubmap = reset\nbind = SUPER, G, submap, games\n"
        )
    );
    // Listed in the settings and in the filter.
    ui.wait_for_text("games");
    ui.activate_row("games");
    ui.wait_for_page("home");
    ui.wait_for_binds(&["escape submap reset"]);
});

const OLD: &str = "bind = SUPER, Q, exec, kitty\n";
const NEW: &str = "bind = SUPER, Q, exec, foot\n";

fn open_restore(ui: &Ui) {
    ui.open_settings("general");
    ui.activate_row("Restore Backup");
    ui.wait_for_page("restore");
}

gui_test!(
    restores_a_backup_after_confirming,
    [
        ("hypr/hyprland.conf", NEW),
        ("hypr/backups/2024-01-22_12-34-56/hyprland.conf", OLD)
    ],
    |ui| {
        open_restore(ui);
        assert!(ui.shows("2024-01-22 12:34:56"));
        ui.click("Restore");
        assert_eq!(conf(ui), NEW);
        ui.click("Confirm");
        ui.wait_for_page("home");
        ui.wait_for_text("Restore successful");
        assert_eq!(conf(ui), OLD);
        ui.wait_for_binds(&["SUPER Q exec kitty"]);

        // The replaced files were saved, so this can be undone.
        let backups = ui.env.backups();
        assert_eq!(backups.len(), 2);
        let saved = std::fs::read_to_string(backups[1].join("hyprland.conf")).unwrap();
        assert_eq!(saved, NEW);
    }
);

gui_test!(
    shows_what_a_backup_would_change,
    [
        ("hypr/hyprland.conf", NEW),
        ("hypr/backups/2024-01-22_12-34-56/hyprland.conf", OLD)
    ],
    |ui| {
        open_restore(ui);
        ui.click("View Diff");
        assert!(ui.shows("Diff: 2024-01-22 12:34:56"));
        let buffer = find::<gtk::TextView>(&ui.window).unwrap().buffer();
        let diff = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        assert!(diff.contains(&format!("-{NEW}")), "{diff}");
        assert!(diff.contains(&format!("+{OLD}")), "{diff}");
        ui.click("Back");
        ui.button("Restore");
        ui.click("Back to Settings");
        ui.wait_for_page("settings");
        assert_eq!(conf(ui), NEW);
    }
);

gui_test!(
    says_when_there_are_no_backups,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_restore(ui);
        ui.wait_for_text("No Backups Found");
    }
);
