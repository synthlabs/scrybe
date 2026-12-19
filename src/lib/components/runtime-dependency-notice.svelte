<script lang="ts">
    import { notifyError } from "$lib/errors";
    import { m as msgs } from "$lib/paraglide/messages";
    import { internal_state } from "$lib/stores/state.svelte";

    let last_notice_key = $state("");

    $effect(() => {
        const runtime = internal_state.obj.asr_runtime;
        const notice_key = `${runtime.status}:${runtime.reason}`;

        if (
            notice_key === last_notice_key ||
            runtime.status !== "unavailable"
        ) {
            return;
        }

        last_notice_key = notice_key;
        notifyError(runtime.reason || msgs.runtime_unavailable(), {
            source: "runtime.unavailable",
            title: msgs.inbound_runtime_title,
            recovery: msgs.inbound_runtime_help,
        });
    });
</script>
