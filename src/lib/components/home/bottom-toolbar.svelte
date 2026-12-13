<script lang="ts">
    import { onDestroy } from "svelte";
    import { Button } from "$lib/components/ui/button/index.ts";
    import Plus from "@lucide/svelte/icons/plus";
    import Copy from "@lucide/svelte/icons/copy";
    import Eraser from "@lucide/svelte/icons/eraser";
    import PanelRightClose from "@lucide/svelte/icons/panel-right-close";
    import PanelRightOpen from "@lucide/svelte/icons/panel-right-open";
    import { CheckTrace, IconMorph, IconMorphLayer } from "$utils/motion";
    import { toast } from "svelte-sonner";
    import { showHomeActionError } from "$lib/home-errors";
    import { m as msgs } from "$lib/paraglide/messages";
    import { session, flat_text } from "$lib/stores/session.svelte";
    import { app_state } from "$lib/stores/state.svelte";
    import { session_actions } from "$lib/stores/session-actions.svelte";

    let transcript_empty = $derived(session.segments.length === 0);
    let details_open = $derived(app_state.obj.home_right_rail.open);
    let copied = $state(false);
    let copy_timer: ReturnType<typeof setTimeout> | undefined;

    onDestroy(() => {
        clearTimeout(copy_timer);
    });

    const copy = async () => {
        const text = flat_text(session.segments);
        if (!text) return;
        try {
            await navigator.clipboard.writeText(text);
            copied = true;
            clearTimeout(copy_timer);
            copy_timer = setTimeout(() => {
                copied = false;
            }, 1800);
            toast.success(msgs.home_toolbar_copied());
        } catch (e) {
            showHomeActionError("copy", e);
        }
    };

    const clear_transcript = () => {
        if (transcript_empty) return;
        session.clear_transcript();
    };

    const toggle_details = () => {
        app_state.obj.home_right_rail.open = !details_open;
        app_state.sync();
    };
</script>

<div
    class="border-border bg-background flex min-h-12 shrink-0 flex-wrap items-center gap-1 border-t px-3 py-2"
>
    <Button
        variant="ghost"
        size="sm"
        onclick={copy}
        disabled={transcript_empty}
        class="text-muted-foreground hover:text-foreground px-2"
    >
        <IconMorph class="size-4">
            <IconMorphLayer active={copied} class="text-scrybe">
                <CheckTrace active={copied} class="size-4" />
            </IconMorphLayer>
            <IconMorphLayer active={!copied}>
                <Copy class="size-4" />
            </IconMorphLayer>
        </IconMorph>
        {msgs.home_toolbar_copy()}
    </Button>
    <Button
        variant="ghost"
        size="sm"
        onclick={() => session_actions.reset()}
        disabled={session_actions.stopping}
        aria-busy={session_actions.pending === "reset"}
        class="text-muted-foreground hover:text-foreground px-2"
    >
        <Plus class="size-4" />
        {msgs.home_toolbar_new_session()}
    </Button>
    <Button
        variant="ghost"
        size="sm"
        onclick={clear_transcript}
        disabled={transcript_empty}
        class="text-muted-foreground hover:text-foreground px-2"
    >
        <Eraser class="size-4" />
        {msgs.home_toolbar_clear_transcript()}
    </Button>
    <div class="flex-1"></div>
    <Button
        variant="ghost"
        size="sm"
        id="home-details-toggle"
        onclick={toggle_details}
        aria-pressed={details_open}
        aria-expanded={details_open}
        aria-controls={details_open ? "home-details" : undefined}
        class="text-muted-foreground hover:text-foreground px-2"
    >
        {#if details_open}
            <PanelRightClose class="size-4" />
            {msgs.home_toolbar_close_details()}
        {:else}
            <PanelRightOpen class="size-4" />
            {msgs.home_toolbar_details()}
        {/if}
    </Button>
</div>
