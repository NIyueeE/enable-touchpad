import { describe, expect, it } from "vitest";

import { messagesFor } from "./i18n";
import { keyLabel } from "./keys";

const en = messagesFor("en");
const zh = messagesFor("zh");

describe("keyLabel", () => {
    it("turns W3C letter and digit codes into keycap labels", () => {
        expect(keyLabel("KeyQ", en)).toBe("Q");
        expect(keyLabel("Digit7", en)).toBe("7");
        expect(keyLabel("F24", en)).toBe("F24");
        expect(keyLabel("Numpad0", en)).toBe("Num 0");
    });

    it("labels arrows, modifiers, and numpad keys in both languages", () => {
        expect(keyLabel("ArrowUp", en)).toBe("↑");
        expect(keyLabel("ControlLeft", en)).toBe("Left Ctrl");
        expect(keyLabel("NumpadEnter", en)).toBe("Num Enter");
        expect(keyLabel("NumpadMultiply", en)).toBe("Num ×");
        expect(keyLabel("ControlLeft", zh)).toBe("左 Ctrl");
        expect(keyLabel("Space", zh)).toBe("空格");
        expect(keyLabel("PageUp", zh)).toBe("上一页");
        expect(keyLabel("NumpadEnter", zh)).toBe("小键盘 Enter");
        expect(keyLabel("Numpad7", zh)).toBe("小键盘 7");
    });

    it("falls back to the raw code for an unknown key", () => {
        expect(keyLabel("MediaPlayPause", en)).toBe("MediaPlayPause");
    });
});
