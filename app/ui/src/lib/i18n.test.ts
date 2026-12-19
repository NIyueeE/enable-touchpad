import { describe, expect, it } from "vitest";

import { messagesFor, resolveLanguage } from "./i18n";

describe("interface language resolution", () => {
    it("uses the system language for the default preference", () => {
        expect(resolveLanguage("auto", "zh")).toBe("zh");
        expect(resolveLanguage("auto", "en")).toBe("en");
    });

    it("honours an explicit override", () => {
        expect(resolveLanguage("en", "zh")).toBe("en");
        expect(resolveLanguage("zh", "en")).toBe("zh");
    });
});

describe("message catalogs", () => {
    it("provides both languages with matching document language tags", () => {
        expect(messagesFor("en").htmlLang).toBe("en");
        expect(messagesFor("zh").htmlLang).toBe("zh-CN");
        expect(messagesFor("en").saveChanges).toBe("Save changes");
        expect(messagesFor("zh").saveChanges).toBe("保存更改");
    });

    it("localises status, validation and tray-related copy", () => {
        const zh = messagesFor("zh");
        expect(zh.statusEnabled).toBe("已启用");
        expect(zh.statusPaused).toBe("已暂停");
        expect(zh.statusLayerActive).toBe("鼠标层已激活");
        expect(zh.delayErrorRange(50, 1000)).toContain("50");
        expect(zh.delayErrorRange(50, 1000)).toContain("1000");
        expect(zh.bindingLabels.leftClickKey).toBe("左键");
        expect(zh.copyDiagnostics).toBe("复制诊断信息");
        expect(messagesFor("en").copyDiagnostics).toBe("Copy diagnostics");
        expect(messagesFor("en").statusLayerActive).toBe("Layer active");
    });
});
