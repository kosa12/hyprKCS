//! Support for Hyprland's Lua config (`hyprland.lua`).
//!
//! Binds are read by evaluating the config (see `shim.lua`), because wrappers, loops and
//! variables make them invisible to a text parser. The user's files are never rewritten:
//! edits go to `hyprkcs.lua`, which `hyprland.lua` loads last, one statement per line.

use super::{get_config_path, invalidate_parser_cache, Keybind};
use anyhow::{anyhow, bail, Context, Result};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use xkbcommon::xkb;

const SHIM: &str = include_str!("shim.lua");
const INTERPRETERS: [&str; 7] = [
    "lua5.5", "lua5.4", "lua55", "lua54", "lua", "lua5.3", "luajit",
];
const OVERLAY_FILE: &str = "hyprkcs.lua";
const OVERLAY_HEADER: &str = "-- Managed by hyprKCS: one statement per line, loaded last.";
const OVERLAY_REQUIRE: &str = "require(\"hyprkcs\")";

/// Everything below `hl.dsp` in Hyprland 0.57.
pub const LUA_DISPATCHERS: [&str; 52] = [
    "cursor.move",
    "cursor.move_to_corner",
    "dpms",
    "event",
    "exec_cmd",
    "exec_raw",
    "exit",
    "focus",
    "force_idle",
    "force_renderer_reload",
    "global",
    "group.active",
    "group.lock",
    "group.lock_active",
    "group.move_window",
    "group.next",
    "group.prev",
    "group.toggle",
    "layout",
    "no_op",
    "pass",
    "release_input_capture",
    "reload_config",
    "send_key_state",
    "send_shortcut",
    "submap",
    "window.alter_zorder",
    "window.bring_to_top",
    "window.center",
    "window.clear_tags",
    "window.close",
    "window.cycle_next",
    "window.deny_from_group",
    "window.drag",
    "window.float",
    "window.fullscreen",
    "window.fullscreen_state",
    "window.kill",
    "window.move",
    "window.pin",
    "window.pseudo",
    "window.resize",
    "window.set_prop",
    "window.signal",
    "window.swap",
    "window.tag",
    "window.toggle_swallow",
    "workspace.change_id",
    "workspace.move",
    "workspace.rename",
    "workspace.swap_monitors",
    "workspace.toggle_special",
];

pub fn is_lua_path(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "lua")
}

/// Whether the active Hyprland config is a Lua one.
pub fn is_lua_config() -> bool {
    get_config_path().is_ok_and(|p| is_lua_path(&p))
}

#[derive(Debug, Clone)]
struct LuaBind {
    /// Key string exactly as passed to `hl.bind`.
    keys: String,
    dispatcher: String,
    args: String,
    /// Lua source of the action.
    code: String,
    flags: String,
    /// Bind options as (name, Lua source).
    opts: Vec<(String, String)>,
    description: String,
    submap: String,
    submap_reset: String,
    file: PathBuf,
    line: usize,
    /// `code` and `opts` recreate the bind exactly.
    exact: bool,
    enabled: bool,
}

impl LuaBind {
    fn to_keybind(&self) -> Keybind {
        let (mods, key) = split_keys(&self.keys);
        let mods: Arc<str> = mods.into();
        Keybind {
            mods: mods.clone(),
            clean_mods: mods,
            flags: self.flags.as_str().into(),
            key: key.into(),
            dispatcher: self.dispatcher.as_str().into(),
            args: self.args.as_str().into(),
            description: (!self.description.is_empty()).then(|| self.description.as_str().into()),
            submap: (!self.submap.is_empty()).then(|| self.submap.as_str().into()),
            line_number: self.line,
            file_path: self.file.clone(),
        }
    }

    fn matches(&self, old: &Keybind) -> bool {
        let new = self.to_keybind();
        self.enabled
            && new.line_number == old.line_number
            && new.file_path == old.file_path
            && new.mods == old.mods
            && new.key == old.key
            && new.dispatcher == old.dispatcher
            && new.args == old.args
            && new.submap.as_deref().unwrap_or("") == old.submap.as_deref().unwrap_or("")
    }

