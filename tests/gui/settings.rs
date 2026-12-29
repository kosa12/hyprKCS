//! The settings pages.

use crate::harness::*;
use crate::{gui_test, BINDS, CONF};
use gtk::prelude::*;
use gtk4 as gtk;

const APP_CONF: &str = "hyprkcs/hyprkcs.conf";

fn conf(ui: &Ui) -> String {
    ui.env.read("hypr/hyprland.conf")
}

fn toggle(ui: &Ui, caption: &str) {
    let switch: gtk::Switch = ui.field(caption);
    switch.set_active(!switch.is_active());
}

#[track_caller]
fn assert_saved(ui: &Ui, line: &str) {
    let saved = ui.env.read(APP_CONF);
    assert!(
        saved.lines().any(|l| l == line),
        "'{line}' not in:\n{saved}"
    );
}

fn column_shown(ui: &Ui, title: &str) -> bool {
    let columns = ui.list().columns();
    (0..columns.n_items())
        .filter_map(|i| columns.item(i).and_downcast::<gtk::ColumnViewColumn>())
        .any(|c| c.title().is_some_and(|t| t == title) && c.is_visible())
}

gui_test!(every_page_opens, [("hypr/hyprland.conf", CONF)], |ui| {
    for (page, text) in [
        ("general", "Auto-Backup"),
        ("variables", "$mainMod"),
        ("window", "Window Width"),
        ("appearance", "Theme"),
        ("hud", "HUD Appearance"),
        ("input", "Repeat Rate"),
        ("gestures", "Enable Swipe"),
        ("submaps", "resize"),
        ("ui", "Show Favorites"),
        ("about", "hyprKCS"),
    ] {
        ui.open_settings(page);
        ui.wait_for_text(text);
    }
    ui.click("Back");
    ui.wait_for_page("home");
    assert_eq!(conf(ui), CONF);
});

gui_test!(
    interface_switches_apply_and_are_saved,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        assert!(column_shown(ui, "Arguments"));
        assert!(!column_shown(ui, "Submap"));
        ui.open_settings("ui");
        toggle(ui, "Show Arguments");
        toggle(ui, "Show Submaps");
        toggle(ui, "Show Description");
        toggle(ui, "Show Favorites");
        toggle(ui, "Show Close Button");
        for line in [
            "showArgs = false",
            "showSubmaps = true",
            "showDescription = true",
            "showFavorites = false",
            "showCloseButton = false",
        ] {
            assert_saved(ui, line);
        }
        assert!(ui.buttons("Close Application").is_empty());

        ui.click("Back");
        ui.wait_for_page("home");
        assert!(!column_shown(ui, "Arguments"));
        assert!(column_shown(ui, "Submap"));
        assert!(column_shown(ui, "Description"));
        assert!(ui.buttons("Close Application").is_empty());
        let categories: gtk::DropDown = ui.with_tooltip("Filter by Category");
        assert_eq!(categories.model().unwrap().n_items(), 6);
    }
);

gui_test!(
    saved_interface_settings_are_used_at_startup,
    [
        ("hypr/hyprland.conf", CONF),
        (
            APP_CONF,
            "showArgs = false\nshowSubmaps = true\nshowCloseButton = false\ndefaultSort = action\nwidth = 900px\n"
        )
    ],
    |ui| {
        assert!(!column_shown(ui, "Arguments"));
        assert!(column_shown(ui, "Submap"));
        assert!(ui.buttons("Close Application").is_empty());
        assert_eq!(ui.binds()[0], "SUPER Q exec kitty");
        assert_eq!(ui.window.default_width(), 900);
        ui.open_settings("ui");
        assert!(!ui.field::<gtk::Switch>("Show Arguments").is_active());
        assert_eq!(
            ui.field::<gtk::DropDown>("Default Sort Column").selected(),
            2
        );
    }
);

