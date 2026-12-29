use crate::keybind_object::KeybindObject;
use crate::parser;
use crate::ui::utils::clone::{create_clone_button, CloneContext};
use crate::ui::utils::components::{
    create_flags_dropdown, create_mouse_button_dropdown, create_recorder_row, get_flag_from_index,
    get_index_from_flag, get_index_from_mouse_code, get_mouse_code_from_index,
};
use crate::ui::utils::conflicts::{check_conflict, generate_suggestions};
use crate::ui::utils::macro_builder::{compile_macro, create_macro_row, parse_macro};
use crate::ui::utils::{
    command_exists, create_destructive_button, create_form_group, create_page_header,
    create_pill_button, create_suggested_button, execute_keybind, perform_backup, reload_keybinds,
    setup_dispatcher_completion,
};
use gtk::glib;
use gtk::{gio, prelude::*};
use gtk4 as gtk;
use libadwaita as adw;
use std::path::PathBuf;
use std::rc::Rc;

pub fn create_edit_view(
    stack: &gtk::Stack,
    obj: KeybindObject,
    model: &gio::ListStore,
    column_view: &gtk::ColumnView,
    selection_model: &gtk::SingleSelection,
    toast_overlay: &adw::ToastOverlay,
    _editing_page: &gtk::Box,
) -> gtk::Widget {
    // We use a local stack to switch between the Edit Form and the Confirmation View
    let local_stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::SlideLeftRight)
        .build();

    let container = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();

    local_stack.add_named(&container, Some("form"));

    // Extract properties early
    let current_mods = obj.property::<String>("mods");
    let current_key = obj.property::<String>("key");
    let current_dispatcher = obj.property::<String>("dispatcher");
    let current_args = obj.property::<String>("args");
    let line_number = obj.property::<u64>("line-number") as usize;
    let file_path_display = obj.property::<String>("file-path");

    let (display_mods, mods_had_prefix) = if let Some(stripped) = current_mods.strip_prefix('$') {
        (stripped.to_string(), true)
    } else {
        (current_mods.clone(), false)
    };

    let (display_args, args_had_prefix) = if let Some(stripped) = current_args.strip_prefix('$') {
        (stripped.to_string(), true)
    } else {
        (current_args.clone(), false)
    };

    // Check if current bind is a macro
    let parsed_macro = parse_macro(&current_dispatcher, &current_args);
    let is_macro = parsed_macro.is_some();

    let stack_weak = stack.downgrade();
    let subtitle = if !file_path_display.is_empty() {
        Some(format!("Source: {}", file_path_display))
    } else {
        None
    };

    let header = create_page_header("Edit Keybind", subtitle.as_deref(), "Back", move || {
        if let Some(s) = stack_weak.upgrade() {
            s.set_visible_child_name("home");
        }
    });

    container.append(&header);

    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .build();

    let form_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .build();
    scroll.set_child(Some(&form_box));
    container.append(&scroll);

    let entry_mods = gtk::Entry::builder()
        .text(&display_mods)
        .activates_default(true)
        .build();
    if mods_had_prefix {
        entry_mods.set_placeholder_text(Some("Variable '$' will be added automatically"));
    }

    let entry_key = gtk::Entry::builder()
        .text(&current_key)
        .activates_default(true)
        .build();
    crate::ui::utils::setup_key_completion(&entry_key);

    let mouse_dropdown = create_mouse_button_dropdown();
    let is_mouse_bind = current_key.starts_with("mouse:") || current_key.starts_with("mouse_");

    if is_mouse_bind {
        mouse_dropdown.set_selected(get_index_from_mouse_code(&current_key));
    }

    entry_key.set_visible(!is_mouse_bind);
    mouse_dropdown.set_visible(is_mouse_bind);

    let key_container = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .build();
    key_container.append(&entry_key);
    key_container.append(&mouse_dropdown);

    let macro_switch = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .active(is_macro)
        .tooltip_text("Enable Chain Actions (Macro Mode)")
        .build();

    let mouse_switch = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .active(is_mouse_bind)
        .tooltip_text("Bind to a mouse button instead of a key")
        .build();

    // Visibility logic
    let entry_key_c_vis = entry_key.clone();
    let mouse_dropdown_c_vis = mouse_dropdown.clone();

    mouse_switch.connect_state_set(move |_, state| {
        entry_key_c_vis.set_visible(!state);
        mouse_dropdown_c_vis.set_visible(state);
        glib::Propagation::Proceed
    });

    let recorder_box = create_recorder_row(
        &entry_mods,
        &entry_key,
        &macro_switch,
        Some(&mouse_switch),
        None,
    );

    // Add Mouse Switch to recorder row area

    form_box.append(&recorder_box);

    form_box.append(&create_form_group("Modifiers:", &entry_mods));
    form_box.append(&create_form_group("Key / Button:", &key_container));

    let current_flags = obj.property::<String>("flags");
    let flags_dropdown = create_flags_dropdown();
    flags_dropdown.set_selected(get_index_from_flag(&current_flags));
    form_box.append(&create_form_group("Behavior (Flags):", &flags_dropdown));

    // --- Simple Mode Inputs ---
    let simple_container = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .visible(!is_macro)
        .build();

    let entry_dispatcher = gtk::Entry::builder()
        .text(&current_dispatcher)
        .activates_default(true)
        .build();
    setup_dispatcher_completion(&entry_dispatcher);
    simple_container.append(&create_form_group("Dispatcher:", &entry_dispatcher));

    let entry_args = gtk::Entry::builder()
        .text(&display_args)
        .activates_default(true)
        .build();
    if args_had_prefix {
        entry_args.set_placeholder_text(Some("Variable '$' will be added automatically"));
    }
    crate::ui::utils::setup_app_completion(&entry_dispatcher, &entry_args);
    simple_container.append(&create_form_group("Arguments:", &entry_args));

    form_box.append(&simple_container);

    // --- Macro Mode Inputs ---
    let macro_container_wrapper = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .visible(is_macro)
        .build();

    let macro_list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .build();
    macro_container_wrapper.append(&macro_list);

    let add_action_btn = gtk::Button::builder()
        .label("Add Action")
        .icon_name("list-add-symbolic")
        .build();

    let macro_list_c = macro_list.clone();
    let add_row = move |disp: Option<&str>, arg: Option<&str>| {
        let (row, _, _, del_btn) = create_macro_row(disp, arg);
        let list_c = macro_list_c.clone();
        let list_c_del = list_c.clone(); // Clone for closure
        let row_c = row.clone();
        del_btn.connect_clicked(move |_| {
            list_c_del.remove(&row_c);
        });
        list_c.append(&row);
    };

    let add_row_c = Rc::new(add_row);
    let add_row_cb = add_row_c.clone();

    add_action_btn.connect_clicked(move |_| {
        add_row_cb(None, None);
    });

    // Populate existing macro rows if any
    if let Some(actions) = parsed_macro {
        for (d, a) in actions {
            add_row_c(Some(&d), Some(&a));
        }
    } else if is_macro {
        // Fallback should not happen due to `is_macro` check but just in case
        add_row_c(None, None);
    } else {
        // If switching TO macro mode from simple, maybe pre-fill with current?
        // For now start empty or with one row
        add_row_c(None, None);
    }

    macro_container_wrapper.append(&add_action_btn);
    form_box.append(&macro_container_wrapper);

    // Toggle Visibility
    let simple_c = simple_container.clone();
    let macro_c = macro_container_wrapper.clone();
    macro_switch.connect_state_set(move |_, state| {
        simple_c.set_visible(!state);
        macro_c.set_visible(state);
        glib::Propagation::Proceed
    });

    // Submap Combo
    let current_submap_prop = obj.property::<String>("submap");
    let current_submap = if current_submap_prop.is_empty() {
        None
    } else {
        Some(current_submap_prop.clone())
    };

    let entry_submap =
        crate::ui::utils::components::create_submap_combo(model, current_submap.as_deref());
    form_box.append(&create_form_group("Submap (Optional):", &entry_submap));

    let entry_desc = gtk::Entry::builder()
        .text(obj.property::<String>("description"))
        .placeholder_text("Comment appended to the config line")
        .activates_default(true)
        .build();
    form_box.append(&create_form_group("Description (Optional):", &entry_desc));

    let button_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .margin_top(12)
        .build();

    let delete_btn = create_destructive_button("Delete", None);
    // Lua changes always go to our own file, wherever the bind was declared.
    let clone_target = match parser::get_config_path() {
        Ok(path) if parser::lua::is_lua_path(&path) => path,
        _ => PathBuf::from(&file_path_display),
    };
    let clone_ctx = CloneContext {
        file_path: clone_target,
        line_number,
        model: model.clone(),
        toast_overlay: toast_overlay.clone(),
        stack: stack.clone(),
        entry_mods: entry_mods.clone(),
        entry_key: entry_key.clone(),
        entry_dispatcher: entry_dispatcher.clone(),
        entry_args: entry_args.clone(),
        entry_desc: entry_desc.clone(),
        entry_submap: entry_submap.clone(),
        macro_switch: macro_switch.clone(),
        macro_list: macro_list.clone(),
        flags_dropdown: flags_dropdown.clone(),
        mouse_switch: mouse_switch.clone(),
        mouse_dropdown: mouse_dropdown.clone(),
        mods_had_prefix,
        args_had_prefix,
    };
    let clone_btn = create_clone_button(clone_ctx);
    let exec_btn = create_pill_button("Execute", None);
    exec_btn.set_tooltip_text(Some("Test this keybind immediately using hyprctl dispatch"));
    let cancel_btn = create_pill_button("Cancel", None);
    let save_btn = create_suggested_button("Save Changes", None);

    button_box.append(&delete_btn);
    let spacer = gtk::Box::builder().hexpand(true).build();
    button_box.append(&spacer);
    button_box.append(&clone_btn);
    button_box.append(&exec_btn);
    button_box.append(&cancel_btn);
    button_box.append(&save_btn);
    container.append(&button_box);

    // --- Confirmation View Construction ---
    let confirm_container = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(24)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Center)
        .build();

    let confirm_icon = gtk::Image::builder()
        .icon_name("dialog-warning-symbolic")
        .pixel_size(64)
        .css_classes(["error-icon"])
        .build();
    confirm_container.append(&confirm_icon);

    let confirm_title = gtk::Label::builder()
        .label("Command Not Found")
        .css_classes(["title-2"])
        .build();
    confirm_container.append(&confirm_title);

    let confirm_label = gtk::Label::builder()
        .label("Placeholder text")
        .justify(gtk::Justification::Center)
        .wrap(true)
        .max_width_chars(40)
        .build();
    confirm_container.append(&confirm_label);

    let confirm_buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();

    let confirm_back_btn = create_pill_button("Back", None);
    let confirm_proceed_btn = create_destructive_button("Save Anyway", None);

    confirm_buttons.append(&confirm_back_btn);
    confirm_buttons.append(&confirm_proceed_btn);
    confirm_container.append(&confirm_buttons);

    local_stack.add_named(&confirm_container, Some("confirm"));

    // --- Conflict View Construction ---
    use crate::ui::utils::conflicts::create_conflict_panel;
    let conflict_panel = create_conflict_panel("Save Anyway");
    local_stack.add_named(&conflict_panel.container, Some("conflict"));

    // --- Logic ---

    let entry_dispatcher_exec = entry_dispatcher.clone();
    let entry_args_exec = entry_args.clone();
    let macro_switch_exec = macro_switch.clone();
    let macro_list_exec = macro_list.clone();

    exec_btn.connect_clicked(move |_| {
        let (dispatcher, args) = if macro_switch_exec.is_active() {
            if let Some((d, a)) = compile_macro(&macro_list_exec) {
                (d, a)
            } else {
                return;
            }
        } else {
            (
                entry_dispatcher_exec.text().to_string(),
                entry_args_exec.text().to_string(),
            )
        };

        if !dispatcher.trim().is_empty() {
            execute_keybind(&dispatcher, &args);
        }
    });

    let stack_weak = stack.downgrade();
    cancel_btn.connect_clicked(move |_| {
        if let Some(s) = stack_weak.upgrade() {
            s.set_visible_child_name("home");
        }
    });

    let local_stack_weak = local_stack.downgrade();
    confirm_back_btn.connect_clicked(move |_| {
        if let Some(ls) = local_stack_weak.upgrade() {
            ls.set_visible_child_name("form");
        }
    });

    let local_stack_weak = local_stack.downgrade();
    conflict_panel.back_btn.connect_clicked(move |_| {
        if let Some(ls) = local_stack_weak.upgrade() {
            ls.set_visible_child_name("form");
        }
    });

    let model_clone = model.clone();
    let toast_overlay_clone = toast_overlay.clone();
    let file_path_str = obj.property::<String>("file-path");
    let file_path = PathBuf::from(&file_path_str);
    let stack_weak = stack.downgrade();

    // Core Save Logic
    let selection_model_c = selection_model.clone();
    let column_view_c = column_view.clone();
    let original_submap = current_submap.clone();
    let original_bind = obj.to_keybind();

    let do_save = {
        let file_path = file_path.clone();
        let model_clone = model_clone.clone();
        let toast_overlay_clone = toast_overlay_clone.clone();
        let stack_weak = stack_weak.clone();
        let entry_mods = entry_mods.clone();
        let entry_key = entry_key.clone();
        let entry_dispatcher = entry_dispatcher.clone();
        let entry_args = entry_args.clone();
        let entry_desc = entry_desc.clone();
        let entry_submap = entry_submap.clone();
        let macro_switch_c = macro_switch.clone();
        let macro_list_c = macro_list.clone();
        let flags_dropdown_c = flags_dropdown.clone();
        let mouse_switch_c = mouse_switch.clone();
        let mouse_dropdown_c = mouse_dropdown.clone();
        let selection_model_c = selection_model_c.clone();
        let column_view_c = column_view_c.clone();
        let original_submap = original_submap.clone();

        Rc::new(move || {
            let input_mods = entry_mods.text().to_string();
            let new_mods = if mods_had_prefix {
                format!("${}", input_mods)
            } else {
                input_mods
            };

            let new_key = if mouse_switch_c.is_active() {
                get_mouse_code_from_index(mouse_dropdown_c.selected()).to_string()
            } else {
                entry_key.text().to_string()
            };

            let desc = entry_desc.text().to_string();
            let new_flag = get_flag_from_index(flags_dropdown_c.selected());

            // Get new submap
            #[allow(deprecated)]
            let submap_id = entry_submap.active_id();
            let new_submap = if let Some(id) = submap_id {
                if id.is_empty() {
                    None
                } else {
                    Some(id.to_string())
                }
            } else {
                #[allow(deprecated)]
                if let Some(text) = entry_submap.active_text() {
                    let t = text.as_str().trim();
                    if t.is_empty() {
                        None
                    } else {
                        Some(t.to_string())
                    }
                } else {
                    None
                }
            };

            // Resolve Dispatcher/Args
            let (new_dispatcher, new_args) = if macro_switch_c.is_active() {
                match compile_macro(&macro_list_c) {
                    Some(res) => res,
                    None => {
                        let toast = adw::Toast::builder()
                            .title("Macro is empty or invalid")
                            .timeout(crate::config::constants::TOAST_TIMEOUT)
                            .build();
                        toast_overlay_clone.add_toast(toast);
                        return;
                    }
                }
            } else {
                let d = entry_dispatcher.text().to_string();
                let input_args = entry_args.text().to_string();
                let a = if args_had_prefix {
                    format!("${}", input_args)
                } else {
                    input_args
                };
                (d, a)
            };

            if let Err(e) = perform_backup(false) {
                eprintln!("Auto-backup failed: {}", e);
            }

            // Check if submap changed
            let submap_changed = new_submap != original_submap;
            let result = if parser::lua::is_lua_config() {
                // The dropdown cannot show every flag combination, so an untouched one keeps them.
                let shown = get_flag_from_index(get_index_from_flag(&original_bind.flags));
                parser::lua::replace_bind(
                    &original_bind,
                    parser::lua::LuaEdit {
                        mods: new_mods,
                        key: new_key,
                        dispatcher: new_dispatcher,
                        args: new_args,
                        submap: new_submap.clone(),
                        description: (!desc.is_empty()).then_some(desc),
                        flags: (new_flag != shown).then(|| new_flag.to_string()),
                    },
                )
            } else if submap_changed {
                // Delete then Add
                let [new_mods, new_key, new_dispatcher, new_args] = parser::keep_variables(
                    &file_path,
                    line_number,
                    [&new_mods, &new_key, &new_dispatcher, &new_args],
                );
                match parser::delete_keybind(file_path.clone(), line_number) {
                    Ok(_) => parser::add_keybind(
                        file_path.clone(),
                        &new_mods,
                        &new_key,
                        &new_dispatcher,
                        &new_args,
                        new_submap.clone(),
                        if desc.is_empty() { None } else { Some(desc) },
                        new_flag,
                    )
                    .map(|_| ()), // map usize to ()
                    Err(e) => Err(e),
                }
            } else {
                // Update in place
                parser::update_line(
                    file_path.clone(),
                    line_number,
                    &new_mods,
                    &new_key,
                    &new_dispatcher,
                    &new_args,
                    // An empty one removes the comment, None would keep it
                    (!desc.is_empty() || original_bind.description.is_some()).then_some(desc),
                    Some(new_flag),
                )
            };

            match result {
                Ok(_) => {
                    reload_keybinds(&model_clone);

                    if !submap_changed {
                        // Restore Selection (Only if not moved)
                        let mut found_idx = None;
                        for i in 0..selection_model_c.n_items() {
                            if let Some(item) =
                                selection_model_c.item(i).and_downcast::<KeybindObject>()
                            {
                                let f = item.property::<String>("file-path");
                                let l = item.property::<u64>("line-number") as usize;
                                if f == file_path.to_string_lossy() && l == line_number {
                                    found_idx = Some(i);
                                    break;
                                }
                            }
                        }

                        if let Some(idx) = found_idx {
                            selection_model_c.set_selected(idx);
                            column_view_c.scroll_to(
                                idx,
                                None::<&gtk::ColumnViewColumn>,
                                gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT,
                                None::<gtk::ScrollInfo>,
                            );
                        }
                    }

                    let toast = adw::Toast::builder()
                        .title(if submap_changed {
                            "Keybind moved and saved"
                        } else {
                            "Keybind saved"
                        })
                        .timeout(crate::config::constants::TOAST_TIMEOUT)
                        .build();
                    toast_overlay_clone.add_toast(toast);
                    if let Some(s) = stack_weak.upgrade() {
                        s.set_visible_child_name("home");
                    }
                }
                Err(e) => {
                    let toast = adw::Toast::builder()
                        .title(gtk::glib::markup_escape_text(&format!("Error: {}", e)))
                        .timeout(crate::config::constants::TOAST_TIMEOUT)
                        .build();
                    toast_overlay_clone.add_toast(toast);
                }
            }
        })
    };

    let do_save_c = do_save.clone();
    confirm_proceed_btn.connect_clicked(move |_| {
        do_save_c();
    });

    let do_save_c = do_save.clone();
    conflict_panel.proceed_btn.connect_clicked(move |_| {
        do_save_c();
    });

    let entry_dispatcher_save = entry_dispatcher.clone();
    let local_stack_c = local_stack.clone();
    let confirm_label_c = confirm_label.clone();
    let toast_overlay_clone = toast_overlay.clone();
    let entry_mods_c = entry_mods.clone();
    let entry_key_c = entry_key.clone();
    let entry_args_c = entry_args.clone();
    let entry_submap_c = entry_submap.clone();
    let macro_switch_c = macro_switch.clone();
    let macro_list_c = macro_list.clone();
    let mouse_switch_c = mouse_switch.clone();
    let mouse_dropdown_c = mouse_dropdown.clone();

    // Clone conflict UI elements
    let conflict_target_label_c = conflict_panel.target_label.clone();
    let conflict_suggestions_box_c = conflict_panel.suggestions_box.clone();

    let model_c = model.clone();
    let file_path_str_c = obj.property::<String>("file-path");

    save_btn.connect_clicked(move |_| {
        let new_key = if mouse_switch_c.is_active() {
            get_mouse_code_from_index(mouse_dropdown_c.selected()).to_string()
        } else {
            entry_key_c.text().to_string()
        };
        let input_mods = entry_mods_c.text().to_string();
        let final_mods = if mods_had_prefix && !input_mods.starts_with('$') {
            format!("${}", input_mods)
        } else {
            input_mods
        };

        #[allow(deprecated)]
        let submap_id = entry_submap_c.active_id();
        let new_submap = if let Some(id) = submap_id {
            if id.is_empty() { None } else { Some(id.to_string()) }
        } else {
             #[allow(deprecated)]
             if let Some(text) = entry_submap_c.active_text() {
                let t = text.as_str().trim();
                if t.is_empty() { None } else { Some(t.to_string()) }
            } else {
                None
            }
        };
        let submap_check = new_submap.as_deref();

        if !mouse_switch_c.is_active() && new_key.trim().is_empty() {
             let toast = adw::Toast::builder()
                .title("Error: Key cannot be empty")
                .timeout(crate::config::constants::TOAST_TIMEOUT)
                .build();
            toast_overlay_clone.add_toast(toast);
            return;
        }

        if macro_switch_c.is_active() {
             if compile_macro(&macro_list_c).is_none() {
                 let toast = adw::Toast::builder()
                    .title("Error: Macro must have at least one valid action")
                    .timeout(crate::config::constants::TOAST_TIMEOUT)
                    .build();
                toast_overlay_clone.add_toast(toast);
                return;
             }
        } else {
            let new_dispatcher = entry_dispatcher_save.text().to_string();
            let new_args = entry_args_c.text().to_string(); // Note: prefix is added in do_save, but validation should check raw

             if new_dispatcher.trim().is_empty() {
                let toast = adw::Toast::builder()
                    .title("Error: Dispatcher cannot be empty")
                    .timeout(crate::config::constants::TOAST_TIMEOUT)
                    .build();
                toast_overlay_clone.add_toast(toast);
                return;
            }

            // Command Validation for exec
            if new_dispatcher == "exec" || new_dispatcher == "execr" {
                let cmd = new_args.trim();
                // Don't validate if it looks like a variable
                if !cmd.starts_with('$') && !command_exists(cmd) {
                    confirm_label_c.set_label(&format!(
                        "The command '{}' was not found in your PATH.\nAre you sure you want to save this keybind?",
                        cmd
                    ));
                    local_stack_c.set_visible_child_name("confirm");
                    return;
                }
            }
        }

        let variables = parser::get_variables().unwrap_or_else(|e| {
            eprintln!("Failed to load variables for conflict checking: {}", e);
            std::collections::HashMap::new()
        });

        // Conflict Checking
        // We pass Some(line_number) to ignore the current line being edited
        if let Some(conflict) = check_conflict(&final_mods, &new_key, submap_check, Some((&file_path_str_c, line_number)), &model_c, &variables) {
            conflict_target_label_c.set_label(&format!(
                "Dispatcher: {}\nArgs: {}\nFile: {}:{}",
                conflict.dispatcher,
                conflict.args,
                conflict.file,
                conflict.line + 1
            ));

            // Populate suggestions
            while let Some(child) = conflict_suggestions_box_c.first_child() {
                conflict_suggestions_box_c.remove(&child);
            }

            let suggestions = generate_suggestions(&final_mods, &new_key, submap_check, &model_c, &variables);
            if suggestions.is_empty() {
                conflict_suggestions_box_c.append(&gtk::Label::new(Some("No simple alternatives found.")));
            } else {
                for (s_mods, s_key) in suggestions {
                    let btn = create_suggested_button(&format!("{} + {}", s_mods, s_key), None);
                    let entry_mods_c_s = entry_mods_c.clone();
                    let entry_key_c_s = entry_key_c.clone();
                    let s_mods_str = s_mods.clone();
                    let s_key_str = s_key.clone();
                    let local_stack_weak = local_stack_c.downgrade();

                    btn.connect_clicked(move |_| {
                        if let Some(ls) = local_stack_weak.upgrade() {
                            entry_mods_c_s.set_text(&s_mods_str);
                            entry_key_c_s.set_text(&s_key_str);
                            ls.set_visible_child_name("form");
                        }
                    });
                    conflict_suggestions_box_c.append(&btn);
                }
            }

            local_stack_c.set_visible_child_name("conflict");
            return;
        }

        do_save();
    });

    let model_clone = model.clone();
    let toast_overlay_clone = toast_overlay.clone();
    let bind = obj.to_keybind();
    let stack_weak = stack.downgrade();

    delete_btn.connect_clicked(move |_| {
        if let Err(e) = perform_backup(false) {
            eprintln!("Auto-backup failed: {}", e);
        }

        match parser::remove_bind(&bind) {
            Ok(_) => {
                reload_keybinds(&model_clone);

                let toast = adw::Toast::builder()
                    .title("Keybind deleted")
                    .timeout(crate::config::constants::TOAST_TIMEOUT)
                    .build();
                toast_overlay_clone.add_toast(toast);
                if let Some(s) = stack_weak.upgrade() {
                    s.set_visible_child_name("home");
                }
            }
            Err(e) => {
                let toast = adw::Toast::builder()
                    .title(gtk::glib::markup_escape_text(&format!("Error: {}", e)))
                    .timeout(crate::config::constants::TOAST_TIMEOUT)
                    .build();
                toast_overlay_clone.add_toast(toast);
            }
        }
    });

    local_stack.upcast()
}
