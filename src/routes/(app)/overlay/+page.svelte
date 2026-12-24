<script lang="ts">
    import { onMount, untrack } from "svelte";
    import { Button } from "$lib/components/ui/button/index.ts";
    import * as Tooltip from "$lib/components/ui/tooltip/index.ts";
    import AdvancedControls from "$lib/components/overlay/advanced-controls.svelte";
    import OverlayCanvas from "$lib/components/overlay/overlay-canvas.svelte";
    import PreviewCanvas from "$lib/components/overlay/preview-canvas.svelte";
    import PreviewFrame from "$lib/components/overlay/preview-frame.svelte";
    import SetupSheet from "$lib/components/overlay/setup-sheet.svelte";
    import StyleControls from "$lib/components/overlay/style-controls.svelte";
    import ApplyStatus from "$lib/components/console/apply-status.svelte";
    import { CheckTrace, IconMorph, IconMorphLayer } from "$utils/motion";
    import Copy from "@lucide/svelte/icons/copy";
    import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
    import type {
        OverlayConfig_Serialize as OverlayConfig,
        OverlayStyle_Serialize as OverlayStyle,
    } from "$lib/bindings";
    import { app_state } from "$lib/stores/state.svelte";
    import { overlay_editor as editor } from "$lib/stores/overlay-editor.svelte";
    import { showActionError } from "$lib/home-errors";
    import { m as msgs } from "$lib/paraglide/messages";

    const URL = "http://localhost:3030/app/v1/overlay";
    let setup_open = $state(false);
    let copied = $state(false);
    let custom_resolution = $state(false);
    let guides = $state("off");
    let footer_height = $state(0);
    let window_height = $state(0);
    let copy_timer: ReturnType<typeof setTimeout>;
    const config = $derived(editor.config);
    const disabled = $derived(!app_state.ready || editor.busy);
    const preview_secondary_text = $derived(
        app_state.obj.translation.target_language !== null &&
            app_state.obj.translation.overlay_mode === "bilingual_stacked"
            ? msgs.overlay_test_translation_sample()
            : "",
    );

    $effect(() => {
        if (!app_state.ready) return;
        const saved = $state.snapshot(app_state.obj.overlay_config);
        untrack(() => editor.reconcile(saved));
    });

    $effect(() => {
        const error = editor.test_error;
        if (error)
            untrack(() => {
                showActionError(
                    msgs.overlay_error_test,
                    msgs.overlay_error_test_help,
                    error,
                    "overlay_error_test",
                );
                editor.test_error = null;
            });
    });

    onMount(() => {
        if (!editor.sample_text) editor.sample_text = msgs.overlay_test_text();
        return () => clearTimeout(copy_timer);
    });

    function edit(next: OverlayConfig) {
        editor.edit(next);
    }

    function style<K extends keyof OverlayStyle>(
        key: K,
        value: OverlayStyle[K],
    ) {
        edit({ ...config, style: { ...config.style, [key]: value } });
    }

    function reset() {
        if (disabled) return;
        editor.reset();
        custom_resolution = false;
    }

    async function copyUrl() {
        try {
            await navigator.clipboard.writeText(URL);
            copied = true;
            clearTimeout(copy_timer);
            copy_timer = setTimeout(() => (copied = false), 1500);
        } catch (error) {
            showActionError(
                msgs.overlay_error_copy,
                msgs.overlay_error_copy_help,
                error,
                "overlay_error_copy",
            );
        }
    }

    async function apply() {
        try {
            await editor.apply();
        } catch (error) {
            showActionError(
                msgs.overlay_error_apply,
                msgs.overlay_error_apply_help,
                error,
                "overlay_error_apply",
            );
        }
    }

    async function toggleTest(testing: boolean) {
        try {
            if (testing) await editor.stopTest();
            else await editor.startTest();
        } catch (error) {
            showActionError(
                msgs.overlay_error_test,
                msgs.overlay_error_test_help,
                error,
                "overlay_error_test",
            );
        }
    }

    async function discard() {
        try {
            await editor.discard();
        } catch (error) {
            showActionError(
                msgs.overlay_error_test,
                msgs.overlay_error_test_help,
                error,
                "overlay_error_test",
            );
        }
    }
</script>

<svelte:window bind:innerHeight={window_height} />

