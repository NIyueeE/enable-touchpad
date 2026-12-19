import type { BindingSlot, LanguagePreference, UiLanguage } from "./types";

export interface Messages {
    htmlLang: string;
    opening: string;
    fatalTitle: string;
    fatalLead: string;
    quit: string;
    fatalFooter: string;
    tagline: string;
    backendError: string;
    dismissBackendError: string;
    holdDelay: string;
    delayDescription: string;
    delayInputLabel: string;
    decreaseDelayAria: (step: number) => string;
    increaseDelayAria: (step: number) => string;
    mouseLayer: string;
    bindingsCount: (count: number) => string;
    mouseDescriptionBefore: string;
    mouseDescriptionAfter: string;
    bindingLabels: Record<BindingSlot, string>;
    bindingAria: (label: string, detail: string) => string;
    pressKey: string;
    pressKeyAria: string;
    captureCapsLock: string;
    captureUnsupported: string;
    duplicateBinding: (label: string, key: string) => string;
    mouseHintBefore: string;
    mouseHintAfter: string;
    keyLabels: Record<string, string>;
    numpadDigit: (digit: string) => string;
    delayErrorEmpty: string;
    delayErrorWhole: string;
    delayErrorRange: (min: number, max: number) => string;
    saved: string;
    saving: string;
    saveChanges: string;
    revert: string;
    copyDiagnostics: string;
    diagnosticsCopied: string;
    unexpectedError: string;
    statusEnabled: string;
    statusPaused: string;
    statusUnavailable: string;
    statusLayerActive: string;
    hintPaused: string;
    hintUnavailable: string;
    languageLabel: string;
    languageAuto: string;
    languageEnglish: string;
    languageChinese: string;
}

const EN: Messages = {
    htmlLang: "en",
    opening: "Opening settings…",
    fatalTitle: "The backend didn’t start.",
    fatalLead:
        "The tray menu is still available, but settings can’t be read until the backend starts.",
    quit: "Quit",
    fatalFooter: "You can also quit from the tray menu.",
    tagline: "Touchpad, on hold.",
    backendError: "Backend error",
    dismissBackendError: "Dismiss backend error",
    holdDelay: "Hold delay",
    delayDescription:
        "How long CapsLock has to be down before the mouse layer opens. A quicker tap still toggles Caps Lock.",
    delayInputLabel: "Hold delay in milliseconds",
    decreaseDelayAria: (step) =>
        `Decrease hold delay by ${step.toString()} milliseconds`,
    increaseDelayAria: (step) =>
        `Increase hold delay by ${step.toString()} milliseconds`,
    mouseLayer: "Mouse layer",
    bindingsCount: (count) => `${count.toString()} bindings`,
    mouseDescriptionBefore: "While you hold ",
    mouseDescriptionAfter: ", these keys act as mouse buttons.",
    bindingLabels: {
        leftClickKey: "Left click",
        middleClickKey: "Middle click",
        rightClickKey: "Right click",
    },
    bindingAria: (label, detail) => `${label} binding: ${detail}`,
    pressKey: "Press a key…",
    pressKeyAria: "press a key",
    captureCapsLock: "CapsLock is the hold key. Pick another key.",
    captureUnsupported: "That key is not available for a mouse button.",
    duplicateBinding: (label, key) => `${label} already uses ${key}.`,
    mouseHintBefore: "Click a binding, then press a new key. ",
    mouseHintAfter: " cancels.",
    keyLabels: {
        Backquote: "`",
        Minus: "−",
        Equal: "=",
        BracketLeft: "[",
        BracketRight: "]",
        Backslash: "\\",
        Semicolon: ";",
        Quote: "'",
        Comma: ",",
        Period: ".",
        Slash: "/",
        IntlBackslash: "\\",
        Space: "Space",
        Tab: "Tab",
        Enter: "Enter",
        Backspace: "Backspace",
        Delete: "Delete",
        Insert: "Insert",
        Home: "Home",
        End: "End",
        PageUp: "Page Up",
        PageDown: "Page Down",
        ShiftLeft: "Left Shift",
        ShiftRight: "Right Shift",
        ControlLeft: "Left Ctrl",
        ControlRight: "Right Ctrl",
        AltLeft: "Left Alt",
        AltRight: "Right Alt",
        MetaLeft: "Left Win",
        MetaRight: "Right Win",
        ContextMenu: "Menu",
        NumpadAdd: "Num +",
        NumpadSubtract: "Num −",
        NumpadMultiply: "Num ×",
        NumpadDivide: "Num ÷",
        NumpadDecimal: "Num .",
        NumpadEnter: "Num Enter",
        NumLock: "Num Lock",
        ScrollLock: "Scroll Lock",
        Pause: "Pause",
    },
    numpadDigit: (digit) => `Num ${digit}`,
    delayErrorEmpty: "Enter a delay in milliseconds.",
    delayErrorWhole: "Use a whole number of milliseconds.",
    delayErrorRange: (min, max) =>
        `Use a value from ${min.toString()} to ${max.toString()} ms.`,
    saved: "Saved and applied.",
    saving: "Saving…",
    saveChanges: "Save changes",
    revert: "Revert",
    copyDiagnostics: "Copy diagnostics",
    diagnosticsCopied: "Diagnostics copied to the clipboard.",
    unexpectedError: "Unexpected error.",
    statusEnabled: "Active",
    statusPaused: "Paused",
    statusUnavailable: "Unavailable",
    statusLayerActive: "Layer active",
    hintPaused: "Paused in the tray. Enable it there to use the mouse layer.",
    hintUnavailable:
        "Touchpad control is unavailable. Check the log file for details.",
    languageLabel: "Interface language",
    languageAuto: "System",
    languageEnglish: "English",
    languageChinese: "中文",
};

