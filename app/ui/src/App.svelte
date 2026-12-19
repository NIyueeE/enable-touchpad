<script lang="ts">
    import { onMount } from "svelte";

    import appIcon from "../../../assets/icon_32.png";
    import {
        clearBackendError,
        copyDiagnostics as copyDiagnosticsRequest,
        loadEditorState,
        nativeInputBridgeAvailable,
        quitApp,
        reportWebviewKey,
        saveSettings as saveSettingsRequest,
        subscribeBackendStatus,
    } from "./lib/api";
    import { BINDING_SLOTS } from "./lib/bindings";
    import {
        detectBrowserLanguage,
        messagesFor,
        resolveLanguage,
    } from "./lib/i18n";
    import { keyLabel } from "./lib/keys";
    import {
        draftFromSettings,
        findDuplicateSlot,
        hasDuplicateBinding,
        isDraftDirty,
        parseDelay,
        settingsFromDraft,
    } from "./lib/settings";
    import { statusHintFor, statusKindFor, statusLabelFor } from "./lib/status";
    import type {
        BackendSignal,
        BindingSlot,
        EditorState,
        FormMessage,
        SettingsDraft,
        SettingsPayload,
        Status,
        UiLanguage,
    } from "./lib/types";

    const STEP_MS = 10;

    let loading = $state(true);
    let fatal = $state<string | null>(null);
    let editor = $state<EditorState | null>(null);
    let saved = $state<SettingsPayload | null>(null);
    let draft = $state<SettingsDraft>(emptyDraft());
    let status = $state<Status>({
        featureEnabled: true,
        touchpadAvailable: true,
        layerActive: false,
    });
    let backendError = $state<string | null>(null);
    let capturing = $state<BindingSlot | null>(null);
    let captureError = $state<string | null>(null);
    let message = $state<FormMessage | null>(null);
    let saving = $state(false);
    let systemLanguage = $state<UiLanguage>(detectBrowserLanguage());
    let diagnosticsNote = $state<string | null>(null);

    const limits = $derived(
        editor?.limits ?? { minHoldDelayMs: 50, maxHoldDelayMs: 1000 },
    );
    const language = $derived(resolveLanguage(draft.language, systemLanguage));
    const t = $derived(messagesFor(language));
    const delay = $derived(
        parseDelay(
            draft.holdDelayMs,
            limits.minHoldDelayMs,
            limits.maxHoldDelayMs,
        ),
    );
    const delayErrorText = $derived.by((): string | null => {
        if (delay.error === null) {
            return null;
        }
        if (delay.error === "empty") {
            return t.delayErrorEmpty;
        }
        if (delay.error === "notWhole") {
            return t.delayErrorWhole;
        }
        return t.delayErrorRange(limits.minHoldDelayMs, limits.maxHoldDelayMs);
    });
    const feedback = $derived.by((): FormMessage | null => {
        if (delayErrorText !== null) {
            return { kind: "error", text: delayErrorText };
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
    const statusText = $derived(statusLabelFor(status, t));
    const statusHint = $derived(statusHintFor(status, t));

    $effect(() => {
        document.documentElement.lang = t.htmlLang;
    });

    onMount(() => {
        let disposed = false;
        let unlisten: (() => void) | undefined;
        let capsHeld = false;
        let ignoreNextCapsUp = false;
        let listening = false;
        const isDisposed = (): boolean => disposed;

        const isSavedClickKey = (code: string): boolean =>
            saved !== null &&
            (code === saved.leftClickKey ||
                code === saved.middleClickKey ||
                code === saved.rightClickKey);

        const forwardKey = (
            code: string,
            down: boolean,
            repeat: boolean,
        ): void => {
            if (status.featureEnabled && saved !== null) {
                reportWebviewKey({ code, down, repeat });
            }
        };

        const handleFallbackKeyDown = (event: KeyboardEvent): void => {
            if (!status.featureEnabled || saved === null) {
                capsHeld = false;
                ignoreNextCapsUp = false;
                return;
            }
            if (event.code === "CapsLock") {
                if (!event.repeat) {
                    if (capsHeld) {
                        ignoreNextCapsUp = true;
                    } else {
                        capsHeld = true;
                    }
                }
                forwardKey("CapsLock", true, event.repeat);
                return;
            }
            if (
                (capsHeld || status.layerActive) &&
                isSavedClickKey(event.code)
            ) {
                event.preventDefault();
                event.stopPropagation();
                if (!event.repeat) {
                    forwardKey(event.code, true, false);
                }
            }
        };

        const handleFallbackKeyUp = (event: KeyboardEvent): void => {
            if (!status.featureEnabled || saved === null) {
                capsHeld = false;
                ignoreNextCapsUp = false;
                return;
            }
            if (event.code === "CapsLock") {
                if (ignoreNextCapsUp) {
                    ignoreNextCapsUp = false;
                } else {
                    capsHeld = false;
                }
                forwardKey("CapsLock", false, false);
                return;
            }
            if (
                (capsHeld || status.layerActive) &&
                isSavedClickKey(event.code)
            ) {
                event.preventDefault();
                event.stopPropagation();
                forwardKey(event.code, false, false);
            }
        };

        const handleFallbackBlur = (): void => {
            capsHeld = false;
            ignoreNextCapsUp = false;
        };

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

        if (nativeInputBridgeAvailable()) {
            window.addEventListener("keydown", handleFallbackKeyDown, true);
            window.addEventListener("keyup", handleFallbackKeyUp, true);
            window.addEventListener("blur", handleFallbackBlur);
            listening = true;
        }

        void initialize();

        return () => {
            disposed = true;
            unlisten?.();
            if (listening) {
                window.removeEventListener(
                    "keydown",
                    handleFallbackKeyDown,
                    true,
                );
                window.removeEventListener("keyup", handleFallbackKeyUp, true);
                window.removeEventListener("blur", handleFallbackBlur);
            }
        };
    });

    function emptyDraft(): SettingsDraft {
        return {
            holdDelayMs: "200",
            leftClickKey: "KeyQ",
            middleClickKey: "KeyW",
            rightClickKey: "KeyE",
            language: "auto",
        };
    }

    function applyEditorState(state: EditorState): void {
        editor = state;
        systemLanguage = state.systemLanguage;
        saved = state.settings;
        draft = draftFromSettings(state.settings);
        status = state.status;
        backendError = state.error;
        capturing = null;
        captureError = null;
        message = null;
        diagnosticsNote = null;
    }

    function handleBackendSignal(signal: BackendSignal): void {
        status = {
            featureEnabled: signal.featureEnabled,
            touchpadAvailable: signal.touchpadAvailable,
            layerActive: signal.layerActive,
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
                    ? t.captureCapsLock
                    : t.captureUnsupported;
            return;
        }
        const usedBy = findDuplicateSlot(draft, slot, event.code);
        if (usedBy !== null) {
            captureError = t.duplicateBinding(
                t.bindingLabels[usedBy],
                keyLabel(event.code, t),
            );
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

    function handleLanguageChange(event: Event): void {
        if (event.currentTarget instanceof HTMLSelectElement) {
            const value = event.currentTarget.value;
            if (value === "auto" || value === "en" || value === "zh") {
                draft.language = value;
            }
        }
        capturing = null;
        clearFeedback();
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
            message = { kind: "success", text: t.saved };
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
        void clearBackendError().catch((error: unknown) => {
            backendError = errorText(error);
        });
    }

    async function copyDiagnostics(): Promise<void> {
        try {
            await copyDiagnosticsRequest();
            message = { kind: "success", text: t.diagnosticsCopied };
            diagnosticsNote = t.diagnosticsCopied;
        } catch (error) {
            const text = errorText(error);
            message = { kind: "error", text };
            diagnosticsNote = text;
        }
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

    function errorText(error: unknown): string {
        if (typeof error === "string") {
            return error;
        }
        if (error instanceof Error) {
            return error.message;
        }
        return t.unexpectedError;
    }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if loading}
    <div class="centered">
        <div class="loading" role="status">
            <img src={appIcon} alt="" width="46" height="46" />
            <span>{t.opening}</span>
        </div>
    </div>
{:else if fatal !== null}
    <div class="centered">
        <div class="fatal">
            <div class="fatal-icon">
                <img src={appIcon} alt="" width="34" height="34" />
            </div>
            <p class="eyebrow">enable-touchpad</p>
            <h1>{t.fatalTitle}</h1>
            <p class="fatal-lead">{t.fatalLead}</p>
            <pre class="fatal-detail">{fatal}</pre>
            <div class="fatal-actions">
                <button
                    class="button button-ghost"
                    type="button"
                    onclick={() => {
                        void copyDiagnostics();
                    }}
                >
                    {t.copyDiagnostics}
                </button>
                <button
                    class="button button-primary"
                    type="button"
                    onclick={() => {
                        void quit();
                    }}
                >
                    {t.quit}
                </button>
            </div>
            <p class="footer-note">{diagnosticsNote ?? t.fatalFooter}</p>
        </div>
    </div>
{:else if saved !== null}
    <main class="shell" aria-busy={saving}>
        <header class="masthead">
            <div class="identity">
                <div class="icon-tile">
                    <img src={appIcon} alt="" width="32" height="32" />
                </div>
                <div class="identity-copy">
                    <h1>enable-touchpad</h1>
                    <div class="identity-meta">
                        <p>{t.tagline}</p>
                        <span class="language-picker">
                            <select
                                class="language-select"
                                value={draft.language}
                                onchange={handleLanguageChange}
                                disabled={saving}
                                aria-label={t.languageLabel}
                                title={t.languageLabel}
                            >
                                <option value="auto">
                                    {t.languageAuto}
                                </option>
                                <option value="en">
                                    {t.languageEnglish}
                                </option>
                                <option value="zh">
                                    {t.languageChinese}
                                </option>
                            </select>
                            <span class="language-chevron" aria-hidden="true"
                            ></span>
                        </span>
                    </div>
                </div>
            </div>
            <div class="masthead-side">
                <span
                    class={`status status-${statusKind}`}
                    role="status"
                    aria-live="polite"
                >
                    <span class="status-dot" aria-hidden="true"></span>
                    {statusText}
                </span>
                <button
                    class="diagnostics-button"
                    type="button"
                    aria-label={t.copyDiagnostics}
                    title={t.copyDiagnostics}
                    onclick={() => {
                        void copyDiagnostics();
                    }}
                >
                    <svg
                        viewBox="0 0 16 16"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.5"
                        stroke-linecap="round"
                        stroke-linejoin="round"
                        aria-hidden="true"
                    >
                        <rect x="5" y="5" width="8" height="9" rx="1.5"></rect>
                        <path d="M3 11V3.5A1.5 1.5 0 0 1 4.5 2H11"></path>
                    </svg>
                </button>
            </div>
        </header>

        {#if backendError !== null}
            <div class="banner banner-error" role="alert">
                <div>
                    <strong>{t.backendError}</strong>
                    <p>{backendError}</p>
                </div>
                <button
                    class="icon-button"
                    type="button"
                    aria-label={t.dismissBackendError}
                    onclick={dismissBackendError}
                >
                    ×
                </button>
            </div>
        {/if}

        <div class="content">
            <section class="section" aria-labelledby="hold-heading">
                <div class="section-heading">
                    <h2 id="hold-heading">{t.holdDelay}</h2>
                    <span class="section-meta">
                        {limits.minHoldDelayMs}–{limits.maxHoldDelayMs} ms
                    </span>
                </div>
                <p class="section-description" id="delay-description">
                    {t.delayDescription}
                </p>

                <div class="delay-row">
                    <button
                        class="step-button"
                        type="button"
                        aria-label={t.decreaseDelayAria(STEP_MS)}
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
                                aria-label={t.delayInputLabel}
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
                        aria-label={t.increaseDelayAria(STEP_MS)}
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
                    <h2 id="mouse-heading">{t.mouseLayer}</h2>
                    <span class="section-meta">
                        {t.bindingsCount(BINDING_SLOTS.length)}
                    </span>
                </div>
                <p class="section-description">
                    {t.mouseDescriptionBefore}<kbd class="inline-key">
                        CapsLock
                    </kbd>{t.mouseDescriptionAfter}
                </p>

                <div class="bindings">
                    {#each BINDING_SLOTS as slot (slot)}
                        <div class="binding-row">
                            <span class="binding-action">
                                {t.bindingLabels[slot]}
                            </span>
                            <button
                                class="keycap"
                                type="button"
                                disabled={!canEdit}
                                class:capturing={capturing === slot}
                                aria-label={t.bindingAria(
                                    t.bindingLabels[slot],
                                    capturing === slot
                                        ? t.pressKeyAria
                                        : keyLabel(draft[slot], t),
                                )}
                                onclick={() => {
                                    beginCapture(slot);
                                }}
                            >
                                {capturing === slot
                                    ? t.pressKey
                                    : keyLabel(draft[slot], t)}
                            </button>
                        </div>
                    {/each}
                </div>

                {#if captureError !== null}
                    <p class="field-error" role="alert">{captureError}</p>
                {:else}
                    <p class="hint">
                        {t.mouseHintBefore}<kbd class="inline-key">
                            Esc
                        </kbd>{t.mouseHintAfter}
                    </p>
                {/if}
            </section>
        </div>

        <footer class="footer">
            <p
                class="message"
                class:message-success={feedback?.kind === "success"}
                class:message-error={feedback?.kind === "error"}
                class:message-warning={feedback === null &&
                    statusHint !== "" &&
                    statusKind === "unavailable"}
                role={feedback?.kind === "error" ? "alert" : "status"}
                aria-live="polite"
                id={delay.error === null ? undefined : "delay-error"}
            >
                {feedback?.text ?? statusHint}
            </p>
            <div class="actions">
                <button
                    class="button button-ghost"
                    type="button"
                    disabled={saving || !dirty}
                    onclick={revert}
                >
                    {t.revert}
                </button>
                <button
                    class="button button-primary"
                    type="button"
                    disabled={saveDisabled}
                    onclick={() => {
                        void submit();
                    }}
                >
                    {saving ? t.saving : t.saveChanges}
                </button>
            </div>
        </footer>
    </main>
{/if}
