//! Bindable key names and their Windows virtual-key codes.

/// Physical key that owns the tap/hold gesture and the touchpad layer.
pub const HOLD_KEY: &str = "CapsLock";

/// Canonical W3C `KeyboardEvent.code` names accepted by kanata.
///
/// Every entry was cross-checked against kanata v1.13.0's `str_to_oscode`
/// name table and its Windows scancode conversion. `CapsLock` (the fixed
/// hold key) and `Escape` are deliberately absent, as are media/browser keys
/// whose web code names differ from kanata's.
pub const SUPPORTED_CODES: &[&str] = &[
    "KeyA",
    "KeyB",
    "KeyC",
    "KeyD",
    "KeyE",
    "KeyF",
    "KeyG",
    "KeyH",
    "KeyI",
    "KeyJ",
    "KeyK",
    "KeyL",
    "KeyM",
    "KeyN",
    "KeyO",
    "KeyP",
    "KeyQ",
    "KeyR",
    "KeyS",
    "KeyT",
    "KeyU",
    "KeyV",
    "KeyW",
    "KeyX",
    "KeyY",
    "KeyZ",
    "Digit0",
    "Digit1",
    "Digit2",
    "Digit3",
    "Digit4",
    "Digit5",
    "Digit6",
    "Digit7",
    "Digit8",
    "Digit9",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "F13",
    "F14",
    "F15",
    "F16",
    "F17",
    "F18",
    "F19",
    "F20",
    "F21",
    "F22",
    "F23",
    "F24",
    "Backquote",
    "Minus",
    "Equal",
    "BracketLeft",
    "BracketRight",
    "Semicolon",
    "Quote",
    "Backslash",
    "Comma",
    "Period",
    "Slash",
    "IntlBackslash",
    "Space",
    "Tab",
    "Enter",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "ShiftLeft",
    "ShiftRight",
    "ControlLeft",
    "ControlRight",
    "AltLeft",
    "AltRight",
    "MetaLeft",
    "MetaRight",
    "ContextMenu",
    "Numpad0",
    "Numpad1",
    "Numpad2",
    "Numpad3",
    "Numpad4",
    "Numpad5",
    "Numpad6",
    "Numpad7",
    "Numpad8",
    "Numpad9",
    "NumpadAdd",
    "NumpadSubtract",
    "NumpadMultiply",
    "NumpadDivide",
    "NumpadDecimal",
    "NumpadEnter",
    "NumLock",
    "ScrollLock",
    "Pause",
];

/// Short kanata key names used by configs written before W3C codes.
const LEGACY_ALIASES: &[(&str, &str)] = &[
    ("lalt", "AltLeft"),
    ("ralt", "AltRight"),
    ("lctl", "ControlLeft"),
    ("rctl", "ControlRight"),
    ("lshift", "ShiftLeft"),
    ("rshift", "ShiftRight"),
    ("lmeta", "MetaLeft"),
    ("rmeta", "MetaRight"),
    ("spc", "Space"),
    ("tab", "Tab"),
    ("enter", "Enter"),
    ("bspc", "Backspace"),
    ("del", "Delete"),
    ("ins", "Insert"),
    ("home", "Home"),
    ("end", "End"),
    ("pgup", "PageUp"),
    ("pgdn", "PageDown"),
    ("up", "ArrowUp"),
    ("down", "ArrowDown"),
    ("left", "ArrowLeft"),
    ("right", "ArrowRight"),
    ("grave", "Backquote"),
    ("min", "Minus"),
    ("eql", "Equal"),
    ("lbrc", "BracketLeft"),
    ("rbrc", "BracketRight"),
    ("scln", "Semicolon"),
    ("apo", "Quote"),
    ("bksl", "Backslash"),
    ("comm", "Comma"),
    ("dot", "Period"),
    ("slash", "Slash"),
    ("nlck", "NumLock"),
    ("scrlck", "ScrollLock"),
    ("pause", "Pause"),
];

/// Canonical names for single-letter aliases (`a` → `KeyA`).
const LETTER_CODES: [&str; 26] = [
    "KeyA", "KeyB", "KeyC", "KeyD", "KeyE", "KeyF", "KeyG", "KeyH", "KeyI", "KeyJ", "KeyK", "KeyL",
    "KeyM", "KeyN", "KeyO", "KeyP", "KeyQ", "KeyR", "KeyS", "KeyT", "KeyU", "KeyV", "KeyW", "KeyX",
    "KeyY", "KeyZ",
];

/// Canonical names for digit aliases (`0` → `Digit0`).
const DIGIT_CODES: [&str; 10] = [
    "Digit0", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8",
    "Digit9",
];

/// Resolve a canonical code or a legacy alias to a canonical code.
#[must_use]
pub fn canonical_code(value: &str) -> Option<&'static str> {
    if let Some(code) = SUPPORTED_CODES.iter().find(|code| **code == value) {
        return Some(code);
    }
    if let Some(code) = legacy_alias(value) {
        return Some(code);
    }
    None
}

/// Resolve a legacy short name to its canonical W3C code.
fn legacy_alias(value: &str) -> Option<&'static str> {
    if let [byte] = value.as_bytes() {
        if byte.is_ascii_lowercase() {
            return LETTER_CODES.get(usize::from(byte - b'a')).copied();
        }
        if byte.is_ascii_digit() {
            return DIGIT_CODES.get(usize::from(byte - b'0')).copied();
        }
    }
    LEGACY_ALIASES
        .iter()
        .find(|(alias, _)| *alias == value)
        .map(|(_, code)| *code)
}

