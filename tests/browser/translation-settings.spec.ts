import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
import { test, until, type BrowserApp } from "../support/browser/fixtures";

test.describe("translation settings, model status card, banner, and Home transcript", () => {
    test.use({ tauriScenario: "settings" });

    async function bootSettings(app: BrowserApp) {
        const { evaluate, viewport } = app;
        await viewport(1300, 900);
        await app.page.goto("/settings");
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-settings-section="translation"]') !== null`,
                ),
            "Translation settings section did not render",
        );
        await evaluate(`(async () => {
            window.fixtureStates = await import('/src/lib/stores/state.svelte.ts');
            window.fixtureStates.app_state.obj.model_source = { kind: 'managed', language: 'en' };
            window.fixtureStates.app_state.obj.model_path = '/data/models/transcription/packs/en/nemotron-en-0.6b-160ms-int8-2026-01';
            window.fixtureStates.internal_state.obj.asr_runtime = {
                status: 'ready',
                provider: 'cpu',
                model_name: 'Nemotron Speech Streaming 0.6B (160ms INT8)',
                model_version: '2026-01',
                model_id: 'nemotron-en-0.6b-160ms-int8',
                reason: '',
            };
            for (const state of Object.values(window.fixtureStates)) state.ready = true;
        })()`);
        await delay(200);
    }

    test("shows pending card on toggle, downloads inline during Apply without confirmation modal, caches on re-select, and handles errors inline", async ({
        app,
    }) => {
        const { evaluate, click, errors } = app;
        await bootSettings(app);

        // Default is Off: sub-options and status card are hidden.
        assert.equal(
            await evaluate(
                `document.querySelector('#settings-translation-target-off')?.getAttribute('data-state')`,
            ),
            "on",
        );
        assert.equal(
            await evaluate(
                `document.querySelector('[data-translation-model-status]')`,
            ),
            null,
        );
        assert.equal(
            await evaluate(
                `document.querySelector('[data-settings-control="translation-overlay-mode"]')`,
            ),
            null,
        );

        // Simulate captions running — translation settings must still apply live without stop notice.
        await evaluate(
            `window.fixtureStates.internal_state.obj.transcribe_running = true`,
        );
        await click("#settings-translation-target-rus");
        await delay(100);

        // Pending card renders with uncached download messaging and no confirmation dialog.
        assert.equal(
            await evaluate(
                `document.querySelector('[data-translation-model-status]')?.getAttribute('data-translation-model-phase')`,
            ),
            "pending",
        );
        assert.equal(
            await evaluate(
                `document.querySelector('[data-translation-cached-badge]')`,
            ),
            null,
        );
        assert.equal(
            await evaluate(
                `document.querySelector('[data-translation-confirm-dialog]')`,
            ),
            null,
        );

        // Sub-options default to Original + translated (bilingual_stacked) and Live updates.
        assert.equal(
            await evaluate(
                `document.querySelector('#settings-translation-overlay-bilingual_stacked')?.getAttribute('data-state')`,
            ),
            "on",
        );
        assert.equal(
            await evaluate(
                `document.querySelector('#settings-translation-timing-live_partials')?.getAttribute('data-state')`,
            ),
            "on",
        );
        assert.equal(
            await evaluate(
                `Boolean(document.querySelector('#settings-apply')?.disabled)`,
            ),
            false,
            "Translation edits must apply live while captions are running",
        );

        // Defer Apply so we can assert inline download progress while Apply stays busy.
        await evaluate(`window.deferApply = true`);
        await click("#settings-apply");
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-translation-model-progress]')?.getAttribute('data-stage') === 'downloading'`,
                ),
            "Translation download progress bar did not appear during Apply",
        );
        assert.equal(
            await evaluate(
                `document.querySelector('#settings-apply')?.getAttribute('aria-busy')`,
            ),
            "true",
        );
        const readout = await evaluate<string>(
            `document.querySelector('[data-translation-progress-readout]')?.textContent?.trim() ?? ''`,
        );
        assert(
            readout.includes("50%"),
            `Unexpected progress readout: ${readout}`,
        );

        // Complete Apply -> transitions to Ready card with version.
        await evaluate(`window.deferApply = false; window.finishApply?.()`);
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-translation-model-status]')?.getAttribute('data-translation-model-phase') === 'ready'`,
                ),
            "Translation status card did not transition to ready",
        );
        const version = await evaluate<string>(
            `document.querySelector('[data-translation-active-model-version]')?.textContent?.trim() ?? ''`,
        );
        assert(version.includes("3.0"), `Unexpected version label: ${version}`);

        // Toggle Off -> Apply -> Toggle back to Russian shows Downloaded badge.
        await click("#settings-translation-target-off");
        await click("#settings-apply");
        await until(
            () =>
                evaluate(
                    `window.fixtureStates.app_state.obj.translation.target_language === null`,
                ),
            "Translation did not turn off",
        );
        await click("#settings-translation-target-rus");
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-translation-cached-badge]') !== null`,
                ),
            "Downloaded badge did not appear for cached translation pair",
        );

        // Simulate translation_download apply error -> renders inline in card (not footer) and recovers on Retry.
        await evaluate(
            `window.fixtureFailure = 'apply_settings'; window.fixtureErrorKind = 'translation_download';`,
        );
        await click("#settings-apply");
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-translation-model-error]') !== null`,
                ),
            "Translation download error did not render inline in translation card",
        );
        assert.equal(
            await evaluate(`document.querySelector('[data-settings-error]')`),
            null,
            "Translation download errors must not duplicate in the footer",
        );
        await evaluate(
            `window.fixtureFailure = null; window.fixtureErrorKind = null;`,
        );
        await click("#settings-retry-translation-model");
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-translation-model-status]')?.getAttribute('data-translation-model-phase') === 'ready'`,
                ),
            "Retry on translation card did not recover to ready",
        );

        // Status banner appears when runtime is unavailable and clears when ready.
        await evaluate(`window.fixtureStates.internal_state.obj.translation_runtime = {
            status: 'unavailable',
            source_language: 'eng',
            target_language: 'rus',
            model_name: '',
            model_version: '',
            model_id: '',
            reason: 'network offline',
        }`);
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-translation-status-banner]')?.getAttribute('data-translation-status-banner') === 'unavailable'`,
                ),
            "Status banner did not appear when translation runtime became unavailable",
        );
        await evaluate(`window.fixtureStates.internal_state.obj.translation_runtime = {
            status: 'ready',
            source_language: 'eng',
            target_language: 'rus',
            model_name: 'mozilla-v3.0-eng-rus',
            model_version: '3.0',
            model_id: 'mozilla-v3.0-eng-rus',
            reason: '',
        }`);
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-translation-status-banner]') === null`,
                ),
            "Status banner did not clear when runtime became ready",
        );

        // Navigate to Home and verify original + translated transcript row renders cleanly.
        await click('a[href="/"]');
        await until(
            () => evaluate(`location.pathname === '/'`),
            "Did not navigate to Home",
        );
        await evaluate(`window.sendFixtureEvent('segment_update', {
            id: 'seg-1',
            index: 0,
            is_final: true,
            items: [{ index: 0, start_time: 0, end_time: 1200, text: 'Hello everyone', detected_language: 'en' }],
            translation: { text: 'Привет всем', source_language: 'eng', target_language: 'rus', model_id: 'mozilla-v3.0-eng-rus' },
        })`);
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-transcript-translation]')?.textContent?.trim() === 'Привет всем'`,
                ),
            "Translated line did not render in Home transcript",
        );

        assert.deepEqual(errors, []);
    });
});

