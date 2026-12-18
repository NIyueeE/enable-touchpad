export type BindingSlot = "leftClickKey" | "middleClickKey" | "rightClickKey";
export type LanguagePreference = "auto" | "zh" | "en";
export type UiLanguage = "zh" | "en";

export interface SettingsPayload {
    holdDelayMs: number;
    leftClickKey: string;
    middleClickKey: string;
    rightClickKey: string;
    language: LanguagePreference;
}

export interface SettingsDraft {
    holdDelayMs: string;
    leftClickKey: string;
    middleClickKey: string;
    rightClickKey: string;
    language: LanguagePreference;
}

export interface Limits {
    minHoldDelayMs: number;
    maxHoldDelayMs: number;
}

export interface Status {
    featureEnabled: boolean;
    touchpadAvailable: boolean;
    layerActive: boolean;
}

export interface BackendSignal {
    featureEnabled: boolean;
    touchpadAvailable: boolean;
    layerActive: boolean;
    error: string | null;
}

export interface EditorState {
    settings: SettingsPayload;
    limits: Limits;
    supportedKeys: string[];
    status: Status;
    error: string | null;
    logPath: string | null;
    systemLanguage: UiLanguage;
}

export interface FormMessage {
    kind: "success" | "error";
    text: string;
}