/// Whether a key name may be bound to one of the mouse actions.
///
/// Both canonical W3C codes and the legacy short names from older configs are
/// accepted.
#[must_use]
pub fn is_bindable(value: &str) -> bool {
    canonical_code(value).is_some()
}

/// Map a bindable key name to its Windows virtual-key code.
///
/// Validation maps every bindable key to the Windows virtual-key code the
/// generated configuration will use. Unknown or reserved names return `None`.
#[must_use]
pub fn code_to_vk(value: &str) -> Option<u16> {
    let code = canonical_code(value)?;
    if let Some(vk) = alphanumeric_vk(code) {
        return Some(vk);
    }
    match code {
        "Backquote" => Some(0xC0),
        "Minus" => Some(0xBD),
        "Equal" => Some(0xBB),
        "BracketLeft" => Some(0xDB),
        "BracketRight" => Some(0xDD),
        "Semicolon" => Some(0xBA),
        "Quote" => Some(0xDE),
        "Backslash" => Some(0xDC),
        "Comma" => Some(0xBC),
        "Period" => Some(0xBE),
        "Slash" => Some(0xBF),
        "IntlBackslash" => Some(0xE2),
        "Space" => Some(0x20),
        "Tab" => Some(0x09),
        "Enter" | "NumpadEnter" => Some(0x0D),
        "Backspace" => Some(0x08),
        "Delete" => Some(0x2E),
        "Insert" => Some(0x2D),
        "Home" => Some(0x24),
        "End" => Some(0x23),
        "PageUp" => Some(0x21),
        "PageDown" => Some(0x22),
        "ArrowUp" => Some(0x26),
        "ArrowDown" => Some(0x28),
        "ArrowLeft" => Some(0x25),
        "ArrowRight" => Some(0x27),
        "ShiftLeft" => Some(0xA0),
        "ShiftRight" => Some(0xA1),
        "ControlLeft" => Some(0xA2),
        "ControlRight" => Some(0xA3),
        "AltLeft" => Some(0xA4),
        "AltRight" => Some(0xA5),
        "MetaLeft" => Some(0x5B),
        "MetaRight" => Some(0x5C),
        "ContextMenu" => Some(0x5D),
        "Numpad0" => Some(0x60),
        "Numpad1" => Some(0x61),
        "Numpad2" => Some(0x62),
        "Numpad3" => Some(0x63),
        "Numpad4" => Some(0x64),
        "Numpad5" => Some(0x65),
        "Numpad6" => Some(0x66),
        "Numpad7" => Some(0x67),
        "Numpad8" => Some(0x68),
        "Numpad9" => Some(0x69),
        "NumpadAdd" => Some(0x6B),
        "NumpadSubtract" => Some(0x6D),
        "NumpadMultiply" => Some(0x6A),
        "NumpadDivide" => Some(0x6F),
        "NumpadDecimal" => Some(0x6E),
        "NumLock" => Some(0x90),
        "ScrollLock" => Some(0x91),
        "Pause" => Some(0x13),
        _ => None,
    }
}

/// Virtual-key code for the regular `KeyA`–`KeyZ`, `Digit0`–`Digit9` and
/// `F1`–`F24` families.
fn alphanumeric_vk(code: &str) -> Option<u16> {
    if let Some(rest) = code.strip_prefix("Key")
        && let [letter] = rest.as_bytes()
        && letter.is_ascii_uppercase()
    {
        return Some(u16::from(*letter - b'A') + 0x41);
    }
    if let Some(rest) = code.strip_prefix("Digit")
        && let [digit] = rest.as_bytes()
        && digit.is_ascii_digit()
    {
        return Some(u16::from(*digit - b'0') + 0x30);
    }
    if let Some(rest) = code.strip_prefix('F')
        && let Ok(number) = rest.parse::<u8>()
        && (1..=24).contains(&number)
    {
        return Some(0x70 + u16::from(number - 1));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{HOLD_KEY, SUPPORTED_CODES, code_to_vk, is_bindable};

    #[test]
    fn every_supported_code_maps_to_a_vk() {
        for code in SUPPORTED_CODES {
            assert!(code_to_vk(code).is_some(), "missing VK for {code}");
            assert!(is_bindable(code), "code not bindable: {code}");
        }
    }

    #[test]
    fn legacy_aliases_still_resolve() {
        assert_eq!(code_to_vk("q"), code_to_vk("KeyQ"));
        assert_eq!(code_to_vk("lalt"), code_to_vk("AltLeft"));
        assert_eq!(code_to_vk("7"), code_to_vk("Digit7"));
        assert!(is_bindable("q"));
        assert!(is_bindable("lalt"));
    }

    #[test]
    fn reserved_keys_are_not_bindable() {
        assert!(!is_bindable(HOLD_KEY));
        assert!(!is_bindable("Escape"));
        assert!(!is_bindable("PrintScreen"));
        assert!(is_bindable("KeyQ"));
        assert!(is_bindable("NumpadEnter"));
        assert!(is_bindable("F24"));
    }

    #[test]
    fn numpad_and_lock_keys_have_vks() {
        assert_eq!(code_to_vk("Numpad0"), Some(0x60));
        assert_eq!(code_to_vk("NumpadEnter"), Some(0x0D));
        assert_eq!(code_to_vk("NumLock"), Some(0x90));
        assert_eq!(code_to_vk("Pause"), Some(0x13));
    }
}
