import { detectBrowserLanguage } from "./i18n";
import type { BackendSignal, EditorState, SettingsPayload } from "./types";

const SUPPORTED_KEYS = [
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
    "Digit1",
    "Digit2",
    "Digit3",
    "F1",
    "F2",
    "F3",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "ShiftLeft",
    "ShiftRight",
    "ControlLeft",
    "AltLeft",
    "Space",
    "Tab",
];

const params = new URLSearchParams(window.location.search);
const previewMode = params.get("preview");
const requestedLanguage = params.get("lang");
const systemLanguage =
    requestedLanguage === "zh" || requestedLanguage === "en"
        ? requestedLanguage
        : detectBrowserLanguage();

let state: EditorState = {
    settings: {
        holdDelayMs: 200,
        leftClickKey: "KeyQ",
        middleClickKey: "KeyW",
        rightClickKey: "KeyE",
        language: "auto",
    },
    limits: {
        minHoldDelayMs: 50,
        maxHoldDelayMs: 1000,
    },
    supportedKeys: SUPPORTED_KEYS,
    status: {
        featureEnabled: true,
        touchpadAvailable: true,
        layerActive: false,
    },
    error: null,
    logPath: "%APPDATA%\\enable-touchpad\\enable-touchpad.log",
    systemLanguage,
};

if (previewMode === "paused") {
    state = { ...state, status: { ...state.status, featureEnabled: false } };
} else if (previewMode === "unavailable") {
    state = { ...state, status: { ...state.status, touchpadAvailable: false } };
} else if (previewMode === "layer") {
    state = { ...state, status: { ...state.status, layerActive: true } };
}

export function loadPreviewState(): Promise<EditorState> {
    if (previewMode === "fatal") {
        return Promise.reject(
            new Error(
                "The preview backend could not start.\n\nLog file: %APPDATA%\\enable-touchpad\\enable-touchpad.log",
            ),
        );
    }
    if (previewMode === "error") {
        state = {
            ...state,
            error: "Could not change the enable switch: preview failure.",
        };
    }
    return Promise.resolve(state);
}

export function savePreviewSettings(
    settings: SettingsPayload,
): Promise<EditorState> {
    state = { ...state, settings, error: null };
    return Promise.resolve(state);
}

export function subscribePreviewStatus(
    handler: (signal: BackendSignal) => void,
): () => void {
    const listener = (event: Event): void => {
        handler((event as CustomEvent<BackendSignal>).detail);
    };
    window.addEventListener("enable-touchpad-preview-status", listener);
    return () => {
        window.removeEventListener("enable-touchpad-preview-status", listener);
    };
}