test.describe("OBS overlay bilingual and fallback rendering", () => {
    test.use({ tauriScenario: "overlay" });

    test("renders original-only by default, original on top + translated below in bilingual_stacked, and translated_only on opt-in", async ({
        app,
    }) => {
        const { evaluate, viewport, errors } = app;
        await viewport(1280, 720);
        await app.page.goto("/v1/overlay");
        await until(
            () => evaluate(`Boolean(window.outputSocket)`),
            "Overlay did not open WebSocket",
        );

        const pushWs = (kind: string, payload: unknown) =>
            evaluate(
                `window.outputSocket.onmessage({ data: JSON.stringify({ kind: ${JSON.stringify(kind)}, data: JSON.stringify(${JSON.stringify(payload)}), is_error: false }) })`,
            );

        // Push translated segment while translation is Off (default) -> original only.
        await pushWs("segment_update", {
            id: "seg-1",
            index: 0,
            is_final: true,
            items: [
                {
                    index: 0,
                    start_time: 0,
                    end_time: 1000,
                    text: "Hello stream",
                    detected_language: "en",
                },
            ],
            translation: {
                text: "Привет стрим",
                source_language: "eng",
                target_language: "rus",
                model_id: "mozilla-v3.0-eng-rus",
            },
        });
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-caption-primary]')?.textContent?.trim() === 'Hello stream'`,
                ),
            "Original caption did not render when translation is off",
        );
        assert.equal(
            await evaluate(
                `document.querySelector('[data-caption-secondary]')`,
            ),
            null,
        );

        // Enable translation with default bilingual_stacked -> original on top, translation below.
        const defaults = await evaluate<Record<string, unknown>>(
            `(async () => (await import('/src/lib/defaults.ts')).DefaultAppState)()`,
        );
        await pushWs("app_state_update", {
            ...defaults,
            translation: {
                target_language: "rus",
                overlay_mode: "bilingual_stacked",
                timing_mode: "live_partials",
            },
        });
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-caption-secondary]')?.textContent?.trim() === 'Привет стрим'`,
                ),
            "Secondary translated caption did not render below original",
        );
        assert.equal(
            await evaluate(
                `document.querySelector('[data-caption-primary]')?.textContent?.trim()`,
            ),
            "Hello stream",
        );

        // Explicit opt-in to translated_only replaces primary with translation.
        await pushWs("app_state_update", {
            ...defaults,
            translation: {
                target_language: "rus",
                overlay_mode: "translated_only",
                timing_mode: "live_partials",
            },
        });
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-caption-primary]')?.textContent?.trim() === 'Привет стрим'`,
                ),
            "Translated-only mode did not replace primary caption",
        );
        assert.equal(
            await evaluate(
                `document.querySelector('[data-caption-secondary]')`,
            ),
            null,
        );

        // Fallback to original when a segment has no translation.
        await pushWs("segment_update", {
            id: "seg-2",
            index: 1,
            is_final: true,
            items: [
                {
                    index: 0,
                    start_time: 1000,
                    end_time: 2000,
                    text: "Fallback original",
                    detected_language: "en",
                },
            ],
            translation: null,
        });
        await until(
            () =>
                evaluate(
                    `document.querySelector('[data-caption-primary]')?.textContent?.trim() === 'Fallback original'`,
                ),
            "Overlay did not fall back to original when translation was missing",
        );

        assert.deepEqual(errors, []);
    });
});
