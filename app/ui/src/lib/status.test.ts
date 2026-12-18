import { describe, expect, it } from "vitest";

import { footerNoteFor, statusKindFor, statusLabelFor } from "./status";
import type { Status } from "./types";

const enabled: Status = {
    featureEnabled: true,
    touchpadAvailable: true,
    layerActive: false,
};

describe("settings status text", () => {
    it("distinguishes enabled idle and the held mouse layer", () => {
        expect(statusLabelFor(enabled)).toBe("Active");
        expect(statusLabelFor({ ...enabled, layerActive: true })).toBe(
            "Layer active",
        );
        expect(statusKindFor(enabled)).toBe("active");
        expect(statusKindFor({ ...enabled, layerActive: true })).toBe("active");
    });

    it("reports paused and unavailable states", () => {
        expect(statusLabelFor({ ...enabled, featureEnabled: false })).toBe(
            "Paused",
        );
        expect(statusKindFor({ ...enabled, featureEnabled: false })).toBe(
            "paused",
        );
        expect(
            statusLabelFor({
                ...enabled,
                touchpadAvailable: false,
                layerActive: true,
            }),
        ).toBe("Unavailable");
        expect(statusKindFor({ ...enabled, touchpadAvailable: false })).toBe(
            "unavailable",
        );
    });

    it("keeps guidance in the footer rather than adding a notice", () => {
        expect(footerNoteFor(enabled)).toContain("keeps enable-touchpad");
        expect(footerNoteFor({ ...enabled, featureEnabled: false })).toContain(
            "Paused in the tray",
        );
        expect(
            footerNoteFor({ ...enabled, touchpadAvailable: false }),
        ).toContain("Check the log file");
    });
});
