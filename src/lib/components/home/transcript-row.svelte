<script lang="ts">
    import type { TranscriptSegment_Serialize as TranscriptSegment } from "$lib/bindings";
    import { fmt_segment_timestamp } from "$lib/stores/session.svelte";

    interface Props {
        segment: TranscriptSegment;
        partial: boolean;
    }

    let { segment, partial }: Props = $props();

    let start_ms = $derived(segment.items[0]?.start_time ?? 0);
    let text = $derived(segment.items.map((item) => item.text).join(""));
    let translation = $derived(segment.translation?.text?.trim() ?? "");
</script>

<article class="grid grid-cols-[3.5rem_minmax(0,1fr)] gap-4 py-3">
    <time
        class="text-muted-foreground pt-1 font-mono text-xs leading-5 tabular-nums"
    >
        {fmt_segment_timestamp(start_ms)}
    </time>
    <div class="min-w-0">
        <p class="text-foreground text-[0.9375rem] leading-6 break-words">
            {text || " "}
            {#if partial}<span
                    class="text-scrybe animate-caret-blink ml-1 inline-block w-[1ch] motion-reduce:animate-none"
                    aria-hidden="true"
                >
                    ▌
                </span>{/if}
        </p>
        {#if translation}
            <p
                class="border-scrybe/40 text-muted-foreground mt-1.5 border-l-2 pl-2.5 text-sm leading-5 break-words"
                data-transcript-translation
            >
                {translation}
            </p>
        {/if}
    </div>
</article>