const ZH: Messages = {
    htmlLang: "zh-CN",
    opening: "正在打开设置…",
    fatalTitle: "后端未启动。",
    fatalLead: "托盘菜单仍然可用，但后端启动前无法读取设置。",
    quit: "退出",
    fatalFooter: "也可以从托盘菜单退出。",
    tagline: "触摸板，按住启用。",
    backendError: "后端错误",
    dismissBackendError: "关闭后端错误提示",
    holdDelay: "按住时延",
    delayDescription:
        "CapsLock 按住多久后打开鼠标层；更快地点按仍会切换 Caps Lock。",
    delayInputLabel: "按住时延（毫秒）",
    decreaseDelayAria: (step) => `将按住时延减少 ${step.toString()} 毫秒`,
    increaseDelayAria: (step) => `将按住时延增加 ${step.toString()} 毫秒`,
    mouseLayer: "鼠标层",
    bindingsCount: (count) => `${count.toString()} 个绑定`,
    mouseDescriptionBefore: "按住 ",
    mouseDescriptionAfter: " 时，这些键充当鼠标按键。",
    bindingLabels: {
        leftClickKey: "左键",
        middleClickKey: "中键",
        rightClickKey: "右键",
    },
    bindingAria: (label, detail) => `${label}绑定：${detail}`,
    pressKey: "请按键…",
    pressKeyAria: "请按键",
    captureCapsLock: "CapsLock 是按住键，请换一个键。",
    captureUnsupported: "该键不能用作鼠标按键。",
    duplicateBinding: (label, key) => `${label}已使用 ${key}。`,
    mouseHintBefore: "点击绑定后按下新键。按 ",
    mouseHintAfter: " 取消。",
    keyLabels: {
        Backquote: "`",
        Minus: "−",
        Equal: "=",
        BracketLeft: "[",
        BracketRight: "]",
        Backslash: "\\",
        Semicolon: ";",
        Quote: "'",
        Comma: ",",
        Period: ".",
        Slash: "/",
        IntlBackslash: "\\",
        Space: "空格",
        Tab: "Tab",
        Enter: "回车",
        Backspace: "退格",
        Delete: "Delete",
        Insert: "Insert",
        Home: "Home",
        End: "End",
        PageUp: "上一页",
        PageDown: "下一页",
        ShiftLeft: "左 Shift",
        ShiftRight: "右 Shift",
        ControlLeft: "左 Ctrl",
        ControlRight: "右 Ctrl",
        AltLeft: "左 Alt",
        AltRight: "右 Alt",
        MetaLeft: "左 Win",
        MetaRight: "右 Win",
        ContextMenu: "菜单键",
        NumpadAdd: "小键盘 +",
        NumpadSubtract: "小键盘 −",
        NumpadMultiply: "小键盘 ×",
        NumpadDivide: "小键盘 ÷",
        NumpadDecimal: "小键盘 .",
        NumpadEnter: "小键盘 Enter",
        NumLock: "Num Lock",
        ScrollLock: "Scroll Lock",
        Pause: "Pause",
    },
    numpadDigit: (digit) => `小键盘 ${digit}`,
    delayErrorEmpty: "请输入时延（毫秒）。",
    delayErrorWhole: "请输入整数毫秒值。",
    delayErrorRange: (min, max) =>
        `请输入 ${min.toString()} 到 ${max.toString()} ms 之间的值。`,
    saved: "已保存并应用。",
    saving: "正在保存…",
    saveChanges: "保存更改",
    revert: "还原",
    copyDiagnostics: "复制诊断信息",
    diagnosticsCopied: "诊断信息已复制到剪贴板。",
    unexpectedError: "发生未知错误。",
    statusEnabled: "已启用",
    statusPaused: "已暂停",
    statusUnavailable: "不可用",
    statusLayerActive: "鼠标层已激活",
    hintPaused: "已在托盘中暂停。请在托盘启用后使用鼠标层。",
    hintUnavailable: "触摸板控制不可用。请查看日志了解详情。",
    languageLabel: "界面语言",
    languageAuto: "跟随系统",
    languageEnglish: "English",
    languageChinese: "中文",
};

const CATALOGS: Record<UiLanguage, Messages> = {
    en: EN,
    zh: ZH,
};

export function messagesFor(language: UiLanguage): Messages {
    return CATALOGS[language];
}

export function resolveLanguage(
    preference: LanguagePreference,
    system: UiLanguage,
): UiLanguage {
    if (preference === "auto") {
        return system;
    }
    return preference;
}

export function detectBrowserLanguage(): UiLanguage {
    if (typeof navigator === "undefined") {
        return "en";
    }
    const primary = navigator.languages[0] ?? navigator.language;
    return primary.toLowerCase().startsWith("zh") ? "zh" : "en";
}
