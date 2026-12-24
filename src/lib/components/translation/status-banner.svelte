<script lang="ts">
    import { page } from "$app/state";
    import { Button } from "$lib/components/ui/button/index.ts";
    import { MorphSlot } from "$utils/motion";
    import { app_state, internal_state } from "$lib/stores/state.svelte";
    import { m as msgs } from "$lib/paraglide/messages";
    import X from "@lucide/svelte/icons/x";

    let dismissed_key = $state("");

    const runtime = $derived(internal_state.obj.translation_runtime);
    const enabled = $derived(
        app_state.obj.translation.target_language !== null,
    );
    const issue_status = $derived(
        enabled &&
            (runtime.status === "model_missing" ||
                runtime.status === "same_language" ||
                runtime.status === "paused" ||
                runtime.status === "unavailable")
            ? runtime.status
            : null,
    );
    const notice_key = $derived(
        issue_status
            ? `${issue_status}:${runtime.source_language ?? "auto"}:${runtime.target_language ?? ""}`
            : "",
    );
    const visible = $derived(
        issue_status !== null && notice_key !== dismissed_key,
    );
    const on_settings = $derived(page.url.pathname.startsWith("/settings"));

    const message = $derived.by(() => {
        switch (issue_status) {
            case "model_missing":
                return msgs.translation_banner_model_missing();
            case "same_language":
                return msgs.translation_banner_same_language();
            case "paused":
                return msgs.translation_banner_paused();
            case "unavailable":
                return msgs.translation_banner_unavailable();
            default:
                return "";
        }
    });

    $effect(() => {
        if (!issue_status) {
            dismissed_key = "";
        }
    });
</script>

<MorphSlot
    axis="y"
    open={visible}
    class="shrink-0"
    inert={!visible || undefined}
>
    <div
        role="status"
        class="border-border bg-card flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-3 py-2 text-sm"
        data-translation-status-banner={visible ? issue_status : undefined}
    >
        <span class="text-status-warn min-w-0 flex-1 leading-5">
            {message}
        </span>
        <div class="flex shrink-0 items-center gap-1">
            {#if !on_settings}
                <Button
                    variant="ghost"
                    size="sm"
                    href="/settings#settings-translation"
                    tabindex={visible ? 0 : -1}
                    disabled={!visible}
                >
                    {msgs.translation_banner_open_settings()}
                </Button>
            {/if}
            <Button
                variant="ghost"
                size="icon"
                class="size-8"
                aria-label={msgs.inbound_dismiss()}
                tabindex={visible ? 0 : -1}
                disabled={!visible}
                onclick={() => (dismissed_key = notice_key)}
            >
                <X class="size-4" />
            </Button>
        </div>
    </div>
</MorphSlot>
