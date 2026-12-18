import { describe, expect, it } from "vitest";

import { keyLabel } from "./keys";

describe("keyLabel", () => {
    it("turns W3C letter and digit codes into keycap labels", () => {
        expect(keyLabel("KeyQ")).toBe("Q");
        expect(keyLabel("Digit7")).toBe("7");
        expect(keyLabel("F24")).toBe("F24");
    });

    it("labels arrows, modifiers, and numpad keys", () => {
        expect(keyLabel("ArrowUp")).toBe("↑");
        expect(keyLabel("ControlLeft")).toBe("Left Ctrl");
        expect(keyLabel("NumpadEnter")).toBe("Num Enter");
        expect(keyLabel("NumpadMultiply")).toBe("Num ×");
    });

    it("falls back to the raw code for an unknown key", () => {
        expect(keyLabel("MediaPlayPause")).toBe("MediaPlayPause");
    });
});
