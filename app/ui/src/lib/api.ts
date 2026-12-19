import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { BackendSignal, EditorState, SettingsPayload } from "./types";

const isPreview = import.meta.env.DEV && !("__TAURI_INTERNALS__" in window);

export async function loadEditorState(): Promise<EditorState> {
    if (isPreview) {
        const preview = await import("./preview");
        return preview.loadPreviewState();
    }
    return invoke<EditorState>("editor_state");
}

export async function saveSettings(
    settings: SettingsPayload,
): Promise<EditorState> {
    if (isPreview) {
        const preview = await import("./preview");
        return preview.savePreviewSettings(settings);
    }
    return invoke<EditorState>("save_settings", { settings });
}

export async function subscribeBackendStatus(
    handler: (signal: BackendSignal) => void,
): Promise<UnlistenFn> {
    if (isPreview) {
        const preview = await import("./preview");
        return preview.subscribePreviewStatus(handler);
    }
    return listen<BackendSignal>("backend-status", (event) => {
        handler(event.payload);
    });
}

export async function clearBackendError(): Promise<void> {
    if (isPreview) {
        return;
    }
    await invoke("clear_backend_error");
}

export async function copyDiagnostics(): Promise<void> {
    if (isPreview) {
        return;
    }
    await invoke("copy_diagnostics");
}

export async function quitApp(): Promise<void> {
    if (isPreview) {
        return;
    }
    await invoke("quit_app");
}
