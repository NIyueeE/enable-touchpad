import { describe, expect, it } from "vitest";

import { messagesFor } from "./i18n";
import { statusHintFor, statusKindFor, statusLabelFor } from "./status";
import type { Status } from "./types";

const en = messagesFor("en");
const zh = messagesFor("zh");

const enabled: Status = {
    featureEnabled: true,
    touchpadAvailable: true,
    layerActive: false,
};

describe("settings status text", () => {
    it("distinguishes enabled idle and the held mouse layer", () => {
        expect(statusLabelFor(enabled, en)).toBe("Active");
        expect(statusLabelFor({ ...enabled, layerActive: true }, en)).toBe(
            "Layer active",
        );
        expect(statusLabelFor(enabled, zh)).toBe("已启用");
        expect(statusLabelFor({ ...enabled, layerActive: true }, zh)).toBe(
            "鼠标层已激活",
        );
        expect(statusKindFor(enabled)).toBe("active");
        expect(statusKindFor({ ...enabled, layerActive: true })).toBe("active");
    });

    it("reports paused and unavailable states", () => {
        expect(statusLabelFor({ ...enabled, featureEnabled: false }, en)).toBe(
            "Paused",
        );
        expect(statusLabelFor({ ...enabled, featureEnabled: false }, zh)).toBe(
            "已暂停",
        );
        expect(statusKindFor({ ...enabled, featureEnabled: false })).toBe(
            "paused",
        );
        expect(
            statusLabelFor(
                {
                    ...enabled,
                    touchpadAvailable: false,
                    layerActive: true,
                },
                en,
            ),
        ).toBe("Unavailable");
        expect(statusKindFor({ ...enabled, touchpadAvailable: false })).toBe(
            "unavailable",
        );
    });

    it("only shows paused or unavailable guidance in the message row", () => {
        expect(statusHintFor(enabled, en)).toBe("");
        expect(statusHintFor(enabled, zh)).toBe("");
        expect(
            statusHintFor({ ...enabled, featureEnabled: false }, en),
        ).toContain("Paused in the tray");
        expect(
            statusHintFor({ ...enabled, touchpadAvailable: false }, en),
        ).toContain("Check the log file");
        expect(
            statusHintFor({ ...enabled, touchpadAvailable: false }, zh),
        ).toContain("查看日志");
    });
});
