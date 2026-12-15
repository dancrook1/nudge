//! Shortcuts that work in any app: what each one is, its keys, and their
//! registration with macOS.

use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use gpui::{App, Global, Keystroke, OperatingSystem};
use nudge_core::{Binding, Hotkey, Store};
use std::{collections::HashSet, fmt};

pub struct Info {
    pub label: &'static str,
    pub description: &'static str,
    /// GPUI keystroke syntax.
    pub default_keys: &'static str,
}

pub fn info(hotkey: Hotkey) -> &'static Info {
    match hotkey {
        Hotkey::CaptureArea => &Info {
            label: "Capture an area",
            description: "Draw a box. Saves to a new note.",
            default_keys: "ctrl-shift-4",
        },
        Hotkey::CaptureScreen => &Info {
            label: "Capture the screen",
            description: "The display under the pointer.",
            default_keys: "ctrl-shift-3",
        },
        Hotkey::RemindSelection => &Info {
            label: "Remind me about selection",
            description: "Select text, press, pick a time.",
            default_keys: "ctrl-shift-r",
        },
    }
}

/// A key and its modifiers, with shifted symbols turned back into shift plus
/// the key, so `ctrl-$` and `ctrl-shift-4` are the same combo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combo {
    ctrl: bool,
    alt: bool,
    shift: bool,
    cmd: bool,
    /// Lowercase, as GPUI names it: `r`, `4`, `f5`, `space`, `[`.
    key: String,
}

/// US layout: the symbol a shifted key types, and the key itself.
const SHIFTED: [(char, char); 21] = [
    ('!', '1'),
    ('@', '2'),
    ('#', '3'),
    ('$', '4'),
    ('%', '5'),
    ('^', '6'),
    ('&', '7'),
    ('*', '8'),
    ('(', '9'),
    (')', '0'),
    ('_', '-'),
    ('+', '='),
    ('{', '['),
    ('}', ']'),
    ('|', '\\'),
    (':', ';'),
    ('"', '\''),
    ('<', ','),
    ('>', '.'),
    ('?', '/'),
    ('~', '`'),
];

/// Punctuation keys and their physical key codes.
const PUNCTUATION: [(&str, Code); 11] = [
    ("-", Code::Minus),
    ("=", Code::Equal),
    ("[", Code::BracketLeft),
    ("]", Code::BracketRight),
    ("\\", Code::Backslash),
    (";", Code::Semicolon),
    ("'", Code::Quote),
    (",", Code::Comma),
    (".", Code::Period),
    ("/", Code::Slash),
    ("`", Code::Backquote),
];

/// Combos macOS keeps for itself. A small list of the ones people reach for.
const RESERVED: [&str; 15] = [
    "cmd-shift-3",
    "cmd-shift-4",
    "cmd-shift-5",
    "cmd-space",
    "cmd-alt-space",
    "ctrl-space",
    "ctrl-cmd-space",
    "cmd-tab",
    "cmd-`",
    "cmd-q",
    "cmd-shift-q",
    "ctrl-cmd-q",
    "cmd-h",
    "cmd-m",
    "cmd-alt-d",
];

impl Combo {
    pub fn from_keystroke(keystroke: &Keystroke) -> Self {
        let m = keystroke.modifiers;
        let mut combo = Self {
            ctrl: m.control,
            alt: m.alt,
            shift: m.shift,
            cmd: m.platform,
            key: keystroke.key.to_lowercase(),
        };
        let mut chars = keystroke.key.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if c.is_ascii_uppercase() {
                combo.shift = true;
            } else if let Some(&(_, base)) = SHIFTED.iter().find(|(symbol, _)| *symbol == c) {
                combo.shift = true;
                combo.key = base.to_string();
            }
        }
        combo
    }

    /// Reads GPUI keystroke syntax such as `ctrl-shift-4`.
    pub fn parse(keys: &str) -> Option<Self> {
        Keystroke::parse_with_os(keys, OperatingSystem::Mac)
            .ok()
            .map(|k| Self::from_keystroke(&k))
    }

    fn is_function_key(&self) -> bool {
        self.key
            .strip_prefix('f')
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=20).contains(&n))
    }

    fn code(&self) -> Option<Code> {
        let key = self.key.as_str();
        let mut chars = key.chars();
        let name = match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_lowercase() => format!("Key{}", c.to_ascii_uppercase()),
            (Some(c), None) if c.is_ascii_digit() => format!("Digit{c}"),
            _ if self.is_function_key() => key.to_uppercase(),
            _ if key == "space" => "Space".to_owned(),
            _ => {
                return PUNCTUATION
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, code)| *code);
            }
        };
        name.parse().ok()
    }

    /// The macOS registration for this combo. `None` for keys it can't use.
    pub fn hotkey(&self) -> Option<HotKey> {
        let mut mods = Modifiers::empty();
        mods.set(Modifiers::CONTROL, self.ctrl);
        mods.set(Modifiers::ALT, self.alt);
        mods.set(Modifiers::SHIFT, self.shift);
        mods.set(Modifiers::META, self.cmd);
        Some(HotKey::new(Some(mods), self.code()?))
    }

    /// `⌃⌥⇧⌘R`, in Apple's modifier order.
    pub fn glyphs(&self) -> String {
        let mut out = String::new();
        for (on, glyph) in [
            (self.ctrl, '⌃'),
            (self.alt, '⌥'),
            (self.shift, '⇧'),
            (self.cmd, '⌘'),
        ] {
            if on {
                out.push(glyph);
            }
        }
        match self.key.as_str() {
            "space" => out.push_str("Space"),
            "tab" => out.push('⇥'),
            "enter" => out.push('↩'),
            "escape" => out.push('⎋'),
            "backspace" => out.push('⌫'),
            key => out.push_str(&key.to_uppercase()),
        }
        out
    }
}

