<script lang="ts">
    import { untrack, type Snippet } from "svelte";
    import { MediaQuery } from "svelte/reactivity";

    let { positioning, children }: { positioning: boolean; children: Snippet } =
        $props();
    let frame: HTMLDivElement | undefined = $state();
    let content: HTMLDivElement | undefined = $state();
    const reduced_motion = new MediaQuery("(prefers-reduced-motion: reduce)");
    const preview_resize_duration_ms = 250;
    let previous: boolean | undefined;
    let from_height: number | undefined;
    let animation: Animation | undefined;

    function cancel() {
        animation?.cancel();
        animation = undefined;
    }

    $effect.pre(() => {
        const next = positioning;
        if (!frame || previous === undefined) {
            previous = next;
            return;
        }
        if (previous === next) return;
        previous = next;
        from_height = untrack(() => reduced_motion.current)
            ? undefined
            : frame.getBoundingClientRect().height;
        cancel();
    });

    $effect(() => {
        positioning;
        const from = from_height;
        from_height = undefined;
        if (
            from === undefined ||
            !frame ||
            !content ||
            untrack(() => reduced_motion.current)
        )
            return;
        const to = content.getBoundingClientRect().height;
        if (Math.abs(to - from) < 0.5) return;
        const current = frame.animate(
            [{ height: `${from}px` }, { height: `${to}px` }],
            {
                duration: preview_resize_duration_ms,
                easing: "cubic-bezier(0, 0, 0.2, 1)",
            },
        );
        animation = current;
        current.onfinish = () => {
            if (animation === current) animation = undefined;
        };
    });

    $effect(() => {
        if (reduced_motion.current) cancel();
        return cancel;
    });
</script>

<div bind:this={frame} class="preview-frame" data-preview-frame>
    <div bind:this={content} class="flow-root" data-preview-content>
        {@render children()}
    </div>
</div>

<style>
    .preview-frame {
        position: relative;
        overflow: hidden;
        border-radius: var(--scrybe-radius-panel);
        background: conic-gradient(
                #55585e 0 25%,
                #4b4e54 0 50%,
                #55585e 0 75%,
                #4b4e54 0
            )
            0 0 / 2rem 2rem;
    }
    .preview-frame::after {
        content: "";
        position: absolute;
        inset: 0;
        border: 1px solid var(--border);
        border-radius: inherit;
        pointer-events: none;
    }
</style>
