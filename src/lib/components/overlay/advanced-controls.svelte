<script lang="ts">
    import { Button } from "$lib/components/ui/button/index.ts";
    import { Input } from "$lib/components/ui/input/index.ts";
    import { Label } from "$lib/components/ui/label/index.ts";
    import { Panel } from "$lib/components/ui/panel/index.ts";
    import * as Select from "$lib/components/ui/select/index.ts";
    import Move from "@lucide/svelte/icons/move";
    import Palette from "@lucide/svelte/icons/palette";
    import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
    import ColorSwatches from "./color-swatches.svelte";
    import Disclosure from "./disclosure.svelte";
    import RangeField from "./range-field.svelte";
    import type {
        OverlayConfig_Serialize as OverlayConfig,
        OverlayStyle_Serialize as OverlayStyle,
    } from "$lib/bindings";
    import { clampLayout, defaultLayout } from "$lib/overlay/placement.js";
    import {
        RESOLUTION_PRESETS,
        clampCanvas,
        resolutionPresetId,
    } from "$lib/overlay/layout-math.js";
    import { BACKGROUND_SWATCHES } from "$lib/overlay/presets.js";
    import { m as msgs } from "$lib/paraglide/messages";

    let {
        config,
        disabled = false,
        positionOpen = $bindable(false),
        stylingOpen = $bindable(false),
        guides = $bindable("off"),
        customResolution = $bindable(false),
        onEdit,
        onStyleChange,
    }: {
        config: OverlayConfig;
        disabled?: boolean;
        positionOpen?: boolean;
        stylingOpen?: boolean;
        guides?: string;
        customResolution?: boolean;
        onEdit: (next: OverlayConfig) => void;
        onStyleChange: <K extends keyof OverlayStyle>(
            key: K,
            value: OverlayStyle[K],
        ) => void;
    } = $props();

    const resolution = $derived(
        customResolution ? "custom" : resolutionPresetId(config.canvas),
    );

    const guide_options = [
        { id: "off", label: msgs.overlay_safe_zone_off },
        { id: "rule_of_thirds", label: msgs.overlay_safe_zone_rule },
        { id: "lower_third", label: msgs.overlay_safe_zone_lower },
    ];

    const layout_fields = [
        { key: "max_width" as const, label: msgs.overlay_max_width },
        { key: "x" as const, label: msgs.overlay_anchor_x },
        { key: "y" as const, label: msgs.overlay_anchor_y },
    ];

    const padding_options = [
        { id: "none", label: msgs.overlay_padding_none },
        { id: "normal", label: msgs.overlay_padding_normal },
        { id: "large", label: msgs.overlay_padding_large },
    ];

    function updateLayout(key: "x" | "y" | "max_width", value: number) {
        onEdit({
            ...config,
            layout: clampLayout(
                { ...config.layout, [key]: value },
                config.canvas,
            ),
        });
    }

    function updateCanvas(width: number, height: number) {
        const next = clampCanvas({ width, height });
        onEdit({
            ...config,
            canvas: next,
            layout: clampLayout(config.layout, next),
        });
    }
</script>

