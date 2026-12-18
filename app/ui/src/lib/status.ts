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

export function statusLabelFor(value: Status): string {
    if (!value.featureEnabled) {
        return "Paused";
    }
    if (!value.touchpadAvailable) {
        return "Unavailable";
    }
    if (value.layerActive) {
        return "Layer active";
    }
    return "Active";
}

export function footerNoteFor(value: Status): string {
    if (!value.featureEnabled) {
        return "Paused in the tray. Enable it there to use the mouse layer.";
    }
    if (!value.touchpadAvailable) {
        return "Touchpad control is unavailable. Check the log file for details.";
    }
    return "Closing this window keeps enable-touchpad in the tray.";
}
