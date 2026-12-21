<script lang="ts">
    import { Label } from "$lib/components/ui/label/index.ts";
    import { Panel } from "$lib/components/ui/panel/index.ts";
    import * as Select from "$lib/components/ui/select/index.ts";
    import AlignButtons from "./align-buttons.svelte";
    import ColorSwatches from "./color-swatches.svelte";
    import IconOption from "./icon-option.svelte";
    import RangeField from "./range-field.svelte";
    import TextOverlay from "./text-overlay.svelte";
    import type {
        OverlayConfig_Serialize as OverlayConfig,
        OverlayStyle_Serialize as OverlayStyle,
    } from "$lib/bindings";
    import { ANCHORS, snapLayout } from "$lib/overlay/placement.js";
    import {
        STYLE_PRESETS,
        BACKGROUND_SWATCHES,
        matchingPreset,
        applyPreset,
        pairedColor,
    } from "$lib/overlay/presets.js";
    import { m as msgs } from "$lib/paraglide/messages";

    let {
        config,
        disabled = false,
        onEdit,
        onStyleChange,
    }: {
        config: OverlayConfig;
        disabled?: boolean;
        onEdit: (next: OverlayConfig) => void;
        onStyleChange: <K extends keyof OverlayStyle>(
            key: K,
            value: OverlayStyle[K],
        ) => void;
    } = $props();

    const preset = $derived(matchingPreset(config.style));
    const clear_after_text = $derived(
        config.clear_after_s === 0
            ? msgs.overlay_clear_after_never()
            : msgs.overlay_clear_after_seconds({
                  seconds: config.clear_after_s,
              }),
    );

    const preset_labels: Record<string, () => string> = {
        classic: msgs.overlay_preset_classic,
        outline: msgs.overlay_preset_outline,
        solid: msgs.overlay_preset_solid,
        light: msgs.overlay_preset_light,
        custom: msgs.overlay_preset_custom,
    };

    const anchor_labels = {
        top_left: msgs.overlay_anchor_top_left,
        top_center: msgs.overlay_anchor_top_center,
        top_right: msgs.overlay_anchor_top_right,
        middle_left: msgs.overlay_anchor_middle_left,
        middle_center: msgs.overlay_anchor_middle_center,
        middle_right: msgs.overlay_anchor_middle_right,
        bottom_left: msgs.overlay_anchor_bottom_left,
        bottom_center: msgs.overlay_anchor_bottom_center,
        bottom_right: msgs.overlay_anchor_bottom_right,
    };
</script>

