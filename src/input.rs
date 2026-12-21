//! Frontend actions, and configurable keyboard / gamepad bindings for them.

use eframe::egui::{self, Key};
use gilrs::{Axis, Button, EventType, Gilrs};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Launch,
    Back,
    Menu,
    Favorite,
    NextFilter,
    PrevFilter,
    Search,
    Rescan,
    ToggleClones,
    ToggleFullscreen,
}

impl Action {
    pub const ALL: [Action; 16] = [
        Action::Up,
        Action::Down,
        Action::PageUp,
        Action::PageDown,
        Action::Home,
        Action::End,
        Action::Launch,
        Action::Back,
        Action::Menu,
        Action::Favorite,
        Action::NextFilter,
        Action::PrevFilter,
        Action::Search,
        Action::Rescan,
        Action::ToggleClones,
        Action::ToggleFullscreen,
    ];

    /// The name used in the config file.
    pub fn name(self) -> &'static str {
        match self {
            Action::Up => "up",
            Action::Down => "down",
            Action::PageUp => "page_up",
            Action::PageDown => "page_down",
            Action::Home => "home",
            Action::End => "end",
            Action::Launch => "launch",
            Action::Back => "back",
            Action::Menu => "menu",
            Action::Favorite => "favorite",
            Action::NextFilter => "next_filter",
            Action::PrevFilter => "prev_filter",
            Action::Search => "search",
            Action::Rescan => "rescan",
            Action::ToggleClones => "toggle_clones",
            Action::ToggleFullscreen => "fullscreen",
        }
    }

    fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == s)
    }

    fn repeats(self) -> bool {
        matches!(
            self,
            Action::Up | Action::Down | Action::PageUp | Action::PageDown
        )
    }

    /// Actions whose keys still work while the search box has focus.
    fn works_while_typing(self) -> bool {
        matches!(
            self,
            Action::Up
                | Action::Down
                | Action::PageUp
                | Action::PageDown
                | Action::ToggleFullscreen
        )
    }

    fn default_keys(self) -> &'static [&'static str] {
        match self {
            Action::Up => &["ArrowUp"],
            Action::Down => &["ArrowDown"],
            Action::PageUp => &["ArrowLeft", "PageUp"],
            Action::PageDown => &["ArrowRight", "PageDown"],
            Action::Home => &["Home"],
            Action::End => &["End"],
            Action::Launch => &["Enter", "1", "Ctrl"],
            Action::Back => &["Escape", "Backspace", "Alt"],
            Action::Menu => &["M"],
            Action::Favorite => &["F", "Space"],
            Action::NextFilter => &["Tab", "2"],
            Action::PrevFilter => &[],
            Action::Search => &["Slash"],
            Action::Rescan => &["R"],
            Action::ToggleClones => &["C"],
            Action::ToggleFullscreen => &["F11"],
        }
    }

    fn default_buttons(self) -> &'static [&'static str] {
        match self {
            Action::Up => &["DPadUp"],
            Action::Down => &["DPadDown"],
            Action::PageUp => &["DPadLeft"],
            Action::PageDown => &["DPadRight"],
            Action::Launch => &["South", "Start"],
            Action::Back => &["East"],
            Action::Menu => &["Mode"],
            Action::Favorite => &["North"],
            Action::NextFilter => &["RightTrigger", "Select"],
            Action::PrevFilter => &["LeftTrigger"],
            Action::ToggleClones => &["West"],
            _ => &[],
        }
    }
}

/// Builds (binding, action) pairs: the user's list for an action replaces its default.
fn build<T>(
    user: &BTreeMap<String, Vec<String>>,
    defaults: fn(Action) -> &'static [&'static str],
    parse: fn(&str) -> Option<T>,
    section: &str,
    warnings: &mut Vec<String>,
) -> Vec<(T, Action)> {
    for name in user.keys() {
        if Action::from_name(name).is_none() {
            warnings.push(format!("[{section}] unknown action \"{name}\""));
        }
    }
    let mut out = Vec::new();
    for a in Action::ALL {
        let names: Vec<&str> = match user.get(a.name()) {
            Some(v) => v.iter().map(String::as_str).collect(),
            None => defaults(a).to_vec(),
        };
        for n in names {
            match parse(n) {
                Some(t) => out.push((t, a)),
                None => warnings.push(format!("[{section}] {}: unknown name \"{n}\"", a.name())),
            }
        }
    }
    out
}

// ---- keyboard ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyBind {
    Key(Key),
    // Modifier keys aren't egui key events, but arcade encoders use them as buttons.
    Ctrl,
    Alt,
    Shift,
}

