//! The "Add" and "Edit" pages.

use crate::harness::*;
use crate::{gui_test, BINDS, CONF};
use gtk::gdk::{Key, ModifierType};
use gtk::prelude::*;
use gtk4 as gtk;

const MACRO_ADD: &str = "Enable Chain Actions (Multiple dispatchers)";
const MACRO_EDIT: &str = "Enable Chain Actions (Macro Mode)";
const MOUSE: &str = "Bind to a mouse button instead of a key";

fn conf(ui: &Ui) -> String {
    ui.env.read("hypr/hyprland.conf")
}

fn open_add(ui: &Ui) {
    ui.click("Add New Keybind");
    ui.wait_for_page("add");
}

fn fill(ui: &Ui, mods: &str, key: &str, dispatcher: &str, args: &str) {
    ui.type_into("Modifiers:", mods);
    ui.type_into("Key / Button:", key);
    ui.type_into("Dispatcher:", dispatcher);
    ui.type_into("Arguments:", args);
}

#[allow(deprecated)]
fn choose_submap(ui: &Ui, name: &str) {
    let combo: gtk::ComboBoxText = ui.field("Submap (Optional):");
    let entry = combo.child().and_downcast::<gtk::Entry>().unwrap();
    entry.set_text(name);
}

/// Entries of the chain editor as (dispatcher, arguments).
fn actions(ui: &Ui) -> Vec<(gtk::Entry, gtk::Entry)> {
    let entries = |placeholder: &str| -> Vec<gtk::Entry> {
        on_screen(&ui.window)
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Entry>().ok())
            .filter(|e| e.placeholder_text().is_some_and(|p| p == placeholder))
            .collect()
    };
    entries("Dispatcher")
        .into_iter()
        .zip(entries("Arguments"))
        .collect()
}

gui_test!(adds_a_bind, [("hypr/hyprland.conf", CONF)], |ui| {
    open_add(ui);
    fill(ui, "SUPER ALT", "T", "exec", "foot");
    ui.type_into("Description (Optional):", "Terminal");
    ui.field::<gtk::DropDown>("Behavior (Flags):")
        .set_selected(1);
    ui.click("Add Keybind");
    ui.wait_for_page("home");
    ui.wait_for_text("Keybind added successfully");
    assert_eq!(
        conf(ui),
        format!("{CONF}bindl = SUPER ALT, T, exec, foot # Terminal\n")
    );
    wait_for("the new row", || {
        ui.binds().contains(&"SUPER ALT T exec foot".to_string())
    });

    // The previous config can be restored.
    let backup = &ui.env.backups()[0];
    let saved = std::fs::read_to_string(backup.join("hyprland.conf")).unwrap();
    assert_eq!(saved, CONF);
});

gui_test!(
    adds_a_bind_with_description_flag,
    [("hypr/hyprland.conf", "")],
    |ui| {
        open_add(ui);
        fill(ui, "SUPER", "T", "exec", "foot");
        ui.type_into("Description (Optional):", "Terminal");
        let flags = ui.field::<gtk::DropDown>("Behavior (Flags):");
        ui.choose(&flags, "Description (bindd)");
        ui.click("Add Keybind");
        ui.wait_for_binds(&["SUPER T exec foot"]);
        assert_eq!(conf(ui), "bindd = SUPER, T, Terminal, exec, foot\n");
    }
);

gui_test!(
    adding_needs_a_key_and_a_dispatcher,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        ui.click("Add Keybind");
        ui.wait_for_text("Error: Key cannot be empty");
        ui.type_into("Key / Button:", "T");
        ui.click("Add Keybind");
        ui.wait_for_text("Error: Dispatcher cannot be empty");
        ui.with_tooltip::<gtk::Switch>(MACRO_ADD).set_active(true);
        ui.click("Add Keybind");
        ui.wait_for_text("Error: Macro must have at least one valid action");

        assert_eq!(ui.page(), "add");
        ui.click("Cancel");
        ui.wait_for_page("home");
        assert_eq!(conf(ui), CONF);
        assert!(ui.env.backups().is_empty());
    }
);

gui_test!(
    add_form_starts_empty_every_time,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        fill(ui, "SUPER", "T", "exec", "foot");
        ui.click("Back");
        ui.wait_for_page("home");
        open_add(ui);
        assert_eq!(ui.field::<gtk::Entry>("Key / Button:").text(), "");
    }
);