/// GPUI keystroke syntax, the form stored in the database.
impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.ctrl, "ctrl-"),
            (self.alt, "alt-"),
            (self.shift, "shift-"),
            (self.cmd, "cmd-"),
        ] {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(&self.key)
    }
}

/// Why a recorded combo can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NeedsModifier,
    TakenByMacos,
    UsedFor(Hotkey),
    UnusableKey,
}

impl Refusal {
    pub fn message(&self, combo: &Combo) -> String {
        match self {
            Refusal::NeedsModifier => "Add ⌘, ⌃ or ⌥".to_owned(),
            Refusal::TakenByMacos => format!("{} is taken by macOS", combo.glyphs()),
            Refusal::UsedFor(other) => format!("Already used for {}", info(*other).label),
            Refusal::UnusableKey => "Use a letter, digit, F-key or punctuation".to_owned(),
        }
    }
}

/// Checks a combo recorded for `hotkey` against macOS and the other shortcuts.
pub fn check(combo: &Combo, hotkey: Hotkey, others: &[(Hotkey, Combo)]) -> Result<(), Refusal> {
    if RESERVED
        .iter()
        .any(|reserved| Combo::parse(reserved).as_ref() == Some(combo))
    {
        return Err(Refusal::TakenByMacos);
    }
    if !(combo.ctrl || combo.alt || combo.cmd || combo.is_function_key()) {
        return Err(Refusal::NeedsModifier);
    }
    if combo.code().is_none() {
        return Err(Refusal::UnusableKey);
    }
    match others.iter().find(|(h, c)| *h != hotkey && c == combo) {
        Some((other, _)) => Err(Refusal::UsedFor(*other)),
        None => Ok(()),
    }
}

/// The combo a shortcut uses now, if it is on.
pub fn current(store: &Store, hotkey: Hotkey) -> Option<Combo> {
    match store.binding(hotkey) {
        Ok(Binding::Default) => Combo::parse(info(hotkey).default_keys),
        Ok(Binding::Keys(keys)) => Combo::parse(&keys),
        Ok(Binding::Cleared) => None,
        Err(e) => {
            eprintln!(
                "nudge: reading the {} shortcut failed: {e}",
                hotkey.as_str()
            );
            None
        }
    }
}

struct Registry {
    manager: GlobalHotKeyManager,
    active: Vec<(Hotkey, HotKey)>,
    /// Shortcuts macOS refused, usually because another app holds the keys.
    failed: HashSet<Hotkey>,
}

impl Global for Registry {}

/// Registers the stored shortcuts and calls `on_press` on the main thread
/// each time one is pressed, for as long as the app runs.
pub fn start(store: &Store, on_press: fn(Hotkey, &mut App), cx: &mut App) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(manager) => manager,
        Err(e) => {
            eprintln!("nudge: global shortcuts are off: {e}");
            return;
        }
    };
    cx.set_global(Registry {
        manager,
        active: Vec::new(),
        failed: HashSet::new(),
    });
    sync(store, cx);

    let (tx, rx) = async_channel::unbounded();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            tx.try_send(event.id).ok();
        }
    }));
    cx.spawn(async move |cx| {
        while let Ok(id) = rx.recv().await {
            cx.update(|cx| {
                let hotkey = cx
                    .global::<Registry>()
                    .active
                    .iter()
                    .find(|(_, registered)| registered.id() == id)
                    .map(|(hotkey, _)| *hotkey);
                if let Some(hotkey) = hotkey {
                    on_press(hotkey, cx);
                }
            });
        }
    })
    .detach();
}

