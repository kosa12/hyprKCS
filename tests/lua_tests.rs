use hyprKCS::parser::lua::{self, LuaEdit};
use hyprKCS::parser::{self, input::load_input_config, Keybind};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static TEST_LOCK: Mutex<()> = Mutex::new(());

/// Writes `files` into a fresh config directory and runs `test` with it active.
fn with_config(name: &str, files: &[(&str, &str)], test: impl FnOnce(&Path)) {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir()
        .join(format!("hyprkcs_lua_tests_{}", std::process::id()))
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    for (file, content) in files {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    std::env::set_var("HYPRKCS_CONFIG", &dir);
    parser::invalidate_parser_cache();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(&dir)));
    std::env::remove_var("HYPRKCS_CONFIG");
    let _ = fs::remove_dir_all(&dir);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

fn binds() -> Vec<Keybind> {
    parser::parse_config().unwrap()
}

/// "MODS|KEY|dispatcher|args|submap" for easy comparison.
fn summary(b: &Keybind) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        b.mods,
        b.key,
        b.dispatcher,
        b.args,
        b.submap.as_deref().unwrap_or("")
    )
}

fn summaries() -> Vec<String> {
    binds().iter().map(summary).collect()
}

fn find(key: &str) -> Keybind {
    binds()
        .into_iter()
        .find(|b| b.key.as_ref() == key)
        .unwrap_or_else(|| panic!("no bind for {}", key))
}