gui_test!(
    warns_about_a_missing_program,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        fill(ui, "SUPER", "T", "exec", "[float] not-installed --now");
        ui.click("Add Keybind");
        ui.wait_for_text("Command Not Found");
        ui.click("Back");
        assert_eq!(conf(ui), CONF);
        ui.click("Add Keybind");
        ui.click("Add Anyway");
        ui.wait_for_page("home");
        assert!(conf(ui).ends_with("bind = SUPER, T, exec, [float] not-installed --now\n"));
    }
);

gui_test!(
    warns_about_a_conflict_and_suggests_free_keys,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        // Written differently than in the config, but the same keys.
        fill(ui, "mod4", "q", "killactive", "");
        ui.click("Add Keybind");
        ui.wait_for_text("Keybind Conflict");
        assert!(ui.shows("Dispatcher: exec\nArgs: kitty"));
        // Line numbers are shown like in a text editor.
        assert!(ui.shows("hyprland.conf:2"));
        assert_eq!(conf(ui), CONF);

        ui.click("mod4 SHIFT + q");
        assert_eq!(ui.field::<gtk::Entry>("Modifiers:").text(), "mod4 SHIFT");
        ui.click("Add Keybind");
        ui.wait_for_page("home");
        assert!(conf(ui).ends_with("bind = mod4 SHIFT, q, killactive\n"));
    }
);

gui_test!(
    the_same_key_in_another_submap_is_no_conflict,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        fill(ui, "SUPER", "Q", "killactive", "");
        choose_submap(ui, "resize");
        ui.click("Add Keybind");
        ui.wait_for_page("home");
        assert!(conf(ui).ends_with(
            "submap = resize\nbinde = , left, resizeactive, -10 0\nbind = SUPER, Q, killactive\nsubmap = reset\n"
        ));
        assert!(ui.buttons("Resolve Conflicts (2 found)").is_empty());
    }
);

gui_test!(
    adding_to_a_new_submap_creates_it,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        fill(ui, "", "P", "killactive", "");
        choose_submap(ui, "games");
        ui.click("Add Keybind");
        ui.wait_for_page("home");
        assert!(conf(ui).ends_with("\nsubmap = games\nbind = , P, killactive\nsubmap = reset\n"));
    }
);

gui_test!(adds_a_chain, [("hypr/hyprland.conf", CONF)], |ui| {
    open_add(ui);
    ui.type_into("Modifiers:", "SUPER");
    ui.type_into("Key / Button:", "M");
    ui.with_tooltip::<gtk::Switch>(MACRO_ADD).set_active(true);
    ui.click("list-add-symbolic");
    ui.click("list-add-symbolic");
    let rows = actions(ui);
    assert_eq!(rows.len(), 3);
    rows[0].0.set_text("workspace");
    rows[0].1.set_text("2");
    rows[1].0.set_text("to be removed");
    rows[2].0.set_text("exec");
    rows[2].1.set_text("notify-send \"hi there\"");
    click(&ui.buttons("Remove Action")[1]);
    ui.click("Add Keybind");
    ui.wait_for_page("home");
    let line = r#"bind = SUPER, M, exec, bash -c "hyprctl dispatch workspace "2"; hyprctl dispatch exec "notify-send \"hi there\""""#;
    assert!(conf(ui).ends_with(&format!("{line}\n")), "{}", conf(ui));

    // It opens as a chain again.
    wait_for("the new row", || ui.binds().len() == 6);
    let bind = ui.binds().into_iter().find(|b| b.contains(" M ")).unwrap();
    ui.open(&bind);
    assert!(ui.with_tooltip::<gtk::Switch>(MACRO_EDIT).is_active());
    let rows: Vec<_> = actions(ui)
        .iter()
        .map(|(d, a)| format!("{} {}", d.text(), a.text()))
        .collect();
    assert_eq!(rows, ["workspace 2", "exec notify-send \"hi there\""]);
});

gui_test!(adds_a_mouse_bind, [("hypr/hyprland.conf", CONF)], |ui| {
    open_add(ui);
    ui.type_into("Modifiers:", "SUPER");
    ui.type_into("Dispatcher:", "resizewindow");
    ui.with_tooltip::<gtk::Switch>(MOUSE).set_active(true);
    let button = ui.field::<gtk::DropDown>("Key / Button:");
    ui.choose(&button, "Right Click (mouse:273)");
    let flags = ui.field::<gtk::DropDown>("Behavior (Flags):");
    ui.choose(&flags, "Mouse (bindm)");
    ui.click("Add Keybind");
    ui.wait_for_page("home");
    assert!(conf(ui).ends_with("bindm = SUPER, mouse:273, resizewindow\n"));
});