gui_test!(sort_column, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.wait_for_binds(&BINDS);
    ui.open_settings("ui");
    let sort: gtk::DropDown = ui.field("Default Sort Column");
    ui.choose(&sort, "Action");
    assert_saved(ui, "defaultSort = dispatcher");
    assert_eq!(ui.binds()[0], "SUPER Q exec kitty");
});

gui_test!(window_size, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.open_settings("window");
    ui.field::<gtk::SpinButton>("Window Width").set_value(820.0);
    ui.field::<gtk::SpinButton>("Window Height")
        .set_value(610.0);
    ui.field::<gtk::SpinButton>("Row Padding").set_value(7.0);
    assert_saved(ui, "width = 820px");
    assert_saved(ui, "height = 610px");
    assert_saved(ui, "rowPadding = 7px");
    assert_eq!(ui.window.default_size(), (820, 610));
});

gui_test!(backup_settings, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.open_settings("general");
    let count: gtk::SpinButton = ui.field("Max Backups");
    assert!(!count.is_sensitive());
    toggle(ui, "Limit Backups");
    assert!(count.is_sensitive());
    count.set_value(1.0);
    assert_saved(ui, "maxBackupsEnabled = true");
    assert_saved(ui, "maxBackupsCount = 1");

    ui.click("Back");
    ui.click("Backup Current Config");
    let first = ui.env.backups();
    ui.click("Backup Current Config");
    let second = ui.env.backups();
    assert_eq!((first.len(), second.len()), (1, 1));
    assert_ne!(first, second);

    ui.open_settings("general");
    toggle(ui, "Auto-Backup");
    assert_saved(ui, "autoBackup = false");
    ui.click("Back");
    ui.open("SUPER Q exec kitty");
    ui.click("Delete");
    ui.wait_for_page("home");
    assert_eq!(ui.env.backups(), second);
});

gui_test!(submap_settings, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.open_settings("submaps");
    ui.wait_for_text("1 keybinds");
    let row = on_screen(&ui.window)
        .into_iter()
        .find_map(|w| w.downcast::<libadwaita::ComboRow>().ok())
        .unwrap();
    libadwaita::prelude::ComboRowExt::set_selected(&row, 1);
    assert_saved(ui, "defaultSubmap = resize");
    ui.activate_row("resize");
    ui.wait_for_page("home");
    ui.wait_for_binds(&["left resizeactive -10 0"]);
});

const VARIABLES: &str = "\
$mainMod = SUPER
$term = kitty
$unused = a & <b>
bind = $mainMod, Q, exec, $term
bind = SUPER, W, exec, foot
";

gui_test!(lists_variables, [("hypr/hyprland.conf", VARIABLES)], |ui| {
    ui.open_settings("variables");
    for text in ["$mainMod", "SUPER", "$term", "a & <b>"] {
        ui.wait_for_text(text);
    }
    ui.search("kitty");
    wait_for("the filter", || !ui.shows("$mainMod"));
    assert!(ui.shows("$term"));
    ui.search("nothing");
    ui.wait_for_text("No matches found");
});

gui_test!(adds_a_variable, [("hypr/hyprland.conf", VARIABLES)], |ui| {
    ui.open_settings("variables");
    ui.click("list-add-symbolic");
    ui.wait_for_text("Add New Variable");
    ui.click("Save Variable");
    ui.wait_for_text("Variable name cannot be empty");
    ui.entry("mainMod").set_text("editor");
    ui.entry("SUPER").set_text("nvim");
    ui.click("Save Variable");
    ui.wait_for_text("$editor");
    assert!(conf(ui).contains("$editor = nvim\n"));

    // An existing name needs a confirmation.
    ui.click("list-add-symbolic");
    ui.entry("mainMod").set_text("$term");
    ui.entry("SUPER").set_text("foot");
    ui.click("Save Variable");
    ui.wait_for_text("Variable Already Exists");
    // The first one leaves the settings.
    click(&ui.buttons("Back")[1]);
    assert!(!conf(ui).contains("$term = foot"));
});

