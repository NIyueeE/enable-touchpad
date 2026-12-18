import { describe, expect, it } from "vitest";

import {
    draftFromSettings,
    findDuplicateSlot,
    hasDuplicateBinding,
    isDraftDirty,
    parseDelay,
    settingsFromDraft,
} from "./settings";
import type { SettingsPayload } from "./types";

const saved: SettingsPayload = {
    holdDelayMs: 200,
    leftClickKey: "KeyQ",
    middleClickKey: "KeyW",
    rightClickKey: "KeyE",
    language: "auto",
};

describe("parseDelay", () => {
    it("accepts both bounds and a value in between", () => {
        expect(parseDelay("50", 50, 1000)).toEqual({ value: 50, error: null });
        expect(parseDelay("200", 50, 1000)).toEqual({
            value: 200,
            error: null,
        });
        expect(parseDelay("1000", 50, 1000)).toEqual({
            value: 1000,
            error: null,
        });
    });

    it("rejects empty, fractional, and out-of-range input", () => {
        expect(parseDelay("", 50, 1000).value).toBeNull();
        expect(parseDelay("200.5", 50, 1000).value).toBeNull();
        expect(parseDelay("49", 50, 1000).value).toBeNull();
        expect(parseDelay("1001", 50, 1000).value).toBeNull();
    });

    it("returns stable error codes for the UI catalog", () => {
        expect(parseDelay("", 50, 1000).error).toBe("empty");
        expect(parseDelay("200.5", 50, 1000).error).toBe("notWhole");
        expect(parseDelay("1001", 50, 1000).error).toBe("outOfRange");
    });
});

describe("draft state", () => {
    it("round-trips the saved settings", () => {
        expect(draftFromSettings(saved)).toEqual({
            holdDelayMs: "200",
            leftClickKey: "KeyQ",
            middleClickKey: "KeyW",
            rightClickKey: "KeyE",
            language: "auto",
        });
        expect(settingsFromDraft(draftFromSettings(saved), 200)).toEqual(saved);
    });

    it("detects changes by parsed delay, not by leading zeros", () => {
        const draft = draftFromSettings(saved);
        expect(isDraftDirty(draft, saved, 200)).toBe(false);
        expect(
            isDraftDirty({ ...draft, holdDelayMs: "0200" }, saved, 200),
        ).toBe(false);
        expect(
            isDraftDirty({ ...draft, leftClickKey: "KeyA" }, saved, 200),
        ).toBe(true);
        expect(isDraftDirty({ ...draft, language: "zh" }, saved, 200)).toBe(
            true,
        );
    });

    it("finds bindings already used by a different mouse button", () => {
        const draft = draftFromSettings(saved);
        expect(findDuplicateSlot(draft, "leftClickKey", "KeyW")).toBe(
            "middleClickKey",
        );
        expect(findDuplicateSlot(draft, "leftClickKey", "KeyA")).toBeNull();
        expect(hasDuplicateBinding({ ...draft, rightClickKey: "KeyQ" })).toBe(
            true,
        );
        expect(hasDuplicateBinding(draft)).toBe(false);
    });
});