    fn statement(&self) -> String {
        bind_statement(
            &self.keys,
            &self.code,
            &self.opts,
            &self.submap,
            &self.submap_reset,
        )
    }
}

#[derive(Default)]
pub(super) struct Evaluation {
    binds: Vec<LuaBind>,
    pub files: Vec<PathBuf>,
    /// Directories searched by wildcard requires.
    pub dirs: Vec<PathBuf>,
    pub errors: Vec<String>,
    /// Scalar options set through `hl.config`, e.g. `input.kb_layout`.
    pub settings: HashMap<String, String>,
}

impl Evaluation {
    pub fn keybinds(&self) -> Vec<Keybind> {
        self.binds
            .iter()
            .filter(|b| b.enabled)
            .map(LuaBind::to_keybind)
            .collect()
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn overlay_path(main: &Path) -> PathBuf {
    main.with_file_name(OVERLAY_FILE)
}

fn spawn_interpreter(args: &[&Path], envs: &[(&str, &str)]) -> Result<std::process::Child> {
    for name in INTERPRETERS {
        let mut command = Command::new(name);
        command
            .arg("-")
            .args(args)
            .env_remove("LUA_INIT")
            .env_remove("LUA_INIT_5_3")
            .env_remove("LUA_INIT_5_4")
            .env_remove("LUA_INIT_5_5")
            .envs(envs.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Hyprland normally runs from the home directory; relative paths depend on it.
        if let Some(home) = dirs::home_dir().filter(|h| h.is_dir()) {
            command.current_dir(home);
        }
        match command.spawn() {
            Ok(child) => return Ok(child),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).context(format!("Could not run {}", name)),
        }
    }
    bail!("Reading a Lua config needs the 'lua' program. Install Lua 5.4 or newer.")
}

/// Runs the config and collects what it declares. `sources` replaces the content of the
/// main config and the overlay, to check an edit before writing it.
fn run(main: &Path, sources: Option<(&str, &str)>) -> Result<Evaluation> {
    let main = absolute(main);
    let overlay = overlay_path(&main);
    let envs = sources.map_or(Vec::new(), |(m, o)| {
        vec![("HYPRKCS_MAIN_SRC", m), ("HYPRKCS_OVERLAY_SRC", o)]
    });

    let mut child = spawn_interpreter(&[&main, &overlay], &envs)?;
    // Lua reads the whole script before it prints anything, so this cannot deadlock.
    let written = child
        .stdin
        .take()
        .map_or(Ok(()), |mut stdin| stdin.write_all(SHIM.as_bytes()));
    let output = child.wait_with_output()?;
    written.with_context(|| String::from_utf8_lossy(&output.stderr).trim().to_string())?;

    let mut result = Evaluation::default();
    let mut finished = false;
    for record in String::from_utf8_lossy(&output.stdout).split('\x1e') {
        let fields: Vec<&str> = record.split('\x1f').collect();
        match fields.as_slice() {
            ["F", path] => result.files.push(PathBuf::from(path)),
            ["D", path] => result.dirs.push(PathBuf::from(path)),
            ["E", message] => result.errors.push(message.to_string()),
            ["C", key, value] => {
                result.settings.insert(key.to_string(), value.to_string());
            }
            ["B", keys, dispatcher, args, code, flags, opts, description, submap, reset, file, line, exact, enabled] =>
            {
                let opts: Vec<&str> = opts.split('\x1d').collect();
                result.binds.push(LuaBind {
                    keys: keys.to_string(),
                    dispatcher: dispatcher.to_string(),
                    args: args.to_string(),
                    code: code.to_string(),
                    flags: flags.to_string(),
                    opts: opts
                        .chunks(2)
                        .filter_map(|pair| match pair {
                            [key, value] => Some((key.to_string(), value.to_string())),
                            _ => None,
                        })
                        .collect(),
                    description: description.to_string(),
                    submap: submap.to_string(),
                    submap_reset: reset.to_string(),
                    file: PathBuf::from(file),
                    line: line.parse::<usize>().unwrap_or(1).saturating_sub(1),
                    exact: *exact == "1",
                    enabled: *enabled == "1",
                });
            }
            ["OK"] => finished = true,
            _ => {}
        }
    }

    if !finished && result.errors.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("Could not evaluate {:?}: {}", main, stderr.trim());
    }
    Ok(result)
}

pub(super) fn evaluate(main: &Path) -> Result<Evaluation> {
    run(main, None)
}

/// Problems found while evaluating the active config.
pub fn config_errors() -> Result<Vec<String>> {
    Ok(evaluate(&get_config_path()?)?.errors)
}

/// The modifier names Hyprland accepts, plus their sided variants.
fn is_modifier(name: &str) -> bool {
    let upper = name.to_uppercase();
    let base = upper
        .strip_suffix("_L")
        .or_else(|| upper.strip_suffix("_R"))
        .unwrap_or(&upper);
    matches!(
        base,
        "SHIFT" | "CAPS" | "CTRL" | "CONTROL" | "ALT" | "SUPER"
    ) || matches!(
        upper.as_str(),
        "WIN" | "LOGO" | "META" | "MOD1" | "MOD2" | "MOD3" | "MOD4" | "MOD5"
    )
}

/// `"SUPER + SHIFT + Q"` -> `("SUPER SHIFT", "Q")`
fn split_keys(keys: &str) -> (String, String) {
    let parts: Vec<&str> = keys.split('+').map(str::trim).collect();
    let mods = parts[..parts.len() - 1]
        .iter()
        .take_while(|p| is_modifier(p))
        .count();
    (parts[..mods].join(" "), parts[mods..].join(" + "))
}

/// How Hyprland compares key strings in `hl.unbind`: order matters, spaces and case do not.
fn normalize_keys(keys: &str) -> String {
    keys.split_whitespace().collect::<String>().to_lowercase()
}

fn join_keys(mods: &str, key: &str) -> Result<String> {
    let is_separator = |c: char| c == '+' || c.is_whitespace();
    let mut parts: Vec<&str> = mods.split(is_separator).filter(|p| !p.is_empty()).collect();
    if let Some(bad) = parts.iter().find(|m| !is_modifier(m)) {
        bail!("Unknown modifier: {}", bad);
    }
    parts.extend(key.split('+').map(str::trim));

    for part in key.split('+').map(str::trim) {
        let known = ["mouse:", "switch:", "code:"]
            .iter()
            .any(|p| part.starts_with(p))
            || matches!(
                part,
                "catchall" | "mouse_up" | "mouse_down" | "mouse_left" | "mouse_right"
            )
            || xkb::keysym_from_name(part, xkb::KEYSYM_CASE_INSENSITIVE)
                != xkb::Keysym::from(xkb::keysyms::KEY_NoSymbol);
        if part.is_empty() || !known {
            bail!("Unknown key: '{}'", part);
        }
    }
    Ok(parts.join(" + "))
}

/// Quotes `s` as a single-line Lua string.
pub fn lua_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_ascii_control() => out.push_str(&format!("\\{:03}", c as u8)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Lua source for a dispatcher as shown in the UI. `exec`/`execr` take a plain command,
/// everything else takes Lua arguments, e.g. `window.move` with `{ workspace = 1 }`.
pub fn action_code(dispatcher: &str, args: &str) -> Result<String> {
    let (name, args) = (dispatcher.trim(), args.trim());
    if args.contains('\n') {
        bail!("Arguments must fit on one line");
    }
    match name {
        "exec" => Ok(format!("hl.dsp.exec_cmd({})", lua_quote(args))),
        "execr" => Ok(format!("hl.dsp.exec_raw({})", lua_quote(args))),
        "macro" => Ok(format!(
            "function() for _, d in ipairs({{ {} }}) do hl.dispatch(d) end end",
            args
        )),
        "function" => bail!(
            "This keybind runs a Lua function ({}). Change it there, or pick another dispatcher.",
            args
        ),
        _ if LUA_DISPATCHERS.contains(&name) => Ok(format!("hl.dsp.{}({})", name, args)),
        _ if name.starts_with("plugin.") => Ok(format!("hl.{}({})", name, args)),
        _ => bail!(
            "Unknown Lua dispatcher '{}'. Examples: exec, focus, window.close",
            name
        ),
    }
}

/// Splits the arguments of a `macro` back into (dispatcher, args) pairs.
pub fn split_macro(args: &str) -> Vec<(String, String)> {
    let mut parts = Vec::new();
    let (mut depth, mut start, mut in_string, mut escaped) = (0i32, 0, false, false);
    for (i, c) in args.char_indices() {
        if in_string {
            in_string = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        match c {
            '"' => in_string = true,
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&args[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&args[start..]);

    parts
        .iter()
        .filter_map(|p| {
            let (name, rest) = p.trim().split_once('(')?;
            let name = name
                .strip_prefix("hl.dsp.")
                .or_else(|| name.strip_prefix("hl."))?;
            Some((name.to_string(), rest.strip_suffix(')')?.to_string()))
        })
        .collect()
}

fn bind_statement(
    keys: &str,
    code: &str,
    opts: &[(String, String)],
    submap: &str,
    reset: &str,
) -> String {
    let mut line = format!("hl.bind({}, {}", lua_quote(keys), code);
    if !opts.is_empty() {
        let opts: Vec<String> = opts.iter().map(|(k, v)| format!("{} = {}", k, v)).collect();
        line.push_str(&format!(", {{ {} }}", opts.join(", ")));
    }
    line.push(')');

    if submap.is_empty() {
        return line;
    }
    let reset = if reset.is_empty() {
        String::new()
    } else {
        format!("{}, ", lua_quote(reset))
    };
    format!(
        "hl.define_submap({}, {}function() {} end)",
        lua_quote(submap),
        reset,
        line
    )
}

/// New content of a keybind, in the form the UI uses.
#[derive(Debug, Clone, Default)]
pub struct LuaEdit {
    pub mods: String,
    pub key: String,
    pub dispatcher: String,
    pub args: String,
    pub submap: Option<String>,
    pub description: Option<String>,
    /// Bind flag letters as in `bindl`; `None` keeps the current options.
    pub flags: Option<String>,
}

const FLAG_OPTIONS: [(char, &str); 6] = [
    ('e', "repeating"),
    ('l', "locked"),
    ('r', "release"),
    ('n', "non_consuming"),
    ('t', "transparent"),
    ('m', "mouse"),
];

impl LuaEdit {
    fn statement(&self, old: Option<&LuaBind>, all: &[LuaBind]) -> Result<String> {
        let keys = join_keys(&self.mods, &self.key)?;
        let code = match old {
            // Unchanged actions keep their exact source, also when we do not know the dispatcher.
            Some(o) if o.exact && o.dispatcher == self.dispatcher && o.args == self.args => {
                o.code.clone()
            }
            _ => action_code(&self.dispatcher, &self.args)?,
        };

        let mut opts = old.map_or(Vec::new(), |o| o.opts.clone());
        if let Some(flags) = &self.flags {
            opts.retain(|(k, _)| !FLAG_OPTIONS.iter().any(|(_, name)| k == name));
            for (letter, name) in FLAG_OPTIONS {
                if flags.contains(letter) {
                    opts.push((name.to_string(), "true".to_string()));
                }
            }
        }
        opts.retain(|(k, _)| k != "description" && k != "desc");
        if let Some(d) = self.description.as_deref().filter(|d| !d.trim().is_empty()) {
            opts.push(("description".to_string(), lua_quote(d.trim())));
        }

        let submap = self.submap.as_deref().unwrap_or("").trim();
        // Binds of one submap share its "return to" setting.
        let reset = all
            .iter()
            .find(|b| !submap.is_empty() && b.submap == submap)
            .map_or("", |b| b.submap_reset.as_str());
        Ok(bind_statement(&keys, &code, &opts, submap, reset))
    }
}

/// `None` as replacement deletes the bind.
type Change = (Keybind, Option<LuaEdit>);

struct Overlay {
    main: PathBuf,
    path: PathBuf,
    before: Evaluation,
    lines: Vec<String>,
}

impl Overlay {
    fn load() -> Result<Self> {
        let main = absolute(&get_config_path()?);
        let path = overlay_path(&main);
        let before = evaluate(&main)?;
        let lines = match std::fs::read_to_string(&path) {
            Ok(content) if content.starts_with(OVERLAY_HEADER) => {
                content.lines().map(str::to_string).collect()
            }
            Ok(content) if !content.trim().is_empty() => bail!(
                "{:?} already exists and was not created by hyprKCS. Rename it first.",
                path
            ),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).context(format!("Could not read {:?}", path))
            }
            _ => vec![OVERLAY_HEADER.to_string()],
        };
        Ok(Self {
            main,
            path,
            before,
            lines,
        })
    }

    /// Evaluates the edited config and writes it only if it loads as intended.
    fn save(self, expected_binds: usize) -> Result<()> {
        let old_main = std::fs::read_to_string(&self.main)
            .with_context(|| format!("Could not read {:?}", self.main))?;
        let mut new_main = old_main.clone();
        let mentioned = old_main
            .lines()
            .any(|l| l.trim_start().starts_with(OVERLAY_REQUIRE));
        if !self.before.files.contains(&self.path) && !mentioned {
            if !new_main.is_empty() && !new_main.ends_with('\n') {
                new_main.push('\n');
            }
            new_main.push_str(&format!(
                "\n-- hyprKCS keybind changes, keep this last\n{}\n",
                OVERLAY_REQUIRE
            ));
        }
        let overlay = self.lines.join("\n") + "\n";

        let after = run(&self.main, Some((&new_main, &overlay)))?;
        if let Some(error) = after
            .errors
            .iter()
            .find(|e| !self.before.errors.contains(e))
        {
            bail!("Not saved, the config would fail to load: {}", error);
        }
        if !after.files.contains(&self.path) {
            bail!(
                "Not saved: {:?} never reaches {}. Add that line where it runs last.",
                self.main,
                OVERLAY_REQUIRE
            );
        }
        if after.binds.len() != expected_binds {
            bail!("Not saved: the change would affect other keybinds");
        }

        // Overlay first, so the main config never requires a missing file.
        std::fs::write(&self.path, overlay)
            .with_context(|| format!("Failed to write {:?}", self.path))?;
        if new_main != old_main {
            std::fs::write(&self.main, new_main)
                .with_context(|| format!("Failed to write {:?}", self.main))?;
        }
        invalidate_parser_cache();
        Ok(())
    }

    /// Index of the overlay line that creates `bind`, `None` if it comes from the user's config.
    fn line_of(&self, bind: &LuaBind) -> Result<Option<usize>> {
        if bind.file != self.path {
            return Ok(None);
        }
        let shared = self
            .before
            .binds
            .iter()
            .filter(|b| b.file == bind.file && b.line == bind.line)
            .count();
        let ours = self
            .lines
            .get(bind.line)
            .is_some_and(|l| l.starts_with("hl.bind(") || l.starts_with("hl.define_submap("));
        if shared != 1 || !ours {
            bail!(
                "{:?} line {} was edited by hand, change it there",
                self.path,
                bind.line + 1
            );
        }
        Ok(Some(bind.line))
    }
}

/// Applies changes as one edit. Returns how many were applied and why others were skipped.
fn apply(changes: Vec<Change>) -> Result<(usize, Vec<String>)> {
    let mut overlay = Overlay::load()?;
    let binds = overlay.before.binds.clone();
    let mut skipped = Vec::new();

    // Bind index -> new statement (None = delete).
    let mut targets: HashMap<usize, Option<String>> = HashMap::new();
    for (old, edit) in &changes {
        let found = (0..binds.len()).find(|i| !targets.contains_key(i) && binds[*i].matches(old));
        let Some(index) = found else {
            skipped.push("The config changed on disk, reload and try again".to_string());
            continue;
        };
        let statement = edit
            .as_ref()
            .map(|e| e.statement(Some(&binds[index]), &binds))
            .transpose();
        match statement {
            Ok(s) => {
                targets.insert(index, s);
            }
            Err(e) => skipped.push(e.to_string()),
        }
    }

    // hl.unbind removes every bind with the same keys, in all submaps. Whatever else
    // shares the keys has to be added again afterwards.
    let mut unbinds: Vec<String> = Vec::new();
    let mut restored: Vec<usize> = Vec::new();
    let mut order: Vec<usize> = targets.keys().copied().collect();
    order.sort_unstable();
    for &index in &order {
        let bind = &binds[index];
        let key = normalize_keys(&bind.keys);
        if bind.file == overlay.path
            || !targets.contains_key(&index)
            || unbinds.iter().any(|k| normalize_keys(k) == key)
        {
            continue;
        }
        let siblings: Vec<usize> = (0..binds.len())
            .filter(|i| !targets.contains_key(i) && normalize_keys(&binds[*i].keys) == key)
            .collect();
        if let Some(&blocker) = siblings
            .iter()
            .find(|i| !binds[**i].exact || !binds[**i].enabled)
        {
            let b = &binds[blocker];
            skipped.push(format!(
                "{} is also bound to something hyprKCS cannot recreate ({}:{}). Edit it there.",
                b.keys,
                b.file.display(),
                b.line + 1
            ));
            targets.retain(|i, _| normalize_keys(&binds[*i].keys) != key);
            continue;
        }
        unbinds.push(bind.keys.clone());
        restored.extend(siblings);
    }
    order.retain(|i| targets.contains_key(i));
    if order.is_empty() {
        return Ok((0, skipped));
    }

    // Moved and changed statements go to the end, after any unbind of the same keys.
    let mut obsolete = HashSet::new();
    for &index in order.iter().chain(&restored) {
        obsolete.extend(overlay.line_of(&binds[index])?);
    }
    let mut lines: Vec<String> = overlay
        .lines
        .iter()
        .enumerate()
        .filter(|(i, _)| !obsolete.contains(i))
        .map(|(_, l)| l.clone())
        .collect();
    lines.extend(
        unbinds
            .iter()
            .map(|k| format!("hl.unbind({})", lua_quote(k))),
    );
    lines.extend(restored.iter().map(|&i| binds[i].statement()));
    lines.extend(order.iter().filter_map(|i| targets[i].clone()));
    overlay.lines = lines;

    let deleted = targets.values().filter(|s| s.is_none()).count();
    overlay.save(binds.len() - deleted)?;
    Ok((order.len(), skipped))
}

fn apply_one(change: Change) -> Result<()> {
    let (_, skipped) = apply(vec![change])?;
    skipped
        .into_iter()
        .next()
        .map_or(Ok(()), |e| Err(anyhow!(e)))
}

pub fn replace_bind(old: &Keybind, edit: LuaEdit) -> Result<()> {
    apply_one((old.clone(), Some(edit)))
}

pub fn remove_bind(old: &Keybind) -> Result<()> {
    apply_one((old.clone(), None))
}

/// Returns (updated, failed).
pub fn replace_binds(edits: Vec<(Keybind, LuaEdit)>) -> Result<(usize, usize)> {
    let total = edits.len();
    let (updated, skipped) = apply(edits.into_iter().map(|(k, e)| (k, Some(e))).collect())?;
    for reason in skipped {
        eprintln!("Keybind not updated: {}", reason);
    }
    Ok((updated, total - updated))
}

/// Adds a bind and returns its line in the overlay.
pub fn add_bind(edit: LuaEdit) -> Result<usize> {
    let mut overlay = Overlay::load()?;
    let statement = edit.statement(None, &overlay.before.binds)?;
    overlay.lines.push(statement);
    let line = overlay.lines.len() - 1;
    let expected = overlay.before.binds.len() + 1;
    overlay.save(expected)?;
    Ok(line)
}

pub fn create_submap(name: &str, reset_key: Option<&str>, exit_target: &str) -> Result<()> {
    let Some(reset_key) = reset_key.filter(|k| !k.trim().is_empty()) else {
        // A Lua submap only exists through its binds.
        bail!("Set a reset key, a Lua submap needs at least one keybind");
    };
    add_bind(LuaEdit {
        key: reset_key.trim().to_string(),
        dispatcher: "submap".to_string(),
        args: lua_quote(exit_target),
        submap: Some(name.to_string()),
        ..Default::default()
    })
    .map(|_| ())
}
