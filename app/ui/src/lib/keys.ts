import type { Messages } from "./i18n";

const ARROW_LABELS = new Map<string, string>([
    ["ArrowUp", "↑"],
    ["ArrowDown", "↓"],
    ["ArrowLeft", "←"],
    ["ArrowRight", "→"],
]);

export function keyLabel(code: string, messages: Messages): string {
    if (code.length === 4 && code.startsWith("Key")) {
        return code.slice(3);
    }
    if (code.length === 6 && code.startsWith("Digit")) {
        return code.slice(5);
    }
    if (code.length === 7 && /^Numpad[0-9]$/.test(code)) {
        return messages.numpadDigit(code.slice(6));
    }
    if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) {
        return code;
    }
    return ARROW_LABELS.get(code) ?? messages.keyLabels[code] ?? code;
}
