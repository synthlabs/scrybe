<script lang="ts">
    import { m as msgs } from "$lib/paraglide/messages";
    import { internal_state } from "$lib/stores/state.svelte";

    let starting = $derived(internal_state.obj.transcribe_starting);
    let listening = $derived(internal_state.obj.transcribe_running);
    let state = $derived(
        listening ? "listening" : starting ? "starting" : "idle",
    );
</script>

<div
    role="status"
    data-status-pill={state}
    class="text-muted-foreground flex items-center gap-2 text-sm font-medium"
>
    <span class="relative flex size-2 items-center justify-center">
        <span
            class={[
                "absolute inline-flex size-2 rounded-full transition-opacity duration-(--scrybe-duration-standard) motion-reduce:animate-none",
                listening
                    ? "bg-status-live/35 animate-scrybe-pulse opacity-100"
                    : starting
                      ? "bg-status-warn/35 animate-scrybe-pulse opacity-100"
                      : "opacity-0",
            ]}
            aria-hidden="true"
        ></span>
        <span
            class={[
                "relative inline-flex size-2 rounded-full transition-colors duration-(--scrybe-duration-standard)",
                listening
                    ? "bg-status-live"
                    : starting
                      ? "bg-status-warn"
                      : "bg-status-idle",
            ]}
        ></span>
    </span>
    <span>
        {starting
            ? msgs.header_status_starting()
            : listening
              ? msgs.header_status_listening()
              : msgs.header_status_idle()}
    </span>
</div>