fn parse_key(name: &str) -> Option<KeyBind> {
    match name.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => return Some(KeyBind::Ctrl),
        "alt" => return Some(KeyBind::Alt),
        "shift" => return Some(KeyBind::Shift),
        _ => {}
    }
    Key::from_name(name)
        .or_else(|| name.strip_prefix("Num").and_then(Key::from_name))
        .or_else(|| {
            (name.len() == 1)
                .then(|| Key::from_name(&name.to_ascii_uppercase()))
                .flatten()
        })
        .map(KeyBind::Key)
}

pub struct Keyboard {
    binds: Vec<(KeyBind, Action)>,
    prev_mods: egui::Modifiers,
}

impl Keyboard {
    pub fn new(user: &BTreeMap<String, Vec<String>>, warnings: &mut Vec<String>) -> Self {
        Self {
            binds: build(user, Action::default_keys, parse_key, "keys", warnings),
            prev_mods: egui::Modifiers::NONE,
        }
    }

    /// Reads this frame's key presses. Bound keys are removed from egui's input
    /// so widgets don't also react to them.
    pub fn poll(&mut self, ctx: &egui::Context, typing: bool, out: &mut Vec<Action>) {
        let binds = &self.binds;
        let mods = ctx.input_mut(|i| {
            i.events.retain(|e| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat,
                    ..
                } = e
                else {
                    return true;
                };
                let mut used = false;
                for &(b, a) in binds {
                    if b == KeyBind::Key(*key)
                        && (!*repeat || a.repeats())
                        && (!typing || a.works_while_typing())
                    {
                        out.push(a);
                        used = true;
                    }
                }
                !used
            });
            i.modifiers
        });
        if !typing {
            let prev = self.prev_mods;
            for &(b, a) in &self.binds {
                let pressed = match b {
                    KeyBind::Ctrl => mods.ctrl && !prev.ctrl,
                    KeyBind::Alt => mods.alt && !prev.alt,
                    KeyBind::Shift => mods.shift && !prev.shift,
                    KeyBind::Key(_) => false,
                };
                if pressed {
                    out.push(a);
                }
            }
        }
        self.prev_mods = mods;
    }
}

// ---- gamepad ----

const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_RATE: Duration = Duration::from_millis(70);
const STICK_PRESS: f32 = 0.6;
const STICK_RELEASE: f32 = 0.3;

pub fn parse_button(name: &str) -> Option<Button> {
    Some(match name {
        "South" | "A" => Button::South,
        "East" | "B" => Button::East,
        "North" | "Y" => Button::North,
        "West" | "X" => Button::West,
        "C" => Button::C,
        "Z" => Button::Z,
        "LeftTrigger" | "LB" => Button::LeftTrigger,
        "LeftTrigger2" | "LT" => Button::LeftTrigger2,
        "RightTrigger" | "RB" => Button::RightTrigger,
        "RightTrigger2" | "RT" => Button::RightTrigger2,
        "Select" | "Back" => Button::Select,
        "Start" => Button::Start,
        "Mode" | "Guide" => Button::Mode,
        "LeftThumb" => Button::LeftThumb,
        "RightThumb" => Button::RightThumb,
        "DPadUp" => Button::DPadUp,
        "DPadDown" => Button::DPadDown,
        "DPadLeft" => Button::DPadLeft,
        "DPadRight" => Button::DPadRight,
        _ => return None,
    })
}

pub struct Gamepads {
    gilrs: Option<Gilrs>,
    binds: Vec<(Button, Action)>,
    kill_combo: Vec<Button>,
    /// A held direction and when it next repeats.
    held: Option<(Action, Instant)>,
    combo_since: Option<Instant>,
}

impl Gamepads {
    pub fn new() -> Self {
        Self {
            gilrs: Gilrs::new().ok(),
            binds: Vec::new(),
            kill_combo: Vec::new(),
            held: None,
            combo_since: None,
        }
    }

    pub fn configure(
        &mut self,
        user: &BTreeMap<String, Vec<String>>,
        kill_combo: &[String],
        warnings: &mut Vec<String>,
    ) {
        self.binds = build(
            user,
            Action::default_buttons,
            parse_button,
            "gamepad",
            warnings,
        );
        self.kill_combo = kill_combo
            .iter()
            .filter_map(|n| {
                let b = parse_button(n);
                if b.is_none() {
                    warnings.push(format!("kill_combo: unknown button \"{n}\""));
                }
                b
            })
            .collect();
    }

    pub fn connected(&self) -> bool {
        self.gilrs
            .as_ref()
            .is_some_and(|g| g.gamepads().next().is_some())
    }

