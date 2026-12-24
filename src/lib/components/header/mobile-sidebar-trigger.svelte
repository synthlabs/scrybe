<script lang="ts">
    import * as Sidebar from "$lib/components/ui/sidebar/index.ts";

    let { disabled = false }: { disabled?: boolean } = $props();
    const sidebar = Sidebar.useSidebar();
</script>

{#if sidebar.isMobile}
    <Sidebar.Trigger class="text-muted-foreground" {disabled} />
{/if}
