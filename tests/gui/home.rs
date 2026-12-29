//! The main window: list, search, filters, favorites, keyboard shortcuts.

use crate::harness::*;
use crate::{gui_test, BINDS, CONF};
use gtk::gdk::{Key, ModifierType};
use gtk::prelude::*;
use gtk4 as gtk;

const NONE: ModifierType = ModifierType::empty();

fn category(ui: &Ui, name: &str) {
    ui.choose(&ui.with_tooltip("Filter by Category"), name);
}

fn search_entry(ui: &Ui) -> gtk::SearchEntry {
    find(&ui.window).unwrap()
}

/// Whether typing would go into `widget`.
fn is_focused(ui: &Ui, widget: &impl IsA<gtk::Widget>) -> bool {
    gtk::prelude::RootExt::focus(&ui.window)
        .is_some_and(|f| f.is_ancestor(widget) || &f == widget.upcast_ref::<gtk::Widget>())
}

gui_test!(lists_all_binds, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.wait_for_binds(&BINDS);
    // Not only in the model: the rows are really drawn.
    for text in ["SUPER SHIFT", "movetoworkspace", "kitty", "Arguments"] {
        ui.wait_for_text(text);
    }
    assert_eq!(ui.page(), "home");
});

gui_test!(
    starts_with_an_empty_config,
    [("hypr/hyprland.conf", "")],
    |ui| {
        ui.wait_for_text("No Keybinds Found");
        ui.click("Add New Keybind");
        ui.entry("e.g. Q").set_text("Q");
        ui.entry("e.g. exec").set_text("killactive");
        ui.click("Add Keybind");
        ui.wait_for_binds(&["Q killactive"]);
        ui.wait_for_text("killactive");
        assert!(!ui.shows("No Keybinds Found"));
    }
);

gui_test!(
    marks_conflicting_and_broken_binds,
    [(
        "hypr/hyprland.conf",
        "bind = SUPER, Q, exec, kitty\nbind = SUPER, Q, killactive\nbind = SUPER, X, exec, not-installed\n"
    )],
    |ui| {
        ui.wait_for_text("not-installed");
        ui.with_tooltip::<gtk::Image>("Conflicts with: killactive");
        ui.with_tooltip::<gtk::Image>("Conflicts with: exec kitty");
        ui.with_tooltip::<gtk::Image>("Executable not found: not-installed");
        ui.button("Resolve Conflicts (2 found)");
    }
);

gui_test!(searches, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.search("KITTY");
    ui.wait_for_binds(&["SUPER Q exec kitty"]);
    ui.search("mod:shift");
    ui.wait_for_binds(&["SUPER SHIFT 1 movetoworkspace 1"]);
    ui.search("key:f action:full");
    ui.wait_for_binds(&["SUPER F fullscreen 0"]);
    ui.search("desc:there");
    ui.wait_for_binds(&["SUPER SHIFT 1 movetoworkspace 1"]);
    ui.search("no such bind");
    ui.wait_for_binds(&[]);
    ui.wait_for_text("No Keybinds Found");
    ui.search("");
    ui.wait_for_binds(&BINDS);
    ui.wait_for_text("movetoworkspace");
});

gui_test!(
    filters_by_category_and_submap,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        category(ui, "Workspace");
        ui.wait_for_binds(&["SUPER SHIFT 1 movetoworkspace 1"]);
        category(ui, "Window");
        ui.wait_for_binds(&[
            "SUPER F fullscreen 0",
            "left resizeactive -10 0",
            "SUPER mouse:272 movewindow",
        ]);
        category(ui, "Custom");
        ui.wait_for_binds(&["SUPER Q exec kitty"]);
        category(ui, "Mouse");
        ui.wait_for_binds(&["SUPER mouse:272 movewindow"]);
        category(ui, "Media");
        ui.wait_for_binds(&[]);

        category(ui, "Window");
        let submap: gtk::DropDown = ui.with_tooltip("Filter by Submap");
        ui.choose(&submap, "resize");
        ui.wait_for_binds(&["left resizeactive -10 0"]);
        // All filters apply together.
        ui.search("fullscreen");
        ui.wait_for_binds(&[]);
        ui.choose(&submap, "All Submaps");
        ui.wait_for_binds(&["SUPER F fullscreen 0"]);
    }
);