    fn actions_for(&self, b: Button) -> impl Iterator<Item = Action> + '_ {
        self.binds
            .iter()
            .filter(move |(x, _)| *x == b)
            .map(|&(_, a)| a)
    }

    pub fn poll(&mut self, out: &mut Vec<Action>) {
        let Some(gilrs) = &mut self.gilrs else {
            return;
        };
        let mut events = Vec::new();
        while let Some(ev) = gilrs.next_event() {
            events.push(ev.event);
        }
        let now = Instant::now();
        for ev in events {
            match ev {
                EventType::ButtonPressed(b, _) => {
                    let actions: Vec<Action> = self.actions_for(b).collect();
                    for a in actions {
                        out.push(a);
                        if a.repeats() {
                            self.held = Some((a, now + REPEAT_DELAY));
                        }
                    }
                }
                EventType::ButtonReleased(b, _) => {
                    if let Some((held, _)) = self.held {
                        if self.actions_for(b).any(|a| a == held) {
                            self.held = None;
                        }
                    }
                }
                EventType::AxisChanged(Axis::LeftStickY, v, _) => {
                    let dir = if v > STICK_PRESS {
                        Some(Action::Up)
                    } else if v < -STICK_PRESS {
                        Some(Action::Down)
                    } else {
                        None
                    };
                    match dir {
                        Some(a) if self.held.map(|h| h.0) != Some(a) => {
                            out.push(a);
                            self.held = Some((a, now + REPEAT_DELAY));
                        }
                        None if v.abs() < STICK_RELEASE
                            && matches!(self.held, Some((Action::Up | Action::Down, _))) =>
                        {
                            self.held = None;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if let Some((a, next)) = &mut self.held {
            if now >= *next {
                out.push(*a);
                *next = now + REPEAT_RATE;
            }
        }
    }

    /// While a game runs: discards navigation input and reports whether the
    /// kill combo has been held for `hold`.
    pub fn kill_combo_held(&mut self, hold: Duration) -> bool {
        self.held = None;
        let Some(g) = &mut self.gilrs else {
            return false;
        };
        while g.next_event().is_some() {}
        let pressed = !self.kill_combo.is_empty()
            && g.gamepads()
                .any(|(_, pad)| self.kill_combo.iter().all(|&b| pad.is_pressed(b)));
        match (pressed, self.combo_since) {
            (true, Some(t)) => t.elapsed() >= hold,
            (true, None) => {
                self.combo_since = Some(Instant::now());
                false
            }
            (false, _) => {
                self.combo_since = None;
                false
            }
        }
    }

    /// Discards pending input, e.g. presses made while a game was running.
    pub fn drain(&mut self) {
        if let Some(g) = &mut self.gilrs {
            while g.next_event().is_some() {}
        }
        self.held = None;
        self.combo_since = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_key_names() {
        assert_eq!(parse_key("Enter"), Some(KeyBind::Key(Key::Enter)));
        assert_eq!(parse_key("1"), Some(KeyBind::Key(Key::Num1)));
        assert_eq!(parse_key("Num5"), Some(KeyBind::Key(Key::Num5)));
        assert_eq!(parse_key("f"), Some(KeyBind::Key(Key::F)));
        assert_eq!(parse_key("Ctrl"), Some(KeyBind::Ctrl));
        assert_eq!(parse_key("Bogus"), None);
    }

    #[test]
    fn defaults_are_valid_and_overrides_replace_them() {
        let mut warnings = Vec::new();
        let kb = Keyboard::new(&BTreeMap::new(), &mut warnings);
        let mut pad = Gamepads {
            gilrs: None,
            binds: vec![],
            kill_combo: vec![],
            held: None,
            combo_since: None,
        };
        pad.configure(
            &BTreeMap::new(),
            &["Start".into(), "Select".into()],
            &mut warnings,
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(kb.binds.contains(&(KeyBind::Ctrl, Action::Launch)));
        assert_eq!(pad.kill_combo, vec![Button::Start, Button::Select]);

        let mut user = BTreeMap::new();
        user.insert("launch".to_string(), vec!["Space".to_string()]);
        user.insert("jump".to_string(), vec!["J".to_string()]);
        let kb = Keyboard::new(&user, &mut warnings);
        let launch: Vec<_> = kb.binds.iter().filter(|b| b.1 == Action::Launch).collect();
        assert_eq!(launch, vec![&(KeyBind::Key(Key::Space), Action::Launch)]);
        assert_eq!(warnings, vec!["[keys] unknown action \"jump\""]);
    }
}
