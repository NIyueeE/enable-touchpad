import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { BackendSignal, EditorState, SettingsPayload } from "./types";

const isPreview = import.meta.env.DEV && !("__TAURI_INTERNALS__" in window);

export interface WebviewKeyEvent {
    code: string;
    down: boolean;
    repeat: boolean;
}

/** Whether the focused settings page can forward keys to the native backend. */
export function nativeInputBridgeAvailable(): boolean {
    return !isPreview;
}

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

/**
 * Forward a focused-page key event to the WebView2 fallback. Best effort:
 * the global hook path still governs input outside this window.
 */
export function reportWebviewKey(key: WebviewKeyEvent): void {
    if (isPreview) {
        return;
    }
    void invoke("webview_key", { key }).catch(() => {
        // The backend may be shutting down; no page-level recovery is useful.
    });
}
