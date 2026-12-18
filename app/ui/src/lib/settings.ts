import { BINDING_SLOTS } from "./bindings";
import type { BindingSlot, SettingsDraft, SettingsPayload } from "./types";

export interface DelayResult {
    value: number | null;
    error: string | null;
}

export function parseDelay(
    text: string,
    min: number,
    max: number,
): DelayResult {
    const trimmed = text.trim();
    if (trimmed.length === 0) {
        return { value: null, error: "Enter a hold delay in milliseconds." };
    }
    if (!/^[0-9]+$/.test(trimmed)) {
        return { value: null, error: "Use a whole number of milliseconds." };
    }
    const value = Number.parseInt(trimmed, 10);
    if (!Number.isSafeInteger(value) || value < min || value > max) {
        return {
            value: null,
            error: `Hold delay must be between ${min.toString()} and ${max.toString()} ms.`,
        };
    }
    return { value, error: null };
}

export function draftFromSettings(settings: SettingsPayload): SettingsDraft {
    return {
        holdDelayMs: String(settings.holdDelayMs),
        leftClickKey: settings.leftClickKey,
        middleClickKey: settings.middleClickKey,
        rightClickKey: settings.rightClickKey,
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
        draft.rightClickKey !== saved.rightClickKey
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