gui_test!(
    records_a_combination,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        let record = ui.button("Record Combo");
        // Keys do nothing before the recorder is started.
        assert!(!press(&record, Key::t, ModifierType::SUPER_MASK));
        ui.click("Record Combo");
        ui.button("Listening...");
        // The user's own binds must not fire meanwhile.
        assert!(ui
            .env
            .hyprctl_calls()
            .contains("dispatch submap hyprkcs_blocking"));

        assert!(!press(&record, Key::Super_L, ModifierType::empty()));
        let mods = ModifierType::SUPER_MASK | ModifierType::SHIFT_MASK;
        assert!(press(&record, Key::Return, mods));
        assert_eq!(ui.field::<gtk::Entry>("Modifiers:").text(), "SUPER SHIFT");
        assert_eq!(ui.field::<gtk::Entry>("Key / Button:").text(), "Return");
        ui.button("Record Combo");
        wait_for("binds to be enabled again", || {
            ui.env.hyprctl_calls().ends_with("reload\n")
        });
    }
);

gui_test!(
    recording_can_be_stopped,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        ui.type_into("Key / Button:", "T");
        ui.click("Record Combo");
        ui.click("Listening...");
        ui.button("Record Combo");
        assert_eq!(ui.field::<gtk::Entry>("Key / Button:").text(), "T");
        wait_for("binds to be enabled again", || {
            ui.env.hyprctl_calls().ends_with("reload\n")
        });
    }
);

gui_test!(
    leaving_while_recording_enables_binds_again,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        ui.click("Record Combo");
        ui.click("Cancel");
        ui.wait_for_page("home");
        wait_for("binds to be enabled again", || {
            ui.env.hyprctl_calls().ends_with("reload\n")
        });
    }
);

gui_test!(
    closing_while_recording_enables_binds_again,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        open_add(ui);
        ui.click("Record Combo");
        ui.click("Close Application");
        // Right away, the process may be gone a moment later.
        assert!(ui.env.hyprctl_calls().ends_with("reload\n"));
    }
);

gui_test!(
    execute_runs_the_action_without_saving,
    [(
        "hypr/hyprland.conf",
        "$term = kitty\nbind = SUPER, Q, killactive\n"
    )],
    |ui| {
        open_add(ui);
        ui.type_into("Dispatcher:", "exec");
        ui.type_into("Arguments:", "$term --hold");
        ui.click("Execute");
        wait_for("hyprctl", || {
            ui.env.hyprctl_calls() == "dispatch exec kitty --hold\n"
        });
        ui.click("Cancel");

        ui.open("SUPER Q killactive");
        ui.click("Execute");
        wait_for("hyprctl", || {
            ui.env.hyprctl_calls().ends_with("dispatch killactive\n")
        });
        assert!(ui.env.backups().is_empty());
    }
);

gui_test!(edits_a_bind, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.wait_for_binds(&BINDS);
    ui.open("SUPER SHIFT 1 movetoworkspace 1");
    assert_eq!(ui.field::<gtk::Entry>("Modifiers:").text(), "SUPER SHIFT");
    assert_eq!(ui.field::<gtk::Entry>("Key / Button:").text(), "1");
    assert_eq!(
        ui.field::<gtk::Entry>("Description (Optional):").text(),
        "Move there"
    );
    fill(ui, "SUPER CTRL", "2", "workspace", "2");
    ui.type_into("Description (Optional):", "Go there");
    let flags = ui.field::<gtk::DropDown>("Behavior (Flags):");
    ui.choose(&flags, "Repeat (binde)");
    ui.click("Save Changes");
    ui.wait_for_page("home");
    ui.wait_for_text("Keybind saved");
    assert_eq!(
        conf(ui),
        CONF.replace(
            "bind = SUPER SHIFT, 1, movetoworkspace, 1 # Move there",
            "binde = SUPER CTRL, 2, workspace, 2 # Go there"
        )
    );
    wait_for("the changed row", || {
        ui.binds().contains(&"SUPER CTRL 2 workspace 2".to_string())
    });
    assert_eq!(ui.env.backups().len(), 1);
});

