<script lang="ts">
    import { Button } from "$lib/components/ui/button/index.ts";
    import { Input } from "$lib/components/ui/input/index.ts";
    import { Label } from "$lib/components/ui/label/index.ts";
    import * as Sheet from "$lib/components/ui/sheet/index.ts";
    import type { OverlayCanvas_Serialize as OverlayCanvas } from "$lib/bindings";
    import { overlay_test } from "$lib/stores/overlay-editor.svelte";
    import { m as msgs } from "$lib/paraglide/messages";

    let {
        open = $bindable(false),
        url,
        copied,
        canvas,
        dirty,
        disabled,
        testBusy,
        sampleText,
        onCopyUrl,
        onSampleTextChange,
        onToggleTest,
    }: {
        open?: boolean;
        url: string;
        copied: boolean;
        canvas: OverlayCanvas;
        dirty: boolean;
        disabled: boolean;
        testBusy: boolean;
        sampleText: string;
        onCopyUrl: () => void;
        onSampleTextChange: (value: string) => void;
        onToggleTest: (testing: boolean) => void;
    } = $props();

    let now = $state(Date.now());
    $effect(() => {
        if (overlay_test.obj.config === null) return;
        now = Date.now();
        const timer = setInterval(() => (now = Date.now()), 200);
        return () => clearInterval(timer);
    });

    const testing = $derived(
        overlay_test.obj.config !== null &&
            overlay_test.obj.expires_at_ms > now,
    );
    const remaining = $derived(
        Math.max(0, Math.ceil((overlay_test.obj.expires_at_ms - now) / 1000)),
    );
</script>

<Sheet.Root bind:open>
    <Sheet.Content class="flex w-full flex-col overflow-y-auto sm:max-w-lg">
        <Sheet.Header class="pr-8">
            <Sheet.Title>{msgs.overlay_setup()}</Sheet.Title>
            <Sheet.Description>{msgs.overlay_setup_intro()}</Sheet.Description>
        </Sheet.Header>
        <ol class="setup-steps">
            <li>{msgs.overlay_setup_step1()}</li>
            <li>
                {msgs.overlay_setup_step2()}
                <div class="my-3 flex flex-wrap gap-2">
                    <code
                        class="rounded-md border p-2 text-xs break-all select-all"
                    >
                        {url}
                    </code>
                    <Button variant="outline" size="sm" onclick={onCopyUrl}>
                        {copied
                            ? msgs.overlay_url_copied()
                            : msgs.overlay_copy_url()}
                    </Button>
                </div>
            </li>
            <li>
                {msgs.overlay_setup_step3()}
                <p class="mt-3 font-mono text-sm">
                    {canvas.width} × {canvas.height}
                </p>
                {#if dirty}
                    <p class="text-muted-foreground mt-2 text-xs leading-5">
                        {msgs.overlay_setup_draft_dimensions()}
                    </p>
                {/if}
            </li>
            <li>{msgs.overlay_setup_step4()}</li>
        </ol>
        <section class="border-border grid gap-3 border-t pt-4">
            <Label for="overlay-test-text">
                {msgs.overlay_test_text_label()}
            </Label>
            <Input
                id="overlay-test-text"
                value={sampleText}
                oninput={(event) =>
                    onSampleTextChange(event.currentTarget.value)}
            />
            <p class="text-muted-foreground text-sm leading-5">
                {msgs.overlay_test_help()}
            </p>
            <Button
                id="overlay-test"
                variant="outline"
                size="sm"
                class="w-fit"
                disabled={disabled ||
                    testBusy ||
                    (!testing && !sampleText.trim())}
                onclick={() => onToggleTest(testing)}
            >
                {testing
                    ? msgs.overlay_stop_test()
                    : dirty
                      ? msgs.overlay_test_changes()
                      : msgs.overlay_test()}
            </Button>
            {#if testing}
                <p class="text-muted-foreground text-xs">
                    {msgs.overlay_testing({ seconds: remaining })}
                </p>
            {/if}
        </section>
        <section class="border-border mt-2 border-t pt-4">
            <h2 class="text-sm font-medium">
                {msgs.overlay_troubleshooting()}
            </h2>
            <p class="text-muted-foreground mt-2 text-sm leading-6">
                {msgs.overlay_troubleshooting_body()}
            </p>
        </section>
    </Sheet.Content>
</Sheet.Root>

<style>
    .setup-steps {
        display: flex;
        flex-direction: column;
        gap: 1.25rem;
        padding-left: 1.25rem;
        list-style: decimal;
        font-size: 0.875rem;
        line-height: 1.5;
    }
</style>