gui_test!(
    keeps_the_submap_filter_after_an_edit,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        let submap: gtk::DropDown = ui.with_tooltip("Filter by Submap");
        ui.choose(&submap, "resize");
        ui.open("left resizeactive -10 0");
        ui.type_into("Arguments:", "-20 0");
        ui.click("Save Changes");
        ui.wait_for_binds(&["left resizeactive -20 0"]);
    }
);

gui_test!(
    starts_in_the_default_submap,
    [
        ("hypr/hyprland.conf", CONF),
        ("hyprkcs/hyprkcs.conf", "defaultSubmap = resize\n")
    ],
    |ui| {
        ui.wait_for_binds(&["left resizeactive -10 0"]);
        // The user can leave it, and a reload does not bring it back.
        ui.choose(&ui.with_tooltip("Filter by Submap"), "All Submaps");
        ui.wait_for_binds(&BINDS);
        ui.open("SUPER Q exec kitty");
        ui.type_into("Key / Button:", "W");
        ui.click("Save Changes");
        wait_for("the reload", || {
            ui.binds().contains(&"SUPER W exec kitty".to_string())
        });
        assert_eq!(ui.binds().len(), 5);
    }
);

gui_test!(favorites, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.search("kitty");
    ui.wait_for_binds(&["SUPER Q exec kitty"]);
    wait_for("one star", || ui.buttons("non-starred-symbolic").len() == 1);
    ui.click("non-starred-symbolic");
    ui.button("starred-symbolic");
    ui.search("");
    ui.wait_for_binds(&BINDS);

    category(ui, "Favorites");
    ui.wait_for_binds(&["SUPER Q exec kitty"]);
    assert_eq!(
        ui.env.read("hyprkcs/favorites.json"),
        "SUPER|Q||exec|kitty\n"
    );
    // Removing the star removes it from the filtered list too.
    wait_for("one star", || ui.buttons("starred-symbolic").len() == 1);
    ui.click("starred-symbolic");
    ui.wait_for_binds(&[]);
    assert_eq!(ui.env.read("hyprkcs/favorites.json"), "");
});

gui_test!(
    remembers_favorites,
    [
        ("hypr/hyprland.conf", CONF),
        ("hyprkcs/favorites.json", "SUPER|F||fullscreen|0\n")
    ],
    |ui| {
        ui.wait_for_binds(&BINDS);
        category(ui, "Favorites");
        ui.wait_for_binds(&["SUPER F fullscreen 0"]);
    }
);

gui_test!(sorts_by_column, [("hypr/hyprland.conf", CONF)], |ui| {
    let columns = ui.list().columns();
    let action = (0..columns.n_items())
        .filter_map(|i| columns.item(i).and_downcast::<gtk::ColumnViewColumn>())
        .find(|c| c.title().is_some_and(|t| t == "Action"))
        .unwrap();
    ui.list()
        .sort_by_column(Some(&action), gtk::SortType::Descending);
    let dispatchers: Vec<String> = ui
        .bind_objects()
        .iter()
        .map(|o| o.property("dispatcher"))
        .collect();
    assert_eq!(
        dispatchers,
        [
            "resizeactive",
            "movewindow",
            "movetoworkspace",
            "fullscreen",
            "exec"
        ]
    );
});

gui_test!(
    shortcuts_focus_search_and_list,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        let search = search_entry(ui);
        assert!(is_focused(ui, &search), "search is focused at startup");

        assert!(press(&ui.window, Key::Down, NONE));
        assert!(is_focused(ui, &ui.list()));
        assert!(press(&ui.window, Key::slash, NONE));
        assert!(is_focused(ui, &search));

        press(&ui.window, Key::Down, NONE);
        assert!(press(&ui.window, Key::f, ModifierType::CONTROL_MASK));
        assert!(is_focused(ui, &search));
    }
);

