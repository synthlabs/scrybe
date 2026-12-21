<script lang="ts">
    import { Label } from "$lib/components/ui/label/index.ts";
    import { Slider } from "$lib/components/ui/slider/index.ts";

    let {
        id,
        label,
        value,
        displayValue,
        min,
        max,
        step = 1,
        disabled = false,
        ariaValuetext,
        description,
        onValueChange,
    }: {
        id: string;
        label: string;
        value: number;
        displayValue: string;
        min: number;
        max: number;
        step?: number;
        disabled?: boolean;
        ariaValuetext?: string;
        description?: string;
        onValueChange: (value: number) => void;
    } = $props();
</script>

<div class="flex min-w-0 flex-col gap-2">
    <Label
        for={id}
        class="text-muted-foreground flex flex-wrap items-baseline justify-between gap-x-2 gap-y-1 text-sm leading-normal font-normal"
    >
        <span>{label}</span>
        <span class="text-muted-foreground font-mono text-xs">
            {displayValue}
        </span>
    </Label>
    <Slider
        {id}
        type="single"
        aria-label={label}
        aria-valuetext={ariaValuetext}
        {value}
        {min}
        {max}
        {step}
        {disabled}
        {onValueChange}
    />
    {#if description}
        <p class="text-muted-foreground text-sm leading-5">{description}</p>
    {/if}
</div>
