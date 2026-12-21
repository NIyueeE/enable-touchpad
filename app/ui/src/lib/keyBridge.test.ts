import { describe, expect, it } from "vitest";

import {
    WebviewKeyBridge,
    type ClickBindings,
    type KeyBridgeState,
} from "./keyBridge";

const bindings: ClickBindings = {
    leftClickKey: "KeyQ",
    middleClickKey: "KeyW",
    rightClickKey: "KeyE",
};

const alternateBindings: ClickBindings = {
    leftClickKey: "KeyA",
    middleClickKey: "KeyS",
    rightClickKey: "KeyD",
};

function bridgeState(
    featureEnabled = true,
    layerActive = false,
    current: ClickBindings | null = bindings,
): KeyBridgeState {
    return { featureEnabled, layerActive, bindings: current };
}

function key(code: string, repeat = false) {
    return { code, repeat };
}

describe("WebviewKeyBridge", () => {
    it("forwards CapsLock events and clicks only while gated", () => {
        const bridge = new WebviewKeyBridge();
        expect(bridge.handleKeyDown(key("CapsLock"), bridgeState())).toEqual({
            report: { code: "CapsLock", down: true, repeat: false },
            suppress: false,
        });
        expect(bridge.handleKeyUp(key("CapsLock"), bridgeState())).toEqual({
            report: { code: "CapsLock", down: false, repeat: false },
            suppress: false,
        });

        const clickBridge = new WebviewKeyBridge();
        expect(clickBridge.handleKeyDown(key("KeyQ"), bridgeState())).toEqual({
            report: null,
            suppress: false,
        });
        expect(
            clickBridge.handleKeyDown(key("KeyQ"), bridgeState(true, true)),
        ).toEqual({
            report: { code: "KeyQ", down: true, repeat: false },
            suppress: true,
        });
        expect(
            clickBridge.handleKeyDown(
                key("KeyQ", true),
                bridgeState(true, true),
            ),
        ).toEqual({ report: null, suppress: true });
        expect(
            clickBridge.handleKeyUp(key("KeyQ"), bridgeState(true, true)),
        ).toEqual({
            report: { code: "KeyQ", down: false, repeat: false },
            suppress: true,
        });
        expect(
            clickBridge.handleKeyDown(key("KeyA"), bridgeState(true, true)),
        ).toEqual({ report: null, suppress: false });
    });

    it("keeps a forwarded key-up after layer status clears", () => {
        const bridge = new WebviewKeyBridge();
        expect(
            bridge.handleKeyDown(key("KeyQ"), bridgeState(true, true)),
        ).toMatchObject({
            report: { code: "KeyQ", down: true },
        });
        expect(
            bridge.handleKeyUp(key("KeyQ"), bridgeState(true, false)),
        ).toEqual({
            report: { code: "KeyQ", down: false, repeat: false },
            suppress: false,
        });
    });

    it("keeps a forwarded key-up after the binding changes", () => {
        const bridge = new WebviewKeyBridge();
        bridge.handleKeyDown(key("KeyQ"), bridgeState(true, true));
        expect(
            bridge.handleKeyUp(
                key("KeyQ"),
                bridgeState(true, false, alternateBindings),
            ),
        ).toEqual({
            report: { code: "KeyQ", down: false, repeat: false },
            suppress: false,
        });
    });

    it("drops local state on blur", () => {
        const bridge = new WebviewKeyBridge();
        bridge.handleKeyDown(key("CapsLock"), bridgeState());
        bridge.handleKeyDown(key("KeyQ"), bridgeState(true, true));
        bridge.reset();
        expect(
            bridge.handleKeyUp(key("KeyQ"), bridgeState(true, false)),
        ).toEqual({ report: null, suppress: false });
        expect(
            bridge.handleKeyDown(key("KeyQ", true), bridgeState(true, false)),
        ).toEqual({ report: null, suppress: false });
    });

    it("keeps suppression across the synthetic CapsLock echo", () => {
        const bridge = new WebviewKeyBridge();
        bridge.handleKeyDown(key("CapsLock"), bridgeState());
        bridge.handleKeyDown(key("CapsLock"), bridgeState());
        bridge.handleKeyUp(key("CapsLock"), bridgeState());
        expect(
            bridge.handleKeyDown(key("KeyQ", true), bridgeState(true, false)),
        ).toEqual({ report: null, suppress: true });
        bridge.handleKeyUp(key("CapsLock"), bridgeState());
        expect(
            bridge.handleKeyDown(key("KeyQ", true), bridgeState(true, false)),
        ).toEqual({ report: null, suppress: false });
    });

    it("resets and forwards nothing while disabled or unloaded", () => {
        const bridge = new WebviewKeyBridge();
        bridge.handleKeyDown(key("CapsLock"), bridgeState());
        expect(
            bridge.handleKeyDown(key("KeyQ"), bridgeState(false, true)),
        ).toEqual({ report: null, suppress: false });
        expect(
            bridge.handleKeyDown(key("KeyQ"), bridgeState(true, false, null)),
        ).toEqual({ report: null, suppress: false });
        expect(
            bridge.handleKeyDown(key("KeyQ"), bridgeState(true, false)),
        ).toEqual({ report: null, suppress: false });
    });

    it("never loses a forwarded click key-up under mixed races", () => {
        let seed = 0x51a7_1234;
        const next = (): number => {
            seed = (seed * 1_664_525 + 1_013_904_223) % 4_294_967_296;
            return seed / 4_294_967_296;
        };
        const codes = ["CapsLock", "KeyQ", "KeyW", "KeyE", "KeyA"];
        for (let run = 0; run < 40; run += 1) {
            const bridge = new WebviewKeyBridge();
            const outstanding = new Set<string>();
            let current = bridgeState(true, false);
            for (let step = 0; step < 200; step += 1) {
                const roll = next();
                if (roll < 0.18) {
                    const enabled = next() >= 0.1;
                    const layerActive = next() >= 0.5;
                    const bindingRoll = next();
                    const selected =
                        bindingRoll < 0.5
                            ? bindings
                            : bindingRoll < 0.9
                              ? alternateBindings
                              : null;
                    current = bridgeState(enabled, layerActive, selected);
                    if (!enabled || selected === null) {
                        outstanding.clear();
                    }
                    continue;
                }
                if (roll < 0.3) {
                    bridge.reset();
                    outstanding.clear();
                    continue;
                }
                let code = codes[Math.floor(next() * codes.length)] ?? "KeyQ";
                let up = next() < 0.5;
                if (outstanding.size > 0 && next() < 0.45) {
                    const tracked = [...outstanding];
                    code = tracked[Math.floor(next() * tracked.length)] ?? code;
                    up = true;
                }
                const event = key(code, !up && next() < 0.2);
                const decision = up
                    ? bridge.handleKeyUp(event, current)
                    : bridge.handleKeyDown(event, current);
                if (!current.featureEnabled || current.bindings === null) {
                    expect(decision.report).toBeNull();
                    expect(decision.suppress).toBe(false);
                }
                if (
                    up &&
                    current.featureEnabled &&
                    current.bindings !== null &&
                    outstanding.has(code)
                ) {
                    expect(decision.report?.code).toBe(code);
                    expect(decision.report?.down).toBe(false);
                }
                if (decision.report !== null && code !== "CapsLock") {
                    if (decision.report.down) {
                        outstanding.add(code);
                    } else {
                        outstanding.delete(code);
                    }
                }
            }
        }
    });
});