fn edit(b: &Keybind) -> LuaEdit {
    LuaEdit {
        mods: b.mods.to_string(),
        key: b.key.to_string(),
        dispatcher: b.dispatcher.to_string(),
        args: b.args.to_string(),
        submap: b.submap.as_deref().map(str::to_string),
        description: b.description.as_deref().map(str::to_string),
        flags: None,
    }
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn reads_variables_loops_wrappers_and_flags() {
    let config = r#"
local mod = "SUPER"
local function map(keys, action, opts)
    if type(keys) == "table" then
        for _, k in ipairs(keys) do map(k, action, opts) end
        return
    end
    hl.bind(keys, action, opts)
end
hl.bind(mod .. " + Q", hl.dsp.exec_cmd("kitty --class \"x\""))
for i = 1, 3 do
    hl.bind(mod .. " + SHIFT + " .. i, hl.dsp.window.move({ workspace = i, follow = false }))
end
map({ "CTRL + ALT + A", "XF86AudioPlay" }, hl.dsp.global("shell:play"), { locked = true, repeating = true })
hl.bind("SUPER + F", function() hl.dispatch(hl.dsp.window.float()) end, { description = "Float it" })
hl.bind("SUPER+mouse:272", hl.dsp.window.drag(), { mouse = true })
hl.bind("SUPER + SUPER_L", hl.dsp.exec_raw("menu"), { release = true })
hl.bind("SUPER + E", hl.dsp.exec_cmd("foot", { float = true }))
hl.bind("SUPER + A + B", hl.dsp.window.close())
"#;
    with_config("reads", &[("hyprland.lua", config)], |dir| {
        assert_eq!(
            summaries(),
            [
                r#"SUPER|Q|exec|kitty --class "x"|"#,
                "SUPER SHIFT|1|window.move|{ follow = false, workspace = 1 }|",
                "SUPER SHIFT|2|window.move|{ follow = false, workspace = 2 }|",
                "SUPER SHIFT|3|window.move|{ follow = false, workspace = 3 }|",
                r#"CTRL ALT|A|global|"shell:play"|"#,
                r#"|XF86AudioPlay|global|"shell:play"|"#,
                "SUPER|F|function|hyprland.lua:15|",
                "SUPER|mouse:272|window.drag||",
                "SUPER|SUPER_L|execr|menu|",
                r#"SUPER|E|exec_cmd|"foot", { float = true }|"#,
                "SUPER|A + B|window.close||",
            ]
        );
        assert_eq!(find("A").flags.as_ref(), "el");
        assert_eq!(find("mouse:272").flags.as_ref(), "m");
        assert_eq!(find("F").description.as_deref(), Some("Float it"));
        // Wrapped binds point at the statement calling the wrapper (0-based line).
        assert_eq!(find("A").line_number, 13);
        assert_eq!(find("A").file_path, dir.join("hyprland.lua"));
    });
}

#[test]
fn reads_modules_like_hyprland() {
    with_config(
        "modules",
        &[
            (
                "hyprland.lua",
                r#"
require("keys.apps")
require("./explicit")
require("./conf.d/*.lua")
require("broken")
local ok = pcall(require, "does_not_exist")
hl.bind("SUPER + Z", hl.dsp.exec_cmd(tostring(ok)))
"#,
            ),
            ("keys/apps.lua", r#"hl.bind("SUPER + 1", hl.dsp.no_op())"#),
            ("explicit.lua", r#"hl.bind("SUPER + 2", hl.dsp.no_op())"#),
            ("conf.d/20 b.lua", r#"hl.bind("SUPER + 4", hl.dsp.no_op())"#),
            ("conf.d/10-a.lua", r#"hl.bind("SUPER + 3", hl.dsp.no_op())"#),
            (
                "broken.lua",
                "hl.bind(\"SUPER + 5\", hl.dsp.no_op())\nlocal x = nil + 1\n",
            ),
        ],
        |dir| {
            let keys: Vec<String> = binds().iter().map(|b| b.key.to_string()).collect();
            assert_eq!(keys, ["1", "2", "3", "4", "5", "Z"]);
            assert_eq!(find("Z").args.as_ref(), "false");
            assert_eq!(find("3").file_path, dir.join("conf.d/10-a.lua"));

            let errors = lua::config_errors().unwrap();
            assert_eq!(errors.len(), 1, "{:?}", errors);
            assert!(errors[0].contains("broken"));

            let files = parser::get_loaded_files().unwrap();
            assert_eq!(files.len(), 6);

            // A new file matching the wildcard is picked up without invalidating by hand.
            std::thread::sleep(std::time::Duration::from_millis(20));
            fs::write(
                dir.join("conf.d/30.lua"),
                r#"hl.bind("SUPER + 6", hl.dsp.no_op())"#,
            )
            .unwrap();
            assert_eq!(binds().len(), 7);
        },
    );
}

#[test]
fn reads_submaps_handles_unbind_and_plugins() {
    let config = r#"
hl.bind("SUPER + R", hl.dsp.submap("resize"))
hl.define_submap("resize", function()
    hl.bind("left", hl.dsp.window.resize({ x = -10, y = 0, relative = true }), { repeating = true })
    hl.bind("escape", hl.dsp.submap("reset"))
    hl.bind("catchall", hl.dsp.no_op())
end)
hl.define_submap("once", "reset", function()
    hl.bind("A", hl.dsp.exec_cmd("a"))
end)
local removed = hl.bind("SUPER + 1", hl.dsp.no_op())
removed:remove()
local off = hl.bind("SUPER + 2", hl.dsp.no_op())
off:set_enabled(false)
hl.bind("SUPER + 3", hl.dsp.no_op())
hl.unbind("super+3")
hl.bind("SUPER + ALT + 4", hl.dsp.no_op())
hl.unbind("ALT + SUPER + 4") -- different order: Hyprland keeps the bind
hl.bind("SUPER + H", hl.plugin.hy3.movefocus("l"))
hl.bind("SUPER + ", hl.dsp.no_op())
hl.bind("SUPER + 9", nil)
"#;
    with_config("submaps", &[("hyprland.lua", config)], |_| {
        assert_eq!(
            summaries(),
            [
                r#"SUPER|R|submap|"resize"|"#,
                "|left|window.resize|{ relative = true, x = -10, y = 0 }|resize",
                r#"|escape|submap|"reset"|resize"#,
                "|catchall|no_op||resize",
                "|A|exec|a|once",
                "SUPER ALT|4|no_op||",
                r#"SUPER|H|plugin.hy3.movefocus|"l"|"#,
            ]
        );
        assert_eq!(lua::config_errors().unwrap().len(), 2);
    });
}

#[test]
fn evaluation_has_no_side_effects_and_tolerates_live_queries() {
    let config = r#"
local dir = debug.getinfo(1, "S").source:match("^@(.*)/")
local f = io.open(dir .. "/created", "w")
f:write("x"):close()
os.execute("touch '" .. dir .. "/executed'")
local host = io.popen("touch '" .. dir .. "/popened'; hostname"):read("*l")
os.remove(dir .. "/keep")
hl.exec_cmd("touch '" .. dir .. "/spawned'")
hl.on("hyprland.start", function() error("not called") end)
hl.env("MY_TERM", "foot")
hl.config({ input = { kb_layout = "hu,us", repeat_rate = 40 }, general = { gaps_in = 5 } })
for _, m in ipairs(hl.get_monitors()) do print(m.name) end
local win = hl.get_active_window()
if win and win.floating then error("no window here") end
local gaps = hl.get_config("general.gaps_in") + hl.get_config("general.gaps_out") * 2
hl.timer(function() end, { timeout = 1, type = "oneshot" }):set_enabled(false)
hl.bind("SUPER + T", hl.dsp.exec_cmd(os.getenv("MY_TERM")))
"#;
    let files = [("hyprland.lua", config), ("keep", "")];
    with_config("sandbox", &files, |dir| {
        assert_eq!(summaries(), ["SUPER|T|exec|foot|"]);
        assert_eq!(lua::config_errors().unwrap(), Vec::<String>::new());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);

        let (input, _) = load_input_config().unwrap();
        assert_eq!(input.kb_layout, "hu,us");
        assert_eq!(input.repeat_rate, 40);
        assert_eq!(input.repeat_delay, 600);
    });
}

#[test]
fn endless_loops_and_syntax_errors_are_reported() {
    with_config("loop", &[("hyprland.lua", "while true do end")], |_| {
        let error = parser::parse_config().unwrap_err().to_string();
        assert!(error.contains("5 seconds"), "{}", error);
    });
    with_config("syntax", &[("hyprland.lua", "hl.bind(")], |_| {
        assert!(parser::parse_config().is_err());
    });
}

#[test]
fn edits_go_to_the_overlay_and_leave_user_files_alone() {
    let main = "require(\"binds\")\n";
    let user = r#"local mod = "SUPER"
hl.bind(mod .. " + Q", hl.dsp.exec_cmd("kitty"), { locked = true, device = { list = { "kbd" } } })
hl.bind(mod .. " + W", hl.dsp.window.close())
"#;
    let files = [("hyprland.lua", main), ("binds.lua", user)];
    with_config("edit", &files, |dir| {
        // Edit a user bind: new key, same options.
        let q = find("Q");
        let mut e = edit(&q);
        e.key = "T".to_string();
        e.args = "foot \"a b\"".to_string();
        lua::replace_bind(&q, e).unwrap();
        assert_eq!(
            summaries(),
            ["SUPER|W|window.close||", r#"SUPER|T|exec|foot "a b"|"#]
        );
        assert_eq!(find("T").flags.as_ref(), "l");
        assert_eq!(find("T").file_path, dir.join("hyprkcs.lua"));
        assert!(read(dir.join("hyprkcs.lua")).contains(r#"device = { list = { "kbd" } }"#));

        // Edit it again, now with other flags and a description.
        let t = find("T");
        let mut e = edit(&t);
        e.flags = Some("r".to_string());
        e.description = Some("Terminal".to_string());
        lua::replace_bind(&t, e).unwrap();
        assert_eq!(find("T").flags.as_ref(), "r");
        assert_eq!(find("T").description.as_deref(), Some("Terminal"));
        assert_eq!(binds().len(), 2);

        // Add through the shared entry point, delete one of each kind.
        parser::add_keybind(
            dir.join("hyprland.lua"),
            "SUPER SHIFT",
            "E",
            "window.move",
            "{ workspace = 2 }",
            None,
            None,
            "",
        )
        .unwrap();
        assert_eq!(find("E").mods.as_ref(), "SUPER SHIFT");
        parser::remove_bind(&find("T")).unwrap();
        parser::remove_bind(&find("W")).unwrap();
        assert_eq!(
            summaries(),
            ["SUPER SHIFT|E|window.move|{ workspace = 2 }|"]
        );

        assert_eq!(read(dir.join("binds.lua")), user);
        let new_main = read(dir.join("hyprland.lua"));
        assert!(new_main.starts_with(main));
        assert_eq!(new_main.matches("require(\"hyprkcs\")").count(), 1);
    });
}

#[test]
fn binds_sharing_keys_survive_an_edit() {
    let config = r#"
hl.bind("SUPER + mouse_up", hl.dsp.focus({ workspace = "e-1" }))
hl.bind("SUPER+mouse_up", hl.dsp.global("shell:interrupt"), { non_consuming = true })
hl.define_submap("one", "reset", function() hl.bind("escape", hl.dsp.submap("reset")) end)
hl.define_submap("two", function() hl.bind("escape", hl.dsp.submap("reset")) end)
"#;
    with_config("siblings", &[("hyprland.lua", config)], |dir| {
        parser::remove_bind(&binds()[0]).unwrap();
        let left: Vec<Keybind> = binds()
            .into_iter()
            .filter(|b| b.key.as_ref() == "mouse_up")
            .collect();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].dispatcher.as_ref(), "global");
        assert_eq!(left[0].flags.as_ref(), "n");

        // Same key in another submap, including its "return to" submap.
        let two = binds()
            .into_iter()
            .find(|b| b.submap.as_deref() == Some("two"))
            .unwrap();
        parser::remove_bind(&two).unwrap();
        let escapes: Vec<Keybind> = binds()
            .into_iter()
            .filter(|b| b.key.as_ref() == "escape")
            .collect();
        assert_eq!(escapes.len(), 1);
        assert_eq!(escapes[0].submap.as_deref(), Some("one"));
        assert!(read(dir.join("hyprkcs.lua")).contains(r#"hl.define_submap("one", "reset", "#));

        // Restored binds stay editable.
        parser::remove_bind(&left[0]).unwrap();
        assert_eq!(binds().len(), 1);
    });
}

#[test]
fn functions_from_one_helper_are_told_apart() {
    let helpers = r#"local M = {}
local function ws(action, range, i)
    -- comment

    return function()
        if i then hl.dispatch(hl.dsp.focus({ workspace = action .. range .. i })) end
    end
end
M.short = function(name, opts) return function() return name, opts end end
function M.plain() end
M.ws = ws
return M
"#;
    let config = r#"local fn = require("helpers")
hl.bind("SUPER + 1", fn.ws("move", "", 1))
hl.bind("SHIFT + SUPER + 1", fn.ws("focus", "", 1))
hl.bind("SUPER + 1", fn.ws("move_silent", "", 1))
hl.bind("SUPER + 2", fn.short("a\"b", { x = 1 }))
hl.bind("SUPER + 3", fn.plain)
if true then
    hl.bind("SUPER + 4", function() end)
end
"#;
    let files = [("hyprland.lua", config), ("helpers.lua", helpers)];
    with_config("labels", &files, |_| {
        let binds = binds();
        let args: Vec<&str> = binds.iter().map(|b| b.args.as_ref()).collect();
        assert_eq!(
            args,
            [
                r#"ws("move", "", 1) (helpers.lua:5)"#,
                r#"ws("focus", "", 1) (helpers.lua:5)"#,
                r#"ws("move_silent", "", 1) (helpers.lua:5)"#,
                r#"M.short("a\"b", {...}) (helpers.lua:9)"#,
                "M.plain() (helpers.lua:10)",
                "hyprland.lua:8",
            ]
        );
        let conflicts = hyprKCS::ui::utils::detect_conflicts(&binds);
        assert_eq!(
            conflicts[0].as_deref(),
            Some(r#"Conflicts with: function ws("move_silent", "", 1) (helpers.lua:5)"#)
        );
        assert!(conflicts[1].is_none());
    });
}

#[test]
fn lua_functions_can_be_deleted_or_replaced_but_not_rewritten() {
    let config = r#"
hl.bind("SUPER + F", function() hl.dispatch(hl.dsp.window.float()) end)
hl.bind("SUPER + G", hl.dsp.no_op())
hl.bind("SUPER + G", function() end)
"#;
    with_config("functions", &[("hyprland.lua", config)], |dir| {
        let f = find("F");
        let mut e = edit(&f);
        e.key = "H".to_string();
        let error = lua::replace_bind(&f, e).unwrap_err().to_string();
        assert!(error.contains("hyprland.lua:2"), "{}", error);

        // Removing one G bind would lose the function bound to the same key.
        assert!(parser::remove_bind(&find("G")).is_err());
        assert!(!dir.join("hyprkcs.lua").exists());
        assert_eq!(read(dir.join("hyprland.lua")), config);

        let mut e = edit(&f);
        e.dispatcher = "exec".to_string();
        e.args = "foot".to_string();
        lua::replace_bind(&f, e).unwrap();
        assert_eq!(find("F").dispatcher.as_ref(), "exec");
        parser::remove_bind(&find("F")).unwrap();
        assert_eq!(binds().len(), 2);
    });
}

#[test]
fn invalid_edits_are_rejected_before_writing() {
    let config = "hl.bind(\"SUPER + Q\", hl.dsp.window.close())\n";
    with_config("invalid", &[("hyprland.lua", config)], |dir| {
        let q = find("Q");
        let cases: [fn(&mut LuaEdit); 6] = [
            |e| e.key = "NotAKey".to_string(),
            |e| e.key = String::new(),
            |e| e.mods = "SUPRE".to_string(),
            |e| e.dispatcher = "killactive".to_string(),
            |e| e.args = "{ workspace = ".to_string(),
            |e| e.args = "undefined.field".to_string(),
        ];
        for change in cases {
            let mut e = edit(&q);
            change(&mut e);
            assert!(lua::replace_bind(&q, e.clone()).is_err(), "{:?}", e);
        }
        // Stale view of the config
        let mut stale = q.clone();
        stale.args = "gone".into();
        assert!(parser::remove_bind(&stale).is_err());

        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        assert_eq!(read(dir.join("hyprland.lua")), config);
    });
}

#[test]
fn never_overwrites_foreign_files_or_unreachable_configs() {
    let add = || {
        lua::add_bind(LuaEdit {
            key: "Q".to_string(),
            dispatcher: "exec".to_string(),
            args: "foot".to_string(),
            ..Default::default()
        })
    };
    let foreign = [("hyprland.lua", ""), ("hyprkcs.lua", "return {}\n")];
    with_config("foreign", &foreign, |dir| {
        assert!(add().is_err());
        assert_eq!(read(dir.join("hyprkcs.lua")), "return {}\n");
    });
    // Nothing can be appended after a top-level return.
    let config = "hl.bind(\"A\", hl.dsp.no_op())\nreturn {}\n";
    with_config("returns", &[("hyprland.lua", config)], |dir| {
        assert!(add().is_err());
        assert_eq!(read(dir.join("hyprland.lua")), config);
        assert!(!dir.join("hyprkcs.lua").exists());
    });
}

#[test]
fn macros_round_trip() {
    with_config("macro", &[("hyprland.lua", "")], |_| {
        let actions = [
            ("exec", r#"notify-send "a, (b)" \ "#),
            ("window.move", r#"{ workspace = "special:x" }"#),
        ];
        let code: Vec<String> = actions
            .iter()
            .map(|(d, a)| lua::action_code(d, a).unwrap())
            .collect();
        lua::add_bind(LuaEdit {
            mods: "SUPER".to_string(),
            key: "M".to_string(),
            dispatcher: "macro".to_string(),
            args: code.join(", "),
            ..Default::default()
        })
        .unwrap();

        let m = find("M");
        assert_eq!(m.dispatcher.as_ref(), "macro");
        assert_eq!(
            lua::split_macro(&m.args),
            [
                (
                    "exec_cmd".to_string(),
                    r#""notify-send \"a, (b)\" \\""#.to_string()
                ),
                (
                    "window.move".to_string(),
                    r#"{ workspace = "special:x" }"#.to_string()
                ),
            ]
        );
        let mut e = edit(&m);
        e.key = "N".to_string();
        lua::replace_bind(&m, e).unwrap();
        assert_eq!(find("N").args, m.args);
    });
}

#[test]
fn submaps_can_be_created_and_filled() {
    with_config("new_submap", &[("hyprland.lua", "")], |dir| {
        let main = dir.join("hyprland.lua");
        assert!(parser::create_submap_block(main.clone(), "resize", None, "reset").is_err());
        parser::create_submap_block(main.clone(), "resize", Some("escape"), "reset").unwrap();
        parser::add_keybind(
            main,
            "",
            "left",
            "window.resize",
            "{ x = -10, y = 0, relative = true }",
            Some("resize".to_string()),
            None,
            "e",
        )
        .unwrap();
        assert_eq!(
            summaries(),
            [
                r#"|escape|submap|"reset"|resize"#,
                "|left|window.resize|{ relative = true, x = -10, y = 0 }|resize",
            ]
        );
        // Move a bind out of the submap
        let left = find("left");
        let mut e = edit(&left);
        e.submap = None;
        lua::replace_bind(&left, e).unwrap();
        assert_eq!(find("left").submap, None);
    });
}

#[test]
fn bulk_edits_apply_together_and_skip_functions() {
    let config = r#"
for i = 1, 5 do hl.bind("SUPER + " .. i, hl.dsp.focus({ workspace = i })) end
hl.bind("SUPER + F", function() end)
"#;
    with_config("bulk", &[("hyprland.lua", config)], |_| {
        let edits = binds()
            .into_iter()
            .map(|b| {
                let mut e = edit(&b);
                e.mods = "ALT".to_string();
                (b, e)
            })
            .collect();
        assert_eq!(lua::replace_binds(edits).unwrap(), (5, 1));
        assert_eq!(
            binds().iter().filter(|b| b.mods.as_ref() == "ALT").count(),
            5
        );
        assert_eq!(find("F").mods.as_ref(), "SUPER");
    });
}

#[test]
fn lua_config_is_preferred_and_safe_from_conf_writers() {
    let files = [
        ("hyprland.conf", "$mod = SUPER\nbind = $mod, A, exec, a\n"),
        ("hyprland.lua", "hl.bind(\"B\", hl.dsp.exec_cmd(\"b\"))\n"),
    ];
    with_config("prefer", &files, |dir| {
        let main = parser::get_config_path().unwrap();
        assert_eq!(main, dir.join("hyprland.lua"));
        assert_eq!(summaries(), ["|B|exec|b|"]);

        assert!(parser::add_variable(main.clone(), "x", "y").is_err());
        assert!(parser::delete_keybind(main.clone(), 0).is_err());
        let (input, gestures) = load_input_config().unwrap();
        assert!(parser::input::save_input_config(&input, &gestures).is_err());
        assert_eq!(read(main), files[1].1);

        fs::remove_file(dir.join("hyprland.lua")).unwrap();
        assert_eq!(summaries(), ["SUPER|A|exec|a|"]);
    });
}
