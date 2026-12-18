import { BINDING_SLOTS } from "./bindings";
import type { BindingSlot, SettingsDraft, SettingsPayload } from "./types";

export type DelayError = "empty" | "notWhole" | "outOfRange";

export interface DelayResult {
    value: number | null;
    error: DelayError | null;
}

export function parseDelay(
    text: string,
    min: number,
    max: number,
): DelayResult {
    const trimmed = text.trim();
    if (trimmed.length === 0) {
        return { value: null, error: "empty" };
    }
    if (!/^[0-9]+$/.test(trimmed)) {
        return { value: null, error: "notWhole" };
    }
    const value = Number.parseInt(trimmed, 10);
    if (!Number.isSafeInteger(value) || value < min || value > max) {
        return { value: null, error: "outOfRange" };
    }
    return { value, error: null };
}

export function draftFromSettings(settings: SettingsPayload): SettingsDraft {
    return {
        holdDelayMs: String(settings.holdDelayMs),
        leftClickKey: settings.leftClickKey,
        middleClickKey: settings.middleClickKey,
        rightClickKey: settings.rightClickKey,
        language: settings.language,
    };
}

export function settingsFromDraft(
    draft: SettingsDraft,
    holdDelayMs: number,
): SettingsPayload {
    return {
        holdDelayMs,
        leftClickKey: draft.leftClickKey,
        middleClickKey: draft.middleClickKey,
        rightClickKey: draft.rightClickKey,
        language: draft.language,
    };
}

export function isDraftDirty(
    draft: SettingsDraft,
    saved: SettingsPayload | null,
    holdDelayMs: number | null,
): boolean {
    if (saved === null) {
        return false;
    }
    if (holdDelayMs === null) {
        return true;
    }
    return (
        holdDelayMs !== saved.holdDelayMs ||
        draft.leftClickKey !== saved.leftClickKey ||
        draft.middleClickKey !== saved.middleClickKey ||
        draft.rightClickKey !== saved.rightClickKey ||
        draft.language !== saved.language
    );
}

export function findDuplicateSlot(
    draft: SettingsDraft,
    slot: BindingSlot,
    code: string,
): BindingSlot | null {
    for (const other of BINDING_SLOTS) {
        if (other !== slot && draft[other] === code) {
            return other;
        }
    }
    return null;
}

export function hasDuplicateBinding(draft: SettingsDraft): boolean {
    return (
        draft.leftClickKey === draft.middleClickKey ||
        draft.leftClickKey === draft.rightClickKey ||
        draft.middleClickKey === draft.rightClickKey
    );
}
