<script lang="ts">
    import * as Sidebar from "$lib/components/ui/sidebar/index.ts";
    import { page } from "$app/state";
    import { onDestroy, tick } from "svelte";
    import { isActiveNavPath } from "$lib/navigation";
    import { ActiveIndicator } from "$utils/motion";

    const isActivePath = (current: string): boolean => {
        return isActiveNavPath(page.url.pathname, current);
    };

    let {
        items,
    }: {
        items: {
            title: string;
            url: string;
            // eslint-disable-next-line @typescript-eslint/no-explicit-any
            icon: any;
        }[];
    } = $props();

    let activeUrl = $derived(
        items.find((item) => isActivePath(item.url))?.url ?? null,
    );
    let group: HTMLElement | null = $state(null);
    const indicator = new ActiveIndicator();

    function findActiveLink(): HTMLElement | null {
        return (
            group?.querySelector<HTMLElement>('[aria-current="page"]') ?? null
        );
    }

    $effect(() => {
        const key = activeUrl;
        void items;
        let cancelled = false;
        tick().then(() => {
            if (!cancelled) {
                indicator.sync(group, key, findActiveLink());
            }
        });
        return () => {
            cancelled = true;
        };
    });

    $effect(() => {
        if (!group) return;
        const container = group;
        const observer = new ResizeObserver(() => {
            indicator.snap(container, activeUrl, findActiveLink());
        });
        observer.observe(container);
        for (const item of container.querySelectorAll("a")) {
            observer.observe(item);
        }
        return () => observer.disconnect();
    });

    onDestroy(() => {
        indicator.dispose();
    });
</script>

<Sidebar.Group bind:ref={group} class="relative p-1">
    <div
        class="nav-active-indicator-track"
        data-sidebar-active-indicator
        data-state={indicator.visible ? "visible" : "hidden"}
        data-sliding={indicator.sliding ? "true" : "false"}
        style:transform={`translateY(${indicator.top}px)`}
        style:height={`${indicator.height}px`}
        aria-hidden="true"
    >
        <span
            class="nav-active-indicator"
            data-sidebar-active-indicator-bar
            data-visible={indicator.visible ? "true" : "false"}
            data-animate-presence={indicator.animatePresence ? "true" : "false"}
        ></span>
    </div>
    <Sidebar.Menu>
        {#each items as item (item.url)}
            {@const active = isActivePath(item.url)}
            <Sidebar.MenuItem data-active={active}>
                <Sidebar.MenuButton
                    isActive={active}
                    class="text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:ring-offset-sidebar data-[active=true]:text-muted-foreground data-[active=true]:hover:bg-accent data-[active=true]:hover:text-foreground data-[active=true]:[&>svg]:text-scrybe h-auto min-h-8 min-w-8 overflow-hidden rounded-md px-2 py-1 text-sm font-normal transition-none group-data-[collapsible=icon]:h-auto! group-data-[collapsible=icon]:w-full! group-data-[collapsible=icon]:py-1! focus-visible:ring-offset-2 data-[active=true]:bg-transparent data-[active=true]:font-normal data-[active=true]:shadow-none [&>svg]:size-4"
                >
                    {#snippet tooltipContent()}
                        {item.title}
                    {/snippet}
                    {#snippet child({ props })}
                        <a
                            href={item.url}
                            {...props}
                            aria-current={active ? "page" : undefined}
                        >
                            <item.icon />
                            <span
                                class="nav-label block shrink-0 wrap-break-word whitespace-normal opacity-100 transition-opacity duration-(--scrybe-duration-standard) ease-linear group-data-[collapsible=icon]:opacity-0"
                            >
                                {item.title}
                            </span>
                        </a>
                    {/snippet}
                </Sidebar.MenuButton>
            </Sidebar.MenuItem>
        {/each}
    </Sidebar.Menu>
</Sidebar.Group>

<style>
    .nav-label {
        /* Lay out text at expanded width while the row clips its reveal. */
        width: calc(var(--sidebar-width) - 3.5rem - 1px);
    }

    .nav-active-indicator-track {
        position: absolute;
        top: 0;
        left: -0.25rem;
        width: 0.125rem;
        pointer-events: none;
        will-change: transform;
        transition: none;
    }

    .nav-active-indicator-track[data-sliding="true"] {
        transition:
            transform var(--scrybe-duration-glide) var(--scrybe-ease-glide),
            height var(--scrybe-duration-glide) var(--scrybe-ease-glide);
    }

    .nav-active-indicator {
        display: block;
        width: 100%;
        height: 100%;
        background: var(--c-scrybe);
        transform-origin: center;
        transform: scaleY(0.35);
        opacity: 0;
        transition: none;
    }

    .nav-active-indicator[data-animate-presence="true"] {
        transition:
            opacity var(--scrybe-duration-standard) ease-out,
            transform var(--scrybe-duration-standard) ease-out;
    }

    .nav-active-indicator[data-visible="true"] {
        transform: scaleY(1);
        opacity: 1;
    }

    @media (prefers-reduced-motion: reduce) {
        .nav-active-indicator-track[data-sliding="true"],
        .nav-active-indicator[data-animate-presence="true"] {
            transition: none;
        }
    }
</style>
