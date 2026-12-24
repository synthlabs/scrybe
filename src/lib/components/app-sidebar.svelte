<script lang="ts">
    import NavMain from "$lib/components/nav-main.svelte";
    import { Button } from "$lib/components/ui/button/index.ts";
    import * as Sidebar from "$lib/components/ui/sidebar/index.ts";
    import {
        LanguageController,
        LanguageSwitcher,
    } from "@synthlabs/i18n/svelte";
    import * as paraglideRuntime from "$lib/paraglide/runtime";
    import { m as msgs } from "$lib/paraglide/messages";
    import { isActiveNavPath } from "$lib/navigation";
    import { page } from "$app/state";
    import LifeBuoy from "@lucide/svelte/icons/life-buoy";
    import * as Tooltip from "$lib/components/ui/tooltip/index.ts";

    interface NavItem {
        title: string;
        url: string;
        icon: any;
    }
    interface Props {
        ref?: any;
        navMain: NavItem[];
        side?: "left" | "right";
        variant?: "sidebar" | "floating" | "inset";
        collapsible?: "offcanvas" | "icon" | "none";
        triggerDisabled?: boolean;
    }

    let {
        ref = $bindable(null),
        navMain,
        variant,
        triggerDisabled = false,
        ...restProps
    }: Props = $props();

    const language = new LanguageController(paraglideRuntime);
    const sidebar = Sidebar.useSidebar();
    let desktopCollapsed = $derived(
        !sidebar.isMobile && sidebar.state === "collapsed",
    );
    let activeRouteTitle = $derived.by(() => {
        const matched = navMain.find((item) =>
            isActiveNavPath(page.url.pathname, item.url),
        );
        if (matched) return matched.title;
        if (isActiveNavPath(page.url.pathname, "/about")) {
            return msgs.sidebar_about();
        }
        return msgs.sidebar_home();
    });
    const localeLabels: Record<string, string> = {
        en: msgs.locale_label_en(),
        ru: msgs.locale_label_ru(),
    };
</script>

<Sidebar.Root bind:ref {variant} panelClass="bg-card" {...restProps}>
    <Sidebar.Header class="h-12 shrink-0 flex-row items-center gap-0 px-2 py-0">
        <div
            class="min-w-0 flex-1 overflow-hidden pr-2 pl-1 opacity-100 transition-[opacity,padding] duration-(--scrybe-duration-standard) ease-linear group-data-[collapsible=icon]:px-0 group-data-[collapsible=icon]:opacity-0"
        >
            <h1
                data-sidebar="route-heading"
                title={activeRouteTitle}
                class="text-foreground truncate text-sm font-semibold tracking-[-0.01em] whitespace-nowrap"
            >
                {activeRouteTitle}
            </h1>
        </div>
        <Sidebar.Trigger
            class="text-muted-foreground shrink-0"
            disabled={triggerDisabled}
        />
    </Sidebar.Header>
    <Sidebar.Content class="px-1">
        <NavMain items={navMain} />
    </Sidebar.Content>
    <Sidebar.Footer
        class="max-h-16 overflow-visible p-3 opacity-100 transition-[max-height,opacity,padding] duration-(--scrybe-duration-standard) ease-linear group-data-[collapsible=icon]:max-h-0 group-data-[collapsible=icon]:overflow-hidden group-data-[collapsible=icon]:p-0 group-data-[collapsible=icon]:opacity-0"
        aria-hidden={desktopCollapsed}
        inert={desktopCollapsed}
    >
        <div class="flex items-center justify-between gap-2">
            <LanguageSwitcher
                controller={language}
                labels={localeLabels}
                accentColor="var(--c-scrybe)"
            />
            <Tooltip.Root>
                <Tooltip.Trigger>
                    {#snippet child({ props })}
                        <Button
                            {...props}
                            variant="ghost"
                            size="icon"
                            href="/about"
                            aria-label={msgs.sidebar_about()}
                            aria-current={page.url.pathname === "/about"
                                ? "page"
                                : undefined}
                            data-active={page.url.pathname === "/about"}
                            class="text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:ring-sidebar-ring data-[active=true]:text-scrybe data-[active=true]:hover:text-scrybe focus-visible:ring-offset-sidebar inline-flex size-8 shrink-0 items-center justify-center rounded-md transition-colors duration-(--scrybe-duration-fast) focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:outline-none"
                        >
                            <LifeBuoy class="size-4" />
                        </Button>
                    {/snippet}
                </Tooltip.Trigger>
                <Tooltip.Content side="right">
                    {msgs.sidebar_about()}
                </Tooltip.Content>
            </Tooltip.Root>
        </div>
    </Sidebar.Footer>
</Sidebar.Root>
