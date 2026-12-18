const ARROW_LABELS = new Map<string, string>([
    ["ArrowUp", "↑"],
    ["ArrowDown", "↓"],
    ["ArrowLeft", "←"],
    ["ArrowRight", "→"],
]);

const NAMED_LABELS = new Map<string, string>([
    ["Backquote", "`"],
    ["Minus", "−"],
    ["Equal", "="],
    ["BracketLeft", "["],
    ["BracketRight", "]"],
    ["Backslash", "\\"],
    ["Semicolon", ";"],
    ["Quote", "'"],
    ["Comma", ","],
    ["Period", "."],
    ["Slash", "/"],
    ["IntlBackslash", "\\"],
    ["Space", "Space"],
    ["Tab", "Tab"],
    ["Enter", "Enter"],
    ["Backspace", "Backspace"],
    ["Delete", "Delete"],
    ["Insert", "Insert"],
    ["Home", "Home"],
    ["End", "End"],
    ["PageUp", "Page Up"],
    ["PageDown", "Page Down"],
    ["ShiftLeft", "Left Shift"],
    ["ShiftRight", "Right Shift"],
    ["ControlLeft", "Left Ctrl"],
    ["ControlRight", "Right Ctrl"],
    ["AltLeft", "Left Alt"],
    ["AltRight", "Right Alt"],
    ["MetaLeft", "Left Win"],
    ["MetaRight", "Right Win"],
    ["ContextMenu", "Menu"],
    ["NumpadAdd", "Num +"],
    ["NumpadSubtract", "Num −"],
    ["NumpadMultiply", "Num ×"],
    ["NumpadDivide", "Num ÷"],
    ["NumpadDecimal", "Num ."],
    ["NumpadEnter", "Num Enter"],
    ["NumLock", "Num Lock"],
    ["ScrollLock", "Scroll Lock"],
    ["Pause", "Pause"],
]);

export function keyLabel(code: string): string {
    if (code.length === 4 && code.startsWith("Key")) {
        return code.slice(3);
    }
    if (code.length === 6 && code.startsWith("Digit")) {
        return code.slice(5);
    }
    if (code.length === 6 && code.startsWith("Numpad")) {
        return `Num ${code.slice(6)}`;
    }
    if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) {
        return code;
    }
    return ARROW_LABELS.get(code) ?? NAMED_LABELS.get(code) ?? code;
}