<Panel as="div" class="advanced-controls mt-6 overflow-hidden py-0 sm:py-0">
    <Disclosure
        id="overlay-position-toggle"
        title={msgs.overlay_position_heading()}
        icon={Move}
        bind:open={positionOpen}
    >
        <p class="text-muted-foreground text-sm leading-5">
            {msgs.overlay_layout_help()}
        </p>
        <div class="settings-grid">
            <div class="flex min-w-0 flex-col gap-2">
                <Label for="overlay-resolution">
                    {msgs.overlay_canvas_label()}
                </Label>
                <Select.Root
                    type="single"
                    value={resolution}
                    {disabled}
                    onValueChange={(value) => {
                        customResolution = value === "custom";
                        const item = RESOLUTION_PRESETS.find(
                            (p) => p.id === value,
                        );
                        if (item && !customResolution)
                            updateCanvas(item.width, item.height);
                    }}
                >
                    <Select.Trigger id="overlay-resolution">
                        {resolution === "custom"
                            ? msgs.overlay_resolution_custom()
                            : RESOLUTION_PRESETS.find(
                                  (p) => p.id === resolution,
                              )?.label}
                    </Select.Trigger>
                    <Select.Content>
                        {#each RESOLUTION_PRESETS as item}
                            <Select.Item
                                value={item.id}
                                label={item.id === "custom"
                                    ? msgs.overlay_resolution_custom()
                                    : item.label}
                            >
                                {item.id === "custom"
                                    ? msgs.overlay_resolution_custom()
                                    : item.label}
                            </Select.Item>
                        {/each}
                    </Select.Content>
                </Select.Root>
            </div>

            <div class="flex min-w-0 flex-col gap-2">
                <Label for="overlay-guides">
                    {msgs.overlay_safe_zone_label()}
                </Label>
                <Select.Root type="single" bind:value={guides}>
                    <Select.Trigger id="overlay-guides">
                        {guides === "off"
                            ? msgs.overlay_safe_zone_off()
                            : guides === "lower_third"
                              ? msgs.overlay_safe_zone_lower()
                              : msgs.overlay_safe_zone_rule()}
                    </Select.Trigger>
                    <Select.Content>
                        {#each guide_options as item}
                            <Select.Item value={item.id} label={item.label()}>
                                {item.label()}
                            </Select.Item>
                        {/each}
                    </Select.Content>
                </Select.Root>
            </div>

            {#if resolution === "custom"}
                <div class="flex min-w-0 flex-col gap-2">
                    <Label for="overlay-canvas-width">
                        {msgs.overlay_custom_width()}
                    </Label>
                    <Input
                        id="overlay-canvas-width"
                        type="number"
                        min={200}
                        value={config.canvas.width}
                        {disabled}
                        oninput={(event) =>
                            updateCanvas(
                                Number(event.currentTarget.value),
                                config.canvas.height,
                            )}
                    />
                </div>
                <div class="flex min-w-0 flex-col gap-2">
                    <Label for="overlay-canvas-height">
                        {msgs.overlay_custom_height()}
                    </Label>
                    <Input
                        id="overlay-canvas-height"
                        type="number"
                        min={60}
                        value={config.canvas.height}
                        {disabled}
                        oninput={(event) =>
                            updateCanvas(
                                config.canvas.width,
                                Number(event.currentTarget.value),
                            )}
                    />
                </div>
            {/if}

            {#each layout_fields as item}
                <div class="flex min-w-0 flex-col gap-2">
                    <Label for={`overlay-layout-${item.key}`}>
                        {item.label()}
                        <span class="text-muted-foreground font-mono text-xs">
                            px
                        </span>
                    </Label>
                    <Input
                        id={`overlay-layout-${item.key}`}
                        type="number"
                        value={config.layout[item.key]}
                        {disabled}
                        oninput={(event) =>
                            updateLayout(
                                item.key,
                                Number(event.currentTarget.value),
                            )}
                    />
                </div>
            {/each}
        </div>
        <Button
            variant="ghost"
            size="sm"
            class="w-fit"
            {disabled}
            onclick={() =>
                onEdit({
                    ...config,
                    layout: defaultLayout(config.canvas),
                })}
        >
            <RotateCcw class="size-4" />{msgs.overlay_reset_position()}
        </Button>
    </Disclosure>

    <Disclosure
        id="overlay-styling-toggle"
        title={msgs.overlay_more_styling()}
        icon={Palette}
        bind:open={stylingOpen}
    >
        <div class="settings-grid">
            <div class="flex min-w-0 flex-col gap-2">
                <span class="text-muted-foreground text-sm font-normal">
                    {msgs.overlay_text_color_label()}
                </span>
                <ColorSwatches
                    value={config.style.text_color}
                    presets={["#ffffff", "#000000", "#e98963"]}
                    customLabel={msgs.overlay_text_color_label()}
                    {disabled}
                    onChange={(value) => onStyleChange("text_color", value)}
                />
            </div>

            <div class="flex min-w-0 flex-col gap-2">
                <span class="text-muted-foreground text-sm font-normal">
                    {msgs.overlay_background_color_label()}
                </span>
                <ColorSwatches
                    value={config.style.background_color}
                    presets={BACKGROUND_SWATCHES}
                    customLabel={msgs.overlay_background_color_label()}
                    {disabled}
                    onChange={(value) =>
                        onStyleChange("background_color", value)}
                />
            </div>

            <RangeField
                id="overlay-stroke_width"
                label={msgs.overlay_outline_width_label()}
                value={config.style.stroke_width}
                displayValue={`${config.style.stroke_width}px`}
                min={0}
                max={12}
                {disabled}
                onValueChange={(value) => onStyleChange("stroke_width", value)}
            />

            <div class="flex min-w-0 flex-col gap-2">
                <span class="text-muted-foreground text-sm font-normal">
                    {msgs.overlay_outline_color_label()}
                </span>
                <ColorSwatches
                    value={config.style.stroke_color}
                    presets={["#000000", "#ffffff", "#e98963"]}
                    customLabel={msgs.overlay_outline_color_label()}
                    {disabled}
                    onChange={(value) => onStyleChange("stroke_color", value)}
                />
            </div>

            <RangeField
                id="overlay-border_radius"
                label={msgs.overlay_corner_label()}
                value={config.style.border_radius}
                displayValue={`${config.style.border_radius}px`}
                min={0}
                max={64}
                {disabled}
                onValueChange={(value) => onStyleChange("border_radius", value)}
            />

            <div class="flex min-w-0 flex-col gap-2">
                <Label for="overlay-padding">
                    {msgs.overlay_padding_label()}
                </Label>
                <Select.Root
                    type="single"
                    value={config.style.padding}
                    {disabled}
                    onValueChange={(value) =>
                        onStyleChange(
                            "padding",
                            value as OverlayStyle["padding"],
                        )}
                >
                    <Select.Trigger id="overlay-padding">
                        {config.style.padding === "none"
                            ? msgs.overlay_padding_none()
                            : config.style.padding === "large"
                              ? msgs.overlay_padding_large()
                              : msgs.overlay_padding_normal()}
                    </Select.Trigger>
                    <Select.Content>
                        {#each padding_options as item}
                            <Select.Item value={item.id} label={item.label()}>
                                {item.label()}
                            </Select.Item>
                        {/each}
                    </Select.Content>
                </Select.Root>
            </div>
        </div>
    </Disclosure>
</Panel>

<style>
    .settings-grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(min(100%, 13rem), 1fr));
        gap: 1.25rem 1.5rem;
        align-items: start;
    }
    @media (max-width: 32rem) {
        .settings-grid {
            grid-template-columns: 1fr;
        }
    }
</style>