<div class="overlay-page" data-overlay-editor>
    <div class="overlay-workspace">
        {#if !app_state.ready}
            <p role="status" class="text-muted-foreground text-sm">
                {msgs.overlay_loading()}
            </p>
        {/if}

        <section
            class="preview-section"
            aria-label={msgs.overlay_style_preview()}
        >
            <PreviewFrame positioning={editor.position_open}>
                {#if editor.position_open}
                    <OverlayCanvas
                        {config}
                        text={editor.sample_text}
                        secondary_text={preview_secondary_text}
                        onChange={edit}
                        {guides}
                        {disabled}
                    />
                {:else}
                    <PreviewCanvas
                        {config}
                        text={editor.sample_text}
                        secondary_text={preview_secondary_text}
                    />
                {/if}
            </PreviewFrame>
        </section>

        <StyleControls
            {config}
            {disabled}
            onEdit={edit}
            onStyleChange={style}
        />

        <AdvancedControls
            {config}
            {disabled}
            bind:positionOpen={editor.position_open}
            bind:stylingOpen={editor.styling_open}
            bind:guides
            bind:customResolution={custom_resolution}
            onEdit={edit}
            onStyleChange={style}
        />
    </div>

    <footer
        class="apply-bar"
        bind:clientHeight={footer_height}
        class:sticky={footer_height < window_height * 0.4}
    >
        <div class="footer-actions">
            <div class="footer-utility-actions">
                <Button
                    id="overlay-copy-url"
                    variant="ghost"
                    size="sm"
                    class="text-muted-foreground hover:text-foreground px-2"
                    onclick={copyUrl}
                    aria-live="polite"
                >
                    <IconMorph class="size-4">
                        <IconMorphLayer active={copied} class="text-scrybe">
                            <CheckTrace active={copied} class="size-4" />
                        </IconMorphLayer>
                        <IconMorphLayer active={!copied}>
                            <Copy class="size-4" />
                        </IconMorphLayer>
                    </IconMorph>
                    {copied
                        ? msgs.overlay_url_copied()
                        : msgs.overlay_copy_url()}
                </Button>
                <Button
                    id="overlay-setup"
                    variant="ghost"
                    size="sm"
                    class="text-muted-foreground hover:text-foreground px-2"
                    onclick={() => (setup_open = true)}
                >
                    {msgs.overlay_setup()}
                </Button>
            </div>
            <div class="footer-commit-actions">
                <ApplyStatus
                    class="footer-status"
                    statusAttr="overlay"
                    dirty={editor.dirty}
                    busy={editor.busy}
                    hasError={editor.lastResult === "error"}
                    applySequence={editor.applySequence}
                    result={editor.lastResult}
                    dirtyLabel={msgs.overlay_unsaved()}
                    workingLabel={msgs.overlay_applying()}
                    appliedLabel={msgs.overlay_applied()}
                    errorLabel={msgs.apply_status_error()}
                />
                <Tooltip.Root>
                    <Tooltip.Trigger>
                        {#snippet child({ props })}
                            <Button
                                {...props}
                                id="overlay-reset"
                                variant="ghost"
                                size="icon"
                                class="text-muted-foreground hover:text-foreground size-8 shrink-0"
                                aria-label={msgs.overlay_reset_default()}
                                {disabled}
                                onclick={reset}
                            >
                                <RotateCcw class="size-4" aria-hidden="true" />
                            </Button>
                        {/snippet}
                    </Tooltip.Trigger>
                    <Tooltip.Content side="top">
                        {msgs.overlay_reset_default()}
                    </Tooltip.Content>
                </Tooltip.Root>
                <Button
                    id="overlay-discard"
                    variant="ghost"
                    size="sm"
                    disabled={disabled || editor.test_busy || !editor.dirty}
                    onclick={discard}
                >
                    {msgs.overlay_discard()}
                </Button>
                <Button
                    id="overlay-apply"
                    variant="default"
                    size="sm"
                    disabled={disabled || editor.test_busy || !editor.dirty}
                    aria-busy={editor.busy}
                    onclick={apply}
                >
                    {editor.busy
                        ? msgs.overlay_applying()
                        : msgs.overlay_apply()}
                </Button>
            </div>
        </div>
    </footer>
</div>

<SetupSheet
    bind:open={setup_open}
    url={URL}
    {copied}
    canvas={config.canvas}
    dirty={editor.dirty}
    {disabled}
    testBusy={editor.test_busy}
    sampleText={editor.sample_text}
    onCopyUrl={copyUrl}
    onSampleTextChange={(value) => {
        editor.sample_text = value;
        editor.queueTestUpdate();
    }}
    onToggleTest={toggleTest}
/>

<style>
    .overlay-page {
        display: flex;
        flex: 1;
        flex-direction: column;
        min-height: 100%;
    }
    .overlay-workspace {
        container-type: inline-size;
        width: 100%;
        max-width: 58rem;
        margin: 0 auto;
        padding: 1.5rem;
    }
    .apply-bar {
        container: footer / inline-size;
        flex-shrink: 0;
        bottom: 0;
        z-index: 10;
        margin-top: auto;
        min-height: 3.25rem;
        padding: 0.5rem 0;
        border-top: 1px solid var(--border);
        background: var(--background);
    }
    .footer-actions {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.75rem;
        padding: 0 0.75rem;
    }
    .footer-utility-actions {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.25rem;
    }
    .footer-commit-actions {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: flex-end;
        gap: 0.75rem;
        margin-left: auto;
    }
    @container footer (max-width: 32rem) {
        .footer-actions {
            display: grid;
            grid-template-columns: minmax(0, 1fr);
        }
        .footer-commit-actions {
            margin-left: 0;
        }
        .footer-actions :global(.footer-status) {
            width: 100%;
        }
    }
    @media (max-width: 32rem) {
        .overlay-workspace {
            padding: 1rem;
        }
    }
</style>
