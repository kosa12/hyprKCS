use crate::parser;
use crate::ui::utils::{
    create_page_header, create_suggested_button, perform_backup, reload_keybinds,
};
use gtk::{gio, prelude::*};
use gtk4 as gtk;
use libadwaita as adw;

pub fn create_add_submap_wizard(
    stack: &gtk::Stack,
    model: &gio::ListStore,
    toast_overlay: &adw::ToastOverlay,
    default_submap: Option<String>,
) -> gtk::Widget {
    let container = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .vexpand(true)
        .build();

    let stack_c = stack.clone();
    let header = create_page_header(
        "Add New Submap",
        Some("Create a new Hyprland mode (submap)"),
        "Back",
        move || {
            stack_c.set_visible_child_name("settings");
        },
    );
    container.append(&header);

    // --- FORM ---
    let form_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .css_classes(["card"])
        .margin_start(24)
        .margin_end(24)
        .margin_top(12)
        .build();

    let grid = gtk::Grid::builder()
        .column_spacing(12)
        .row_spacing(12)
        .margin_start(12)
        .margin_end(12)
        .margin_top(12)
        .margin_bottom(12)
        .build();

    let lbl_name = gtk::Label::builder()
        .label("Submap Name:")
        .halign(gtk::Align::Start)
        .build();
    let entry_name = gtk::Entry::builder()
        .placeholder_text("e.g. resize")
        .hexpand(true)
        .build();

    let lbl_enter_mods = gtk::Label::builder()
        .label("Enter Modifiers:")
        .halign(gtk::Align::Start)
        .build();
    let entry_enter_mods = gtk::Entry::builder()
        .placeholder_text("e.g. SUPER")
        .hexpand(true)
        .build();

    let lbl_enter_key = gtk::Label::builder()
        .label("Enter Key:")
        .halign(gtk::Align::Start)
        .build();
    let entry_enter_key = gtk::Entry::builder()
        .placeholder_text("e.g. R")
        .hexpand(true)
        .build();

    let lbl_reset = gtk::Label::builder()
        .label("Reset Key:")
        .halign(gtk::Align::Start)
        .build();
    let entry_reset = gtk::Entry::builder()
        .placeholder_text("e.g. escape")
        .hexpand(true)
        .build();

    grid.attach(&lbl_name, 0, 0, 1, 1);
    grid.attach(&entry_name, 1, 0, 1, 1);

    grid.attach(&lbl_enter_mods, 0, 1, 1, 1);
    grid.attach(&entry_enter_mods, 1, 1, 1, 1);

    grid.attach(&lbl_enter_key, 0, 2, 1, 1);
    grid.attach(&entry_enter_key, 1, 2, 1, 1);

    grid.attach(&lbl_reset, 0, 3, 1, 1);
    grid.attach(&entry_reset, 1, 3, 1, 1);

    form_box.append(&grid);
    container.append(&form_box);

    let info_label = gtk::Label::builder()
        .label("Adding a submap will append a new block to your Hyprland config.\nThe reset key will be bound to exit the mode.")
        .css_classes(["dim-label", "caption"])
        .halign(gtk::Align::Start)
        .margin_start(24)
        .margin_top(6)
        .build();
    container.append(&info_label);

    let caution_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .margin_start(24)
        .margin_end(24)
        .margin_top(12)
        .build();

    let caution_icon = gtk::Image::builder()
        .icon_name("dialog-information-symbolic")
        .css_classes(["suggested-action"])
        .build();
    let caution_label = gtk::Label::builder()
        .label("Tip: If you use a custom default submap (e.g. 'global'), ensure it is set in Settings > General so the wizard can place keybinds correctly.")
        .css_classes(["dim-label", "caption"])
        .wrap(true)
        .halign(gtk::Align::Start)
        .build();

    caution_box.append(&caution_icon);
    caution_box.append(&caution_label);
    container.append(&caution_box);

    // Spacer
    let spacer = gtk::Box::builder().vexpand(true).build();
    container.append(&spacer);

    // --- ACTIONS ---
    let action_bar = gtk::CenterBox::builder()
        .margin_top(12)
        .margin_start(24)
        .margin_end(24)
        .build();

    let apply_btn = create_suggested_button("Create Submap", Some("emblem-ok-symbolic"));
    action_bar.set_end_widget(Some(&apply_btn));
    container.append(&action_bar);

    // --- LOGIC ---
    let model_c = model.clone();
    let toast_overlay_c = toast_overlay.clone();
    let stack_c = stack.clone();
    let entry_name_c = entry_name.clone();
    let entry_enter_mods_c = entry_enter_mods.clone();
    let entry_enter_key_c = entry_enter_key.clone();
    let entry_reset_c = entry_reset.clone();
    let default_submap_c = default_submap.clone();

    apply_btn.connect_clicked(move |_| {
        let name = entry_name_c.text().trim().to_string();
        let enter_mods = entry_enter_mods_c.text().trim().to_string();
        let enter_key = entry_enter_key_c.text().trim().to_string();
        let reset_key = entry_reset_c.text().trim().to_string();

        if name.is_empty() {
            let toast = adw::Toast::builder()
                .title("Submap name cannot be empty")
                .timeout(crate::config::constants::TOAST_TIMEOUT)
                .build();
            toast_overlay_c.add_toast(toast);
            return;
        }

        if let Ok(config_path) = parser::get_config_path() {
            let exit_target = default_submap_c.as_deref().unwrap_or("reset");

            if let Err(e) = perform_backup(false) {
                eprintln!("Auto-backup failed: {}", e);
            }

            // 1. Create Submap Block
            if let Err(e) = parser::create_submap_block(
                config_path.clone(),
                &name,
                if reset_key.is_empty() {
                    None
                } else {
                    Some(&reset_key)
                },
                exit_target,
            ) {
                let toast = adw::Toast::builder()
                    .title(gtk::glib::markup_escape_text(&format!(
                        "Failed to create submap: {}",
                        e
                    )))
                    .timeout(crate::config::constants::TOAST_TIMEOUT)
                    .build();
                toast_overlay_c.add_toast(toast);
                return;
            }

            // 2. Add Entry Bind (if specified)
            if !enter_key.is_empty() {
                let target = if parser::lua::is_lua_path(&config_path) {
                    parser::lua::lua_quote(&name)
                } else {
                    name.clone()
                };
                let entry_bind = parser::add_keybind(
                    config_path,
                    &enter_mods,
                    &enter_key,
                    "submap",
                    &target,
                    default_submap_c.clone(), // Parent submap (Root or Custom)
                    None,
                    "",
                );
                if let Err(e) = entry_bind {
                    let toast = adw::Toast::builder()
                        .title(gtk::glib::markup_escape_text(&format!(
                            "Submap created without entry key: {}",
                            e
                        )))
                        .timeout(crate::config::constants::TOAST_TIMEOUT)
                        .build();
                    toast_overlay_c.add_toast(toast);
                    reload_keybinds(&model_c);
                    return;
                }
            }

            reload_keybinds(&model_c);

            let toast = adw::Toast::builder()
                .title(gtk::glib::markup_escape_text(&format!(
                    "Submap '{}' created successfully",
                    name
                )))
                .timeout(crate::config::constants::TOAST_TIMEOUT)
                .build();
            toast_overlay_c.add_toast(toast);

            stack_c.set_visible_child_name("settings");
        }
    });

    container.upcast()
}