const WITH_VARIABLES: &str = "\
$mainMod = SUPER
$term = kitty
bind = $mainMod SHIFT, Q, exec, $term --hold $undefined
bindd = $mainMod, W, Open, exec, $term
";

gui_test!(
    editing_keeps_variables,
    [("hypr/hyprland.conf", WITH_VARIABLES)],
    |ui| {
        ui.open("SUPER SHIFT Q exec kitty --hold $undefined");
        ui.type_into("Key / Button:", "E");
        ui.type_into("Arguments:", "kitty --class kitty");
        ui.click("Save Changes");
        ui.wait_for_page("home");
        let edited = WITH_VARIABLES.replace(
            "Q, exec, $term --hold $undefined",
            "E, exec, $term --class kitty",
        );
        assert_eq!(conf(ui), edited);

        // Other modifiers: the variable no longer fits.
        ui.open("SUPER W exec kitty");
        ui.type_into("Modifiers:", "ALT");
        ui.click("Save Changes");
        ui.wait_for_page("home");
        assert_eq!(
            conf(ui),
            edited.replace("bindd = $mainMod, W", "bindd = ALT, W")
        );
    }
);

gui_test!(
    cloning_and_moving_keep_variables,
    [("hypr/hyprland.conf", WITH_VARIABLES)],
    |ui| {
        ui.open("SUPER W exec kitty");
        ui.type_into("Modifiers:", "SUPER ALT");
        ui.click("Save as a new keybind");
        ui.wait_for_page("home");
        assert_eq!(
            conf(ui),
            format!("{WITH_VARIABLES}bindd = $mainMod ALT, W, Open, exec, $term\n")
        );

        ui.open("SUPER W exec kitty");
        choose_submap(ui, "games");
        ui.click("Save Changes");
        ui.wait_for_page("home");
        assert!(conf(ui).ends_with(
            "\nsubmap = games\nbindd = $mainMod, W, Open, exec, $term\nsubmap = reset\n"
        ));
    }
);

gui_test!(
    a_description_can_be_removed,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.open("SUPER SHIFT 1 movetoworkspace 1");
        ui.type_into("Description (Optional):", "");
        ui.click("Save Changes");
        ui.wait_for_page("home");
        assert_eq!(conf(ui), CONF.replace(" # Move there", ""));
    }
);

gui_test!(
    editing_validates_input,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.open("SUPER F fullscreen 0");
        ui.type_into("Key / Button:", " ");
        ui.click("Save Changes");
        ui.wait_for_text("Error: Key cannot be empty");
        fill(ui, "SUPER", "F", "", "");
        ui.click("Save Changes");
        ui.wait_for_text("Error: Dispatcher cannot be empty");
        fill(ui, "SUPER", "F", "exec", "not-installed");
        ui.click("Save Changes");
        ui.wait_for_text("Command Not Found");
        assert_eq!(conf(ui), CONF);
        ui.click("Save Anyway");
        ui.wait_for_page("home");
        assert!(conf(ui).contains("bind = $mainMod, F, exec, not-installed\n"));
    }
);

gui_test!(
    editing_only_conflicts_with_other_binds,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.open("SUPER F fullscreen 0");
        ui.type_into("Key / Button:", "Q");
        ui.click("Save Changes");
        ui.wait_for_text("Keybind Conflict");
        ui.click("Back");
        assert_eq!(conf(ui), CONF);
        // Its own keys are free.
        ui.type_into("Key / Button:", "F");
        ui.type_into("Arguments:", "1");
        ui.click("Save Changes");
        ui.wait_for_page("home");

        wait_for("the changed row", || {
            ui.binds().contains(&"SUPER F fullscreen 1".to_string())
        });
        ui.open("SUPER F fullscreen 1");
        ui.type_into("Key / Button:", "Q");
        ui.click("Save Changes");
        ui.click("Save Anyway");
        wait_for("the conflict button", || {
            ui.buttons("Resolve Conflicts (2 found)").len() == 1
        });
    }
);

gui_test!(
    moves_a_bind_to_another_submap,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.open("SUPER F fullscreen 0");
        choose_submap(ui, "resize");
        ui.click("Save Changes");
        ui.wait_for_page("home");
        ui.wait_for_text("Keybind moved and saved");
        let text = conf(ui);
        assert_eq!(text.matches("fullscreen").count(), 1);
        assert!(text.ends_with("-10 0\nbind = $mainMod, F, fullscreen, 0\nsubmap = reset\n"));
    }
);

