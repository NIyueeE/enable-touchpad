/**
 * Pure routing state for focused-WebView2 keyboard fallback.
 *
 * The native worker owns the layer and decides whether a click is valid. This
 * module only mirrors capture-phase page events into the backend command
 * stream and decides whether the page should suppress the DOM event. Keeping
 * it out of the Svelte component makes race cases (status clearing while a
 * click key is held, binding changes, blur and synthetic CapsLock echoes)
 * directly testable.
 */

export interface ClickBindings {
    readonly leftClickKey: string;
    readonly middleClickKey: string;
    readonly rightClickKey: string;
}

export interface KeyBridgeState {
    readonly featureEnabled: boolean;
    readonly layerActive: boolean;
    readonly bindings: ClickBindings | null;
}

export interface KeyEventLike {
    readonly code: string;
    readonly repeat: boolean;
}

export interface ReportedKey {
    readonly code: string;
    readonly down: boolean;
    readonly repeat: boolean;
}

export interface KeyDecision {
    readonly report: ReportedKey | null;
    readonly suppress: boolean;
}

const CAPS_LOCK_CODE = "CapsLock";
const NO_DECISION: KeyDecision = { report: null, suppress: false };

function isClickBinding(bindings: ClickBindings, code: string): boolean {
    return (
        code === bindings.leftClickKey ||
        code === bindings.middleClickKey ||
        code === bindings.rightClickKey
    );
}

export class WebviewKeyBridge {
    private capsHeld = false;
    private ignoreNextCapsUp = false;
    private readonly forwardedClicks = new Set<string>();

    /**
     * Route a capture-phase keydown. Only non-repeat click keys that pass the
     * local gate are forwarded, and any such press is remembered so its
     * key-up cannot be lost if the layer status changes while it is held.
     */
    handleKeyDown(event: KeyEventLike, state: KeyBridgeState): KeyDecision {
        if (!state.featureEnabled || state.bindings === null) {
            this.reset();
            return NO_DECISION;
        }
        if (event.code === CAPS_LOCK_CODE) {
            if (!event.repeat) {
                if (this.capsHeld) {
                    this.ignoreNextCapsUp = true;
                } else {
                    this.capsHeld = true;
                }
            }
            return {
                report: {
                    code: event.code,
                    down: true,
                    repeat: event.repeat,
                },
                suppress: false,
            };
        }
        if (!isClickBinding(state.bindings, event.code)) {
            return NO_DECISION;
        }
        const gated = this.capsHeld || state.layerActive;
        if (event.repeat) {
            return { report: null, suppress: gated };
        }
        if (!gated) {
            return NO_DECISION;
        }
        this.forwardedClicks.add(event.code);
        return {
            report: { code: event.code, down: true, repeat: false },
            suppress: true,
        };
    }

    /**
     * Route a capture-phase key-up. A click key-down that was forwarded is
     * always answered with a key-up, even if layer status or the saved
     * binding changed after the press.
     */
    handleKeyUp(event: KeyEventLike, state: KeyBridgeState): KeyDecision {
        if (!state.featureEnabled || state.bindings === null) {
            this.reset();
            return NO_DECISION;
        }
        if (event.code === CAPS_LOCK_CODE) {
            if (this.ignoreNextCapsUp) {
                this.ignoreNextCapsUp = false;
            } else {
                this.capsHeld = false;
            }
            return {
                report: { code: event.code, down: false, repeat: false },
                suppress: false,
            };
        }
        const mapped = isClickBinding(state.bindings, event.code);
        const tracked = this.forwardedClicks.delete(event.code);
        const gated = this.capsHeld || state.layerActive;
        if (!tracked && !(mapped && gated)) {
            return NO_DECISION;
        }
        return {
            report: { code: event.code, down: false, repeat: false },
            suppress: gated,
        };
    }

    /** Drop the local hold, click tracking and synthetic-echo state on blur. */
    reset(): void {
        this.capsHeld = false;
        this.ignoreNextCapsUp = false;
        this.forwardedClicks.clear();
    }
}