<Panel as="div" class="mt-5">
    <div class="preset-row">
        <Label for="overlay-preset">{msgs.overlay_preset()}</Label>
        <Select.Root
            type="single"
            value={preset}
            {disabled}
            onValueChange={(value) =>
                onEdit({
                    ...config,
                    style: applyPreset(config.style, value),
                })}
        >
            <Select.Trigger id="overlay-preset" class="w-full sm:w-56">
                {preset_labels[preset]()}
            </Select.Trigger>
            <Select.Content>
                {#if preset === "custom"}
                    <Select.Item
                        value="custom"
                        label={msgs.overlay_preset_custom()}
                        disabled
                    >
                        {msgs.overlay_preset_custom()}
                    </Select.Item>
                {/if}
                {#each STYLE_PRESETS as item}
                    <Select.Item
                        value={item.id}
                        label={preset_labels[item.id]()}
                    >
                        <span class="preset-option">
                            <span>{preset_labels[item.id]()}</span>
                            <span class="preset-sample">
                                <TextOverlay
                                    test_mode
                                    test_text={msgs.overlay_preset_sample()}
                                    style={{
                                        ...config.style,
                                        ...item.style,
                                        font_size: 32,
                                    }}
                                    max_width={400}
                                    scale={0.4}
                                />
                            </span>
                        </span>
                    </Select.Item>
                {/each}
            </Select.Content>
        </Select.Root>
    </div>

    <div class="basic-controls">
        <div>
            <span class="text-muted-foreground mb-2 block text-sm font-normal">
                {msgs.overlay_anchor_label()}
            </span>
            <div
                class="anchor-grid"
                role="group"
                aria-label={msgs.overlay_anchor_label()}
            >
                {#each ANCHORS as anchor, index}
                    <IconOption
                        label={anchor_labels[anchor]()}
                        selected={config.layout.anchor === anchor}
                        {disabled}
                        onclick={() =>
                            onEdit({
                                ...config,
                                layout: snapLayout(
                                    config.canvas,
                                    anchor,
                                    config.layout.max_width,
                                ),
                            })}
                    >
                        <span
                            class="anchor-cell"
                            style:justify-content={[
                                "flex-start",
                                "center",
                                "flex-end",
                            ][index % 3]}
                            style:align-items={[
                                "flex-start",
                                "center",
                                "flex-end",
                            ][Math.floor(index / 3)]}
                        >
                            <span></span>
                        </span>
                    </IconOption>
                {/each}
            </div>
        </div>

        <div class="appearance-controls">
            <div class="flex min-w-0 flex-col gap-2">
                <span class="text-muted-foreground text-sm font-normal">
                    {msgs.overlay_align_label()}
                </span>
                <AlignButtons
                    value={config.style.align}
                    onChange={(value) => onStyleChange("align", value)}
                    {disabled}
                />
            </div>

            <RangeField
                id="overlay-font_size"
                label={msgs.overlay_font_size_label()}
                value={config.style.font_size}
                displayValue={`${config.style.font_size}px`}
                min={16}
                max={96}
                {disabled}
                onValueChange={(value) => onStyleChange("font_size", value)}
            />

            <div class="flex min-w-0 flex-col gap-2">
                <span class="text-muted-foreground text-sm font-normal">
                    {msgs.overlay_background_color_label()}
                </span>
                <ColorSwatches
                    value={config.style.background_color}
                    presets={BACKGROUND_SWATCHES}
                    label={msgs.overlay_background_color_label()}
                    allowCustom={false}
                    {disabled}
                    onChange={(value) =>
                        onEdit({
                            ...config,
                            style: pairedColor(config.style, value),
                        })}
                />
            </div>

            <RangeField
                id="overlay-background_opacity"
                label={msgs.overlay_opacity_label()}
                value={config.style.background_opacity}
                displayValue={`${config.style.background_opacity}%`}
                min={0}
                max={100}
                {disabled}
                onValueChange={(value) =>
                    onStyleChange("background_opacity", value)}
            />
        </div>
    </div>

    <div class="border-border mt-5 border-t pt-5">
        <RangeField
            id="overlay-clear-after"
            label={msgs.overlay_clear_after_label()}
            value={config.clear_after_s}
            displayValue={clear_after_text}
            ariaValuetext={clear_after_text}
            min={0}
            max={30}
            step={2}
            {disabled}
            description={msgs.overlay_clear_after_desc()}
            onValueChange={(value) =>
                onEdit({ ...config, clear_after_s: value })}
        />
    </div>
</Panel>

<style>
    .preset-row {
        display: flex;
        align-items: center;
        gap: 1rem;
        flex-wrap: wrap;
        margin-bottom: 1.25rem;
    }
    .basic-controls {
        display: grid;
        grid-template-columns: auto minmax(0, 1fr);
        gap: 2rem;
    }
    .anchor-grid {
        display: grid;
        grid-template-columns: repeat(3, 2.25rem);
        gap: 0.25rem;
    }
    .anchor-cell {
        display: flex;
        width: 1.125rem;
        height: 1.125rem;
    }
    .anchor-cell span {
        width: 0.5rem;
        height: 0.25rem;
        background: currentColor;
        border-radius: 1px;
    }
    .appearance-controls {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(min(100%, 13rem), 1fr));
        gap: 1.25rem 1.5rem;
        align-items: start;
    }
    .preset-option {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 1rem;
        width: 100%;
        min-height: 2rem;
    }
    .preset-sample {
        display: flex;
        justify-content: center;
        width: 6rem;
        padding: 0.25rem;
        border-radius: 0.25rem;
        background: #55585e;
    }
    @container (max-width: 40rem) {
        .basic-controls {
            grid-template-columns: 1fr;
            gap: 1.25rem;
        }
    }
    @media (max-width: 32rem) {
        .basic-controls {
            grid-template-columns: 1fr;
        }
        .preset-row {
            align-items: stretch;
            flex-direction: column;
            gap: 0.5rem;
        }
    }
</style>