gui_test!(clones_a_bind, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.open("SUPER Q exec kitty");
    ui.type_into("Key / Button:", "W");
    ui.click("Save as a new keybind");
    ui.wait_for_page("home");
    ui.wait_for_text("Keybind cloned successfully");
    assert_eq!(conf(ui), format!("{CONF}bind = $mainMod, W, exec, kitty\n"));
});

gui_test!(deletes_a_bind, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.open("SUPER mouse:272 movewindow");
    assert!(ui.with_tooltip::<gtk::Switch>(MOUSE).is_active());
    ui.click("Delete");
    ui.wait_for_page("home");
    ui.wait_for_text("Keybind deleted");
    assert_eq!(
        conf(ui),
        CONF.replace("bindm = SUPER, mouse:272, movewindow\n", "")
    );
    wait_for("the row to go", || ui.binds().len() == 4);
    assert_eq!(ui.env.backups().len(), 1);
});

gui_test!(
    edits_a_sourced_file,
    [
        (
            "hypr/hyprland.conf",
            "source = ./keys.conf\nbind = SUPER, A, killactive\n"
        ),
        ("hypr/keys.conf", "bind = SUPER, B, killactive\n")
    ],
    |ui| {
        ui.open("SUPER B killactive");
        ui.type_into("Dispatcher:", "pin");
        ui.click("Save Changes");
        ui.wait_for_binds(&["SUPER A killactive", "SUPER B pin"]);
        assert_eq!(ui.env.read("hypr/keys.conf"), "bind = SUPER, B, pin\n");
    }
);

gui_test!(
    a_failed_save_keeps_the_form_open,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.open("SUPER Q exec kitty");
        ui.env.write("hypr/hyprland.conf", "# replaced <&>\n");
        ui.type_into("Key / Button:", "W");
        ui.click("Save Changes");
        ui.wait_for_text("Error: The config changed on disk, reload and try again");
        assert_eq!(ui.page(), "edit");
        assert_eq!(conf(ui), "# replaced <&>\n");
    }
);

gui_test!(
    stale_delete_keeps_the_replacement_line,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.open("SUPER Q exec kitty");
        let changed = format!("$term = foot\n{CONF}");
        ui.env.write("hypr/hyprland.conf", &changed);
        ui.click("Delete");
        ui.wait_for_text("Error: The config changed on disk, reload and try again");
        assert_eq!(conf(ui), changed);
    }
);

gui_test!(
    failed_backup_blocks_deletion,
    [("hypr/hyprland.conf", CONF), ("hypr/backups", "occupied")],
    |ui| {
        ui.open("SUPER Q exec kitty");
        ui.click("Delete");
        wait_for("the backup error", || {
            texts(&ui.window)
                .iter()
                .any(|t| t.starts_with("Auto-backup failed:"))
        });
        assert_eq!(conf(ui), CONF);
        assert_eq!(ui.page(), "edit");
    }
);

gui_test!(
    combined_flags_survive_edit_and_clone,
    [(
        "hypr/hyprland.conf",
        "bindld = SUPER, A, Launch, exec, kitty\n"
    )],
    |ui| {
        ui.open("SUPER A exec kitty");
        ui.type_into("Key / Button:", "B");
        ui.click("Save as a new keybind");
        ui.wait_for_page("home");
        ui.open("SUPER A exec kitty");
        ui.type_into("Key / Button:", "C");
        ui.click("Save Changes");
        ui.wait_for_page("home");
        assert_eq!(
            conf(ui),
            "bindld = SUPER, C, Launch, exec, kitty\nbindld = SUPER, B, Launch, exec, kitty\n"
        );
    }
);

gui_test!(
    moves_in_one_replacement_before_compact_reset,
    [(
        "hypr/hyprland.conf",
        "bind = SUPER, Q, exec, kitty\nsubmap=resize # mode\nsubmap=reset\n"
    )],
    |ui| {
        use std::io::Read;
        ui.open("SUPER Q exec kitty");
        let mut previous = std::fs::File::open(ui.env.config("hypr/hyprland.conf")).unwrap();
        let before = conf(ui);
        choose_submap(ui, "resize");
        ui.click("Save Changes");
        ui.wait_for_page("home");
        assert_eq!(
            conf(ui),
            "submap=resize # mode\nbind = SUPER, Q, exec, kitty\nsubmap=reset\n"
        );
        let mut old = String::new();
        previous.read_to_string(&mut old).unwrap();
        assert_eq!(old, before);
    }
);