/// Registers the stored shortcuts again, after a change in settings.
pub fn sync(store: &Store, cx: &mut App) {
    pause(cx);
    let Some(registry) = cx.try_global::<Registry>() else {
        return;
    };
    let mut active = Vec::new();
    let mut failed = HashSet::new();
    for hotkey in Hotkey::ALL {
        let Some(registration) = current(store, hotkey).and_then(|c| c.hotkey()) else {
            continue;
        };
        match registry.manager.register(registration) {
            Ok(()) => active.push((hotkey, registration)),
            Err(e) => {
                eprintln!("nudge: cannot register {}: {e}", hotkey.as_str());
                failed.insert(hotkey);
            }
        }
    }
    let registry = cx.global_mut::<Registry>();
    registry.active = active;
    registry.failed = failed;
}

/// Unregisters every shortcut, so recording a new one in settings sees the
/// keys instead of firing them. [`sync`] turns them back on.
pub fn pause(cx: &mut App) {
    let Some(registry) = cx.try_global::<Registry>() else {
        return;
    };
    for (_, registration) in &registry.active {
        if let Err(e) = registry.manager.unregister(*registration) {
            eprintln!("nudge: cannot unregister a shortcut: {e}");
        }
    }
    cx.global_mut::<Registry>().active.clear();
}

/// Whether macOS refused this shortcut at the last [`sync`].
pub fn failed(hotkey: Hotkey, cx: &App) -> bool {
    cx.try_global::<Registry>()
        .is_some_and(|registry| registry.failed.contains(&hotkey))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(keys: &str) -> Combo {
        Combo::parse(keys).unwrap()
    }

    #[test]
    fn defaults_become_macos_hotkeys() {
        let area = combo("ctrl-shift-4").hotkey().unwrap();
        assert_eq!(area.key, Code::Digit4);
        assert_eq!(area.mods, Modifiers::CONTROL | Modifiers::SHIFT);
        assert_eq!(combo("ctrl-shift-r").hotkey().unwrap().key, Code::KeyR);
        assert_eq!(combo("cmd-alt-f13").hotkey().unwrap().key, Code::F13);
        assert_eq!(combo("ctrl-space").hotkey().unwrap().key, Code::Space);
        assert_eq!(combo("alt-[").hotkey().unwrap().key, Code::BracketLeft);
    }

    #[test]
    fn keys_beyond_the_supported_set_are_rejected() {
        assert!(combo("ctrl-left").hotkey().is_none());
        assert!(combo("cmd-f21").hotkey().is_none());
        assert!(combo("ctrl-é").hotkey().is_none());
    }

    #[test]
    fn a_shifted_symbol_is_the_same_combo_as_shift_and_its_key() {
        // GPUI reports Ctrl+Shift+4 as ctrl-$ and Ctrl+Shift+R as ctrl-shift-r.
        assert_eq!(combo("ctrl-$"), combo("ctrl-shift-4"));
        assert_eq!(combo("ctrl-$").to_string(), "ctrl-shift-4");
        assert_eq!(combo("ctrl-R"), combo("ctrl-shift-r"));
    }

    #[test]
    fn glyphs_follow_apples_modifier_order() {
        assert_eq!(combo("cmd-shift-alt-ctrl-r").glyphs(), "⌃⌥⇧⌘R");
        assert_eq!(combo("ctrl-$").glyphs(), "⌃⇧4");
        assert_eq!(combo("alt-space").glyphs(), "⌥Space");
        assert_eq!(combo("f5").glyphs(), "F5");
    }

    #[test]
    fn recording_refuses_what_cannot_work() {
        let others = [
            (Hotkey::CaptureArea, combo("ctrl-shift-4")),
            (Hotkey::CaptureScreen, combo("ctrl-shift-3")),
        ];
        let check = |keys: &str| check(&combo(keys), Hotkey::CaptureScreen, &others);
        assert_eq!(check("shift-r"), Err(Refusal::NeedsModifier));
        assert_eq!(check("cmd-#"), Err(Refusal::TakenByMacos));
        assert_eq!(check("cmd-space"), Err(Refusal::TakenByMacos));
        assert_eq!(check("ctrl-$"), Err(Refusal::UsedFor(Hotkey::CaptureArea)));
        assert_eq!(check("ctrl-left"), Err(Refusal::UnusableKey));
        assert_eq!(check("ctrl-shift-3"), Ok(()), "its own keys again");
        assert_eq!(check("f6"), Ok(()), "F-keys need no modifier");
    }
}
