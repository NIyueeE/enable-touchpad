<script lang="ts">
    import { onMount } from "svelte";

    import appIcon from "../../../assets/icon_32.png";
    import {
        loadEditorState,
        quitApp,
        saveSettings as saveSettingsRequest,
        subscribeBackendStatus,
    } from "./lib/api";
    import { BINDINGS, bindingLabel } from "./lib/bindings";
    import { keyLabel } from "./lib/keys";
    import {
        draftFromSettings,
        findDuplicateSlot,
        hasDuplicateBinding,
        isDraftDirty,
        parseDelay,
        settingsFromDraft,
    } from "./lib/settings";
    import type {
        BackendSignal,
        BindingSlot,
        EditorState,
        FormMessage,
        SettingsDraft,
        SettingsPayload,
        Status,
    } from "./lib/types";

    const STEP_MS = 10;
    const STEP_MS_TEXT = String(STEP_MS);

    let loading = $state(true);
    let fatal = $state<string | null>(null);
    let editor = $state<EditorState | null>(null);
    let saved = $state<SettingsPayload | null>(null);
    let draft = $state<SettingsDraft>(emptyDraft());
    let status = $state<Status>({
        featureEnabled: true,
        touchpadAvailable: true,
    });
    let backendError = $state<string | null>(null);
    let capturing = $state<BindingSlot | null>(null);
    let captureError = $state<string | null>(null);
    let message = $state<FormMessage | null>(null);
    let saving = $state(false);

    const limits = $derived(
        editor?.limits ?? { minHoldDelayMs: 50, maxHoldDelayMs: 1000 },
    );
    const delay = $derived(
        parseDelay(
            draft.holdDelayMs,
            limits.minHoldDelayMs,
            limits.maxHoldDelayMs,
        ),
    );
    const feedback = $derived.by((): FormMessage | null => {
        if (delay.error !== null) {
            return { kind: "error", text: delay.error };
        }
        return message;
    });
    const supported = $derived(new Set(editor?.supportedKeys ?? []));
    const duplicate = $derived(hasDuplicateBinding(draft));
    const dirty = $derived(isDraftDirty(draft, saved, delay.value));
    const canEdit = $derived(!saving && saved !== null);
    const saveDisabled = $derived(
        saving || !dirty || delay.value === null || duplicate,
    );
    const canDecrease = $derived(
        delay.value !== null && delay.value > limits.minHoldDelayMs,
    );
    const canIncrease = $derived(
        delay.value !== null && delay.value < limits.maxHoldDelayMs,
    );
    const delayPercent = $derived(percentOfRange(delay.value, limits));
    const statusKind = $derived(statusKindFor(status));
    const statusText = $derived(statusLabelFor(statusKind));

    onMount(() => {
        let disposed = false;
        let unlisten: (() => void) | undefined;
        const isDisposed = (): boolean => disposed;

        const initialize = async (): Promise<void> => {
            try {
                const state = await loadEditorState();
                if (isDisposed()) {
                    return;
                }
                applyEditorState(state);
                const stop = await subscribeBackendStatus(handleBackendSignal);
                if (isDisposed()) {
                    stop();
                } else {
                    unlisten = stop;
                }
            } catch (error) {
                if (!disposed) {
                    fatal = errorText(error);
                }
            } finally {
                if (!disposed) {
                    loading = false;
                }
            }
        };

        void initialize();

        return () => {
            disposed = true;
            unlisten?.();
        };
    });

    function emptyDraft(): SettingsDraft {
        return {
            holdDelayMs: "200",
            leftClickKey: "KeyQ",
            middleClickKey: "KeyW",
            rightClickKey: "KeyE",
        };
    }

    function applyEditorState(state: EditorState): void {
        editor = state;
        saved = state.settings;
        draft = draftFromSettings(state.settings);
        status = state.status;
        backendError = state.error;
        capturing = null;
        captureError = null;
        message = null;
    }

    function handleBackendSignal(signal: BackendSignal): void {
        status = {
            featureEnabled: signal.featureEnabled,
            touchpadAvailable: signal.touchpadAvailable,
        };
        backendError = signal.error;
    }

    function beginCapture(slot: BindingSlot): void {
        if (!canEdit) {
            return;
        }
        capturing = slot;
        captureError = null;
        message = null;
    }

    function handleKeydown(event: KeyboardEvent): void {
        const slot = capturing;
        if (slot === null) {
            return;
        }
        event.preventDefault();
        event.stopPropagation();
        if (event.repeat) {
            return;
        }
        if (event.code === "Escape") {
            capturing = null;
            captureError = null;
            return;
        }
        if (!supported.has(event.code)) {
            captureError =
                event.code === "CapsLock"
                    ? "CapsLock is the hold key. Pick another key."
                    : "That key is not available for a mouse button.";
            return;
        }
        const usedBy = findDuplicateSlot(draft, slot, event.code);
        if (usedBy !== null) {
            captureError = `${bindingLabel(usedBy)} already uses ${keyLabel(event.code)}.`;
            return;
        }
        draft[slot] = event.code;
        capturing = null;
        captureError = null;
        message = null;
    }

    function adjustDelay(delta: number): void {
        const base = delay.value ?? limits.minHoldDelayMs;
        const next = Math.min(
            limits.maxHoldDelayMs,
            Math.max(limits.minHoldDelayMs, base + delta),
        );
        draft.holdDelayMs = String(next);
        clearFeedback();
    }

    function clearFeedback(): void {
        message = null;
        captureError = null;
    }

    function revert(): void {
        if (saved === null || saving) {
            return;
        }
        draft = draftFromSettings(saved);
        capturing = null;
        captureError = null;
        message = null;
    }

    async function submit(): Promise<void> {
        const holdDelayMs = delay.value;
        if (saveDisabled || holdDelayMs === null) {
            return;
        }
        saving = true;
        capturing = null;
        captureError = null;
        message = null;
        try {
            const updated = await saveSettingsRequest(
                settingsFromDraft(draft, holdDelayMs),
            );
            saved = updated.settings;
            draft = draftFromSettings(updated.settings);
            status = updated.status;
            backendError = updated.error;
            message = { kind: "success", text: "Saved and applied." };
        } catch (error) {
            message = { kind: "error", text: errorText(error) };
        } finally {
            saving = false;
        }
    }

    async function quit(): Promise<void> {
        try {
            await quitApp();
        } catch (error) {
            fatal = errorText(error);
        }
    }

    function dismissBackendError(): void {
        backendError = null;
    }

    function clampPercent(value: number): number {
        return Math.min(100, Math.max(0, value));
    }

    function percentOfRange(
        value: number | null,
        bounds: { minHoldDelayMs: number; maxHoldDelayMs: number },
    ): number {
        if (value === null) {
            return 0;
        }
        const span = bounds.maxHoldDelayMs - bounds.minHoldDelayMs;
        if (span <= 0) {
            return 0;
        }
        return clampPercent(((value - bounds.minHoldDelayMs) / span) * 100);
    }

    function statusKindFor(value: Status): "active" | "paused" | "unavailable" {
        if (!value.featureEnabled) {
            return "paused";
        }
        if (!value.touchpadAvailable) {
            return "unavailable";
        }
        return "active";
    }

    function statusLabelFor(kind: "active" | "paused" | "unavailable"): string {
        if (kind === "active") {
            return "Active";
        }
        if (kind === "paused") {
            return "Paused";
        }
        return "Unavailable";
    }

    function footerNoteFor(value: Status): string {
        if (!value.featureEnabled) {
            return "Paused in the tray. Enable it there to use the mouse layer.";
        }
        if (!value.touchpadAvailable) {
            return "Touchpad control is unavailable. Check the log file for details.";
        }
        return "Closing this window keeps enable-touchpad in the tray.";
    }

    function errorText(error: unknown): string {
        if (typeof error === "string") {
            return error;
        }
        if (error instanceof Error) {
            return error.message;
        }
        return "Unexpected error.";
    }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if loading}
    <div class="centered">
        <div class="loading" role="status">
            <img src={appIcon} alt="" width="46" height="46" />
            <span>Opening settings…</span>
        </div>
    </div>
{:else if fatal !== null}
    <div class="centered">
        <div class="fatal">
            <div class="fatal-icon">
                <img src={appIcon} alt="" width="34" height="34" />
            </div>
            <p class="eyebrow">enable-touchpad</p>
            <h1>The backend didn’t start.</h1>
            <p class="fatal-lead">
                The tray menu is still available, but settings can’t be read
                until the backend starts.
            </p>
            <pre class="fatal-detail">{fatal}</pre>
            <div class="fatal-actions">
                <button
                    class="button button-primary"
                    type="button"
                    onclick={() => {
                        void quit();
                    }}
                >
                    Quit
                </button>
            </div>
            <p class="footer-note">You can also quit from the tray menu.</p>
        </div>
    </div>
{:else if saved !== null}
    <main class="shell" aria-busy={saving}>
        <header class="masthead">
            <div class="identity">
                <div class="icon-tile">
                    <img src={appIcon} alt="" width="32" height="32" />
                </div>
                <div>
                    <h1>enable-touchpad</h1>
                    <p>Touchpad, on hold.</p>
                </div>
            </div>
            <span
                class={`status status-${statusKind}`}
                role="status"
                aria-live="polite"
            >
                <span class="status-dot" aria-hidden="true"></span>
                {statusText}
            </span>
        </header>

        {#if backendError !== null}
            <div class="banner banner-error" role="alert">
                <div>
                    <strong>Backend error</strong>
                    <p>{backendError}</p>
                </div>
                <button
                    class="icon-button"
                    type="button"
                    aria-label="Dismiss backend error"
                    onclick={dismissBackendError}
                >
                    ×
                </button>
            </div>
        {/if}

        <div class="content">
            <section class="section" aria-labelledby="hold-heading">
                <div class="section-heading">
                    <h2 id="hold-heading">Hold delay</h2>
                    <span class="section-meta">
                        {limits.minHoldDelayMs}–{limits.maxHoldDelayMs} ms
                    </span>
                </div>
                <p class="section-description" id="delay-description">
                    How long CapsLock has to be down before the mouse layer
                    opens. A quicker tap still toggles Caps Lock.
                </p>

                <div class="delay-row">
                    <button
                        class="step-button"
                        type="button"
                        aria-label={`Decrease hold delay by ${STEP_MS_TEXT} milliseconds`}
                        disabled={saving || !canDecrease}
                        onclick={() => {
                            adjustDelay(-STEP_MS);
                        }}
                    >
                        −
                    </button>
                    <label
                        class="delay-field"
                        class:delay-field-invalid={delay.error !== null}
                    >
                        <span class="delay-value">
                            <input
                                class="delay-input"
                                type="text"
                                inputmode="numeric"
                                autocomplete="off"
                                spellcheck="false"
                                aria-label="Hold delay in milliseconds"
                                aria-invalid={delay.error !== null}
                                aria-describedby={delay.error === null
                                    ? "delay-description"
                                    : "delay-description delay-error"}
                                bind:value={draft.holdDelayMs}
                                oninput={clearFeedback}
                                disabled={saving}
                            />
                            <span class="delay-unit" aria-hidden="true">
                                ms
                            </span>
                        </span>
                    </label>
                    <button
                        class="step-button"
                        type="button"
                        aria-label={`Increase hold delay by ${STEP_MS_TEXT} milliseconds`}
                        disabled={saving || !canIncrease}
                        onclick={() => {
                            adjustDelay(STEP_MS);
                        }}
                    >
                        +
                    </button>
                </div>

                <div class="delay-scale" aria-hidden="true">
                    <span>{limits.minHoldDelayMs} ms</span>
                    <div class="gauge-track">
                        <span
                            class="gauge-fill"
                            style:width={`${delayPercent.toString()}%`}
                        ></span>
                    </div>
                    <span>{limits.maxHoldDelayMs} ms</span>
                </div>
            </section>

            <section class="section" aria-labelledby="mouse-heading">
                <div class="section-heading">
                    <h2 id="mouse-heading">Mouse layer</h2>
                    <span class="section-meta">3 bindings</span>
                </div>
                <p class="section-description">
                    While you hold <kbd class="inline-key">CapsLock</kbd>, these
                    keys act as mouse buttons.
                </p>

                <div class="bindings">
                    {#each BINDINGS as binding (binding.slot)}
                        <div class="binding-row">
                            <span class="binding-action">{binding.label}</span>
                            <button
                                class="keycap"
                                type="button"
                                disabled={!canEdit}
                                class:capturing={capturing === binding.slot}
                                aria-label={`${binding.label} binding: ${
                                    capturing === binding.slot
                                        ? "press a key"
                                        : keyLabel(draft[binding.slot])
                                }`}
                                onclick={() => {
                                    beginCapture(binding.slot);
                                }}
                            >
                                {capturing === binding.slot
                                    ? "Press a key…"
                                    : keyLabel(draft[binding.slot])}
                            </button>
                        </div>
                    {/each}
                </div>

                {#if captureError !== null}
                    <p class="field-error" role="alert">{captureError}</p>
                {:else}
                    <p class="hint">
                        Click a binding, then press a new key. <kbd
                            class="inline-key"
                        >
                            Esc
                        </kbd>
                        cancels.
                    </p>
                {/if}
            </section>
        </div>

        <footer class="footer">
            <p
                class="message"
                class:message-success={feedback?.kind === "success"}
                class:message-error={feedback?.kind === "error"}
                role={feedback?.kind === "error" ? "alert" : "status"}
                aria-live="polite"
                id={delay.error === null ? undefined : "delay-error"}
            >
                {feedback?.text ?? ""}
            </p>
            <div class="actions">
                <button
                    class="button button-ghost"
                    type="button"
                    disabled={saving || !dirty}
                    onclick={revert}
                >
                    Revert
                </button>
                <button
                    class="button button-primary"
                    type="button"
                    disabled={saveDisabled}
                    onclick={() => {
                        void submit();
                    }}
                >
                    {saving ? "Saving…" : "Save changes"}
                </button>
            </div>
            <p
                class="footer-note"
                class:footer-note-warning={status.featureEnabled &&
                    !status.touchpadAvailable}
                role="status"
            >
                {footerNoteFor(status)}
            </p>
        </footer>
    </main>
{/if}
