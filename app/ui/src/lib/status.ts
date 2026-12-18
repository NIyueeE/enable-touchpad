import type { Messages } from "./i18n";
import type { Status } from "./types";

export type StatusKind = "active" | "paused" | "unavailable";

export function statusKindFor(value: Status): StatusKind {
    if (!value.featureEnabled) {
        return "paused";
    }
    if (!value.touchpadAvailable) {
        return "unavailable";
    }
    return "active";
}

export function statusLabelFor(value: Status, messages: Messages): string {
    if (!value.featureEnabled) {
        return messages.statusPaused;
    }
    if (!value.touchpadAvailable) {
        return messages.statusUnavailable;
    }
    if (value.layerActive) {
        return messages.statusLayerActive;
    }
    return messages.statusEnabled;
}

export function footerNoteFor(value: Status, messages: Messages): string {
    if (!value.featureEnabled) {
        return messages.footerPaused;
    }
    if (!value.touchpadAvailable) {
        return messages.footerUnavailable;
    }
    return messages.footerClosing;
}