gui_test!(
    slash_can_be_typed_into_the_search,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        assert!(is_focused(ui, &search_entry(ui)));
        assert!(!press(&ui.window, Key::slash, NONE));
    }
);

gui_test!(
    return_edits_the_selected_bind,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.search("fullscreen");
        ui.wait_for_binds(&["SUPER F fullscreen 0"]);
        assert!(press(&ui.window, Key::Return, NONE));
        ui.wait_for_page("edit");
        assert_eq!(ui.field::<gtk::Entry>("Dispatcher:").text(), "fullscreen");
        // Return belongs to the form now.
        assert!(!press(&ui.window, Key::Return, NONE));
    }
);

gui_test!(
    escape_goes_back_then_clears_then_closes,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.search("kitty");
        ui.wait_for_binds(&["SUPER Q exec kitty"]);
        ui.click("Add New Keybind");
        ui.wait_for_page("add");

        assert!(press(&ui.window, Key::Escape, NONE));
        ui.wait_for_page("home");
        assert_eq!(search_entry(ui).text(), "kitty");
        assert!(press(&ui.window, Key::Escape, NONE));
        ui.wait_for_binds(&BINDS);
        assert!(press(&ui.window, Key::Escape, NONE));
        wait_for("the window to close", || ui.app.windows().is_empty());
    }
);

gui_test!(close_button_closes, [("hypr/hyprland.conf", CONF)], |ui| {
    ui.click("Close Application");
    wait_for("the window to close", || ui.app.windows().is_empty());
});

gui_test!(
    starting_again_closes_the_window,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        ui.app.activate();
        wait_for("the window to close", || ui.app.windows().is_empty());
    }
);

gui_test!(
    reloads_when_the_config_changes_on_disk,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        let changed = format!("{CONF}bind = SUPER, Z, killactive\n");
        ui.env.write("hypr/hyprland.conf", &changed);
        wait_for("the new bind", || {
            ui.binds().contains(&"SUPER Z killactive".to_string())
        });
        assert_eq!(ui.binds().len(), 6);
    }
);

gui_test!(
    edits_the_right_line_after_lines_moved_on_disk,
    [("hypr/hyprland.conf", CONF)],
    |ui| {
        // The binds stay the same, only their line numbers change.
        let moved = format!("# one\n# two\n{CONF}");
        ui.env.write("hypr/hyprland.conf", &moved);
        let line = || {
            let binds = ui.bind_objects();
            binds.last().unwrap().property::<u64>("line-number")
        };
        wait_for("the new line numbers", || line() == 3);
        ui.open("SUPER Q exec kitty");
        ui.click("Delete");
        ui.wait_for_page("home");
        assert_eq!(
            ui.env.read("hypr/hyprland.conf"),
            moved.replace("bind = $mainMod, Q, exec, kitty\n", "")
        );
    }
);

gui_test!(
    backs_up_on_request,
    [
        ("hypr/hyprland.conf", CONF),
        ("hypr/conf.d/extra.conf", "# extra\n")
    ],
    |ui| {
        ui.click("Backup Current Config");
        ui.wait_for_text("Backed up 2 files to");
        let backups = ui.env.backups();
        assert_eq!(backups.len(), 1);
        let saved = std::fs::read_to_string(backups[0].join("hyprland.conf")).unwrap();
        assert_eq!(saved, CONF);
        assert!(backups[0].join("conf.d/extra.conf").exists());
    }
);

gui_test!(
    reloads_new_wildcard_sources,
    [
        ("hypr/hyprland.conf", "source = ./conf.d/*.conf\n"),
        ("hypr/conf.d/a.conf", "bind = SUPER, A, exec, kitty\n")
    ],
    |ui| {
        ui.wait_for_binds(&["SUPER A exec kitty"]);
        ui.env
            .write("hypr/conf.d/b.conf", "bind = SUPER, B, killactive\n");
        ui.wait_for_binds(&["SUPER A exec kitty", "SUPER B killactive"]);
        ui.env
            .write("hypr/conf.d/b.conf", "bind = SUPER, C, killactive\n");
        ui.wait_for_binds(&["SUPER A exec kitty", "SUPER C killactive"]);
    }
);
