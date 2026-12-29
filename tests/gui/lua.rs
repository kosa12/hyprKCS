//! The same pages with a `hyprland.lua` config. Needs a `lua` program, like the app itself.

use crate::gui_test;
use crate::harness::*;
use gtk::gdk::{Key, ModifierType};
use gtk::prelude::*;
use gtk4 as gtk;

const LUA: &str = r#"local mod = "SUPER"
hl.bind(mod .. " + Q", hl.dsp.exec_cmd("kitty"))
hl.bind(mod .. " + C", hl.dsp.window.close(), { description = "Close it" })
hl.bind(mod .. " + F", function() end)
hl.define_submap("resize", function()
    hl.bind("escape", hl.dsp.submap("reset"))
end)
"#;

const LUA_BINDS: [&str; 4] = [
    "SUPER C window.close",
    "escape submap \"reset\"",
    "SUPER F function hyprland.lua:4",
    "SUPER Q exec kitty",
];

/// The file written by the app. The user's own file only ever gets one `require` line.
fn overlay(ui: &Ui) -> String {
    let main = ui.env.read("hypr/hyprland.lua");
    assert!(main.starts_with(LUA));
    assert_eq!(main.matches("require(\"hyprkcs\")").count(), 1);
    ui.env.read("hypr/hyprkcs.lua")
}

gui_test!(lists_binds, [("hypr/hyprland.lua", LUA)], |ui| {
    ui.wait_for_binds(&LUA_BINDS);
    ui.wait_for_text("window.close");
});

gui_test!(adds_a_bind, [("hypr/hyprland.lua", LUA)], |ui| {
    ui.click("Add New Keybind");
    ui.type_into("Modifiers:", "SUPER");
    ui.type_into("Key / Button:", "W");
    ui.type_into("Dispatcher:", "window.float");
    // Lua answers this with "<name> expected".
    ui.type_into("Arguments:", "{ a. }");
    ui.click("Add Keybind");
    ui.wait_for_text("<name> expected");
    assert_eq!(ui.page(), "add");
    assert_eq!(ui.env.read("hypr/hyprland.lua"), LUA);

    ui.type_into("Arguments:", "");
    ui.click("Add Keybind");
    ui.wait_for_page("home");
    assert!(overlay(ui).contains(r#"hl.bind("SUPER + W", hl.dsp.window.float())"#));
    wait_for("the new row", || {
        ui.binds().contains(&"SUPER W window.float".to_string())
    });
});

gui_test!(edits_and_deletes, [("hypr/hyprland.lua", LUA)], |ui| {
    ui.open("SUPER C window.close");
    assert_eq!(
        ui.field::<gtk::Entry>("Description (Optional):").text(),
        "Close it"
    );
    ui.type_into("Key / Button:", "X");
    ui.click("Save Changes");
    ui.wait_for_page("home");
    overlay(ui);
    ui.wait_for_binds(&[
        LUA_BINDS[1],
        LUA_BINDS[2],
        LUA_BINDS[3],
        "SUPER X window.close",
    ]);
    ui.open("SUPER X window.close");
    ui.click("Delete");
    ui.wait_for_binds(&LUA_BINDS[1..]);
    overlay(ui);
    assert_eq!(ui.env.backups().len(), 2);
});

gui_test!(
    a_function_keeps_its_form_open_with_the_reason,
    [("hypr/hyprland.lua", LUA)],
    |ui| {
        ui.open(LUA_BINDS[2]);
        ui.type_into("Key / Button:", "G");
        ui.click("Save Changes");
        ui.wait_for_text("hyprland.lua:4");
        wait_for("the error", || ui.shows("Error: "));
        assert_eq!(ui.page(), "edit");
        assert_eq!(ui.env.read("hypr/hyprland.lua"), LUA);
    }
);

gui_test!(executes, [("hypr/hyprland.lua", LUA)], |ui| {
    ui.open("SUPER C window.close");
    ui.click("Execute");
    wait_for("hyprctl", || {
        ui.env.hyprctl_calls() == "dispatch hl.dsp.window.close()\n"
    });
});

gui_test!(records, [("hypr/hyprland.lua", LUA)], |ui| {
    ui.click("Add New Keybind");
    ui.click("Record Combo");
    let record = ui.button("Listening...");
    assert!(ui.env.hyprctl_calls().starts_with("eval "));
    assert!(press(&record, Key::t, ModifierType::CONTROL_MASK));
    assert_eq!(ui.field::<gtk::Entry>("Modifiers:").text(), "CONTROL");
    assert_eq!(ui.field::<gtk::Entry>("Key / Button:").text(), "t");
    wait_for("binds to be enabled again", || {
        ui.env.hyprctl_calls().matches("eval ").count() == 2
    });
});

gui_test!(bulk_replaces, [("hypr/hyprland.lua", LUA)], |ui| {
    ui.click("Bulk Replace");
    let targets = on_screen(&ui.window)
        .into_iter()
        .find_map(|w| w.downcast::<gtk::DropDown>().ok())
        .unwrap();
    ui.choose(&targets, "Arguments");
    ui.entry("Text to find...").set_text("kitty");
    ui.entry("New text...").set_text("foot");
    ui.click("emblem-ok-symbolic");
    ui.wait_for_text("Successfully updated 1 keybinds.");
    overlay(ui);
    wait_for("the changed bind", || {
        ui.binds().contains(&"SUPER Q exec foot".to_string())
    });
});

gui_test!(creates_a_submap, [("hypr/hyprland.lua", LUA)], |ui| {
    ui.open_settings("submaps");
    ui.activate_row("Add New Submap");
    ui.entry("e.g. resize").set_text("games");
    ui.click("emblem-ok-symbolic");
    ui.wait_for_text("Set a reset key");
    ui.entry("e.g. SUPER").set_text("SUPER");
    ui.entry("e.g. R").set_text("G");
    ui.entry("e.g. escape").set_text("escape");
    ui.click("emblem-ok-symbolic");
    ui.wait_for_page("settings");
    overlay(ui);
    wait_for("the new binds", || ui.binds().len() == 6);
    assert!(ui.binds().contains(&"SUPER G submap \"games\"".to_string()));
});

gui_test!(
    settings_without_conf_only_pages,
    [("hypr/hyprland.lua", LUA)],
    |ui| {
        ui.open_settings("general");
        let sidebar: gtk::StackSidebar = find(&ui.window).unwrap();
        let stack = sidebar.stack().unwrap();
        for page in ["variables", "input", "gestures"] {
            assert!(stack.child_by_name(page).is_none(), "{page}");
        }
        for page in ["window", "appearance", "hud", "submaps", "ui", "about"] {
            ui.open_settings(page);
        }
    }
);

gui_test!(
    a_broken_config_can_be_repaired,
    [("hypr/hyprland.lua", "hl.bind(\n")],
    |ui| {
        ui.wait_for_text("Could Not Read the Config");
        ui.wait_for_text("hyprland.lua:2: unexpected symbol near <eof>");
        ui.env.write("hypr/hyprland.lua", LUA);
        ui.wait_for_binds(&LUA_BINDS);

        // It can also break while the app is open.
        ui.env.write("hypr/hyprland.lua", "hl.bind(\n");
        ui.wait_for_text("Could Not Read the Config");
        ui.env.write("hypr/hyprland.lua", "");
        ui.wait_for_text("No Keybinds Found");
    }
);