gui_test!(
    renames_a_variable,
    [("hypr/hyprland.conf", VARIABLES)],
    |ui| {
        ui.open_settings("variables");
        ui.activate_row("$mainMod");
        assert_eq!(ui.entry("mainMod").text(), "mainMod");
        ui.entry("mainMod").set_text("mod");
        ui.entry("SUPER").set_text("ALT");
        ui.click("Save Variable");
        ui.wait_for_text("Saved successfully");
        assert_eq!(
            conf(ui),
            VARIABLES
                .replace("$mainMod = SUPER", "$mod = ALT")
                .replace("$mainMod", "$mod")
        );
        assert_eq!(ui.env.backups().len(), 1);
        // The list behind the settings follows.
        wait_for("the changed bind", || {
            ui.binds().contains(&"ALT Q exec kitty".to_string())
        });
    }
);

gui_test!(
    uses_a_variable_for_hardcoded_values,
    [("hypr/hyprland.conf", VARIABLES)],
    |ui| {
        ui.open_settings("variables");
        ui.activate_row("$mainMod");
        toggle(ui, "Refactor Keybinds");
        ui.click("Save Variable");
        ui.wait_for_text("Refactored 1 usages");
        assert_eq!(
            conf(ui),
            VARIABLES.replace("bind = SUPER, W", "bind = $mainMod, W")
        );
    }
);

gui_test!(
    deletes_variables,
    [("hypr/hyprland.conf", VARIABLES)],
    |ui| {
        ui.open_settings("variables");
        // Listed by name: $mainMod, $term, $unused
        click(&ui.buttons("Delete")[2]);
        assert_eq!(conf(ui), VARIABLES);
        ui.click("Confirm");
        ui.wait_for_text("Variable deleted");
        let left = VARIABLES.replace("$unused = a & <b>\n", "");
        assert_eq!(conf(ui), left);

        click(&ui.buttons("Delete")[1]);
        ui.wait_for_text("Dependency Detected");
        assert!(ui.shows("'$term' is used in 1 places"));
        assert_eq!(conf(ui), left);
        ui.click("Delete & Replace All References");
        ui.wait_for_text("$mainMod");
        assert_eq!(
            conf(ui),
            left.replace("$term = kitty\n", "")
                .replace("$term", "kitty")
        );
    }
);

gui_test!(
    saves_input_settings,
    [(
        "hypr/hyprland.conf",
        "input {\n    kb_layout = us\n    repeat_rate = 30\n}\nbind = SUPER, Q, killactive\n"
    )],
    |ui| {
        ui.open_settings("input");
        let layout: gtk::Entry = ui.field("Layout");
        assert_eq!(layout.text(), "us");
        assert_eq!(ui.field::<gtk::SpinButton>("Repeat Rate").value(), 30.0);
        layout.set_text("hu");
        ui.field::<gtk::SpinButton>("Repeat Rate").set_value(42.0);
        ui.field::<gtk::DropDown>("Follow Mouse").set_selected(2);
        assert!(conf(ui).contains("kb_layout = us"));
        ui.activate_row("Save Input Configuration");
        ui.wait_for_text("Input configuration saved successfully");
        let text = conf(ui);
        for line in ["kb_layout = hu", "repeat_rate = 42", "follow_mouse = 2"] {
            assert_eq!(text.matches(line).count(), 1, "{line}:\n{text}");
        }
        assert!(text.contains("bind = SUPER, Q, killactive\n"));
    }
);

gui_test!(saves_gestures, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.open_settings("gestures");
    ui.field::<gtk::Switch>("Enable Swipe").set_active(true);
    ui.field::<gtk::SpinButton>("Fingers").set_value(4.0);
    ui.activate_row("Save Gesture Configuration");
    ui.wait_for_text("Gesture configuration saved successfully");
    let text = conf(ui);
    assert!(
        text.contains("gesture = 4, horizontal, workspace"),
        "{text}"
    );
    assert!(text.contains("bind = $mainMod, Q, exec, kitty\n"));
});
