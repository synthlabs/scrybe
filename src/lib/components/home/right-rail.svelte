<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import type { Action } from "svelte/action";
    import { MediaQuery } from "svelte/reactivity";
    import * as Collapsible from "$lib/components/ui/collapsible/index.ts";
    import * as Sheet from "$lib/components/ui/sheet/index.ts";
    import { Button } from "$lib/components/ui/button/index.ts";
    import SectionHelp from "./section-help.svelte";
    import ChevronDown from "@lucide/svelte/icons/chevron-down";
    import {
        session,
        fmt_duration,
        fmt_started,
    } from "$lib/stores/session.svelte";
    import {
        app_state,
        audio_metrics,
        gate_telemetry,
    } from "$lib/stores/state.svelte";
    import type {
        GateEvaluationTelemetryEntry_Serialize as GateEvaluationTelemetryEntry,
        SegmentSuppressionReason,
    } from "$lib/bindings";
    import { m as msgs } from "$lib/paraglide/messages";

    type DetailSection = "audio_metrics" | "gate";

    let now = $state(Date.now());
    let interval: ReturnType<typeof setInterval> | null = null;
    const wide_layout = new MediaQuery("(min-width: 1024px)");

    onMount(() => {
        interval = setInterval(() => {
            now = Date.now();
        }, 1000);
    });

    onDestroy(() => {
        if (interval) clearInterval(interval);
    });

    let elapsed = $derived(
        session.started_at !== null ? now - session.started_at : 0,
    );
    let details_open = $derived(app_state.obj.home_right_rail.open);
    let show_audio_metrics = $derived(
        app_state.obj.home_right_rail.audio_metrics,
    );
    let show_gate = $derived(app_state.obj.home_right_rail.gate);

    let stats = $derived([
        {
            label: msgs.home_rail_started(),
            value: fmt_started(session.started_at),
        },
        {
            label: msgs.home_rail_duration(),
            value: fmt_duration(elapsed),
        },
        {
            label: msgs.home_rail_segments(),
            value: String(session.segments.length),
        },
        {
            label: msgs.home_rail_words(),
            value: String(session.word_count),
        },
    ]);

    let has_inference = $derived(audio_metrics.obj.inference_sample_count > 0);
    let has_vad = $derived(audio_metrics.obj.vad_total_evaluations > 0);

    let audio_stats = $derived([
        {
            label: msgs.home_rail_inference(),
            help: msgs.home_help_inference(),
            value: format_metric_ms(
                audio_metrics.obj.last_inference_ms,
                !has_inference,
            ),
        },
        {
            label: msgs.home_rail_rms(),
            help: msgs.home_help_rms(),
            value: format_rms(audio_metrics.obj.input_rms),
        },
        {
            label: msgs.home_rail_vad(),
            help: msgs.home_help_vad(),
            value: format_metric_ms(audio_metrics.obj.last_vad_ms, !has_vad),
        },
        {
            label: msgs.home_rail_vad_skip_rate(),
            help: msgs.home_help_vad_skip_rate(),
            value: format_percent(audio_metrics.obj.vad_skip_rate, !has_vad),
        },
        {
            label: msgs.home_rail_vad_speech_ratio(),
            help: msgs.home_help_vad_speech_ratio(),
            value: format_percent(audio_metrics.obj.vad_speech_ratio, !has_vad),
        },
    ]);

    let inference_distribution_stats = $derived([
        {
            label: msgs.home_rail_inference_deviation(),
            value: format_metric_ms(
                audio_metrics.obj.inference_std_dev_ms,
                !has_inference,
            ),
        },
        {
            label: msgs.home_rail_inference_p90(),
            value: format_metric_ms(
                audio_metrics.obj.inference_p90_ms,
                !has_inference,
            ),
        },
        {
            label: msgs.home_rail_inference_p95(),
            value: format_metric_ms(
                audio_metrics.obj.inference_p95_ms,
                !has_inference,
            ),
        },
        {
            label: msgs.home_rail_inference_p99(),
            value: format_metric_ms(
                audio_metrics.obj.inference_p99_ms,
                !has_inference,
            ),
        },
    ]);

    let latest_gate_entries = $derived(
        gate_telemetry.obj.entries.slice(-12).reverse(),
    );

    const fit_gate_entries: Action<
        HTMLOListElement,
        GateEvaluationTelemetryEntry[]
    > = (list) => {
        const viewport = list.closest<HTMLElement>("[data-details-scroll]");
        if (!viewport) return;
        let frame = 0;

        const fit = () => {
            frame = 0;
            if (!list.parentElement?.getClientRects().length) return;
            list.hidden = false;
            const rows = Array.from(list.children) as HTMLElement[];
            for (const row of rows) row.hidden = false;

            const bottom =
                viewport.getBoundingClientRect().bottom -
                viewport.scrollTop -
                parseFloat(getComputedStyle(list).paddingBottom);
            const first_overflow = rows.findIndex(
                (row) => row.getBoundingClientRect().bottom > bottom,
            );
            const count = first_overflow === -1 ? rows.length : first_overflow;
            rows.forEach((row, index) => {
                row.hidden = index >= count;
            });
            list.hidden = count === 0;
        };

        function schedule_fit() {
            if (!frame) frame = requestAnimationFrame(fit);
        }

        const observer = new ResizeObserver(schedule_fit);
        observer.observe(viewport);
        for (const section of viewport.children) observer.observe(section);
        schedule_fit();

        return {
            update: schedule_fit,
            destroy() {
                observer.disconnect();
                cancelAnimationFrame(frame);
            },
        };
    };

    let audio_help = $derived([
        ...audio_stats.map((stat) => ({
            label: stat.label,
            description: stat.help,
        })),
        {
            label: msgs.home_help_inference_deviation_label(),
            description: msgs.home_help_inference_deviation(),
        },
        {
            label: `${msgs.home_rail_inference_p90()} / ${msgs.home_rail_inference_p95()} / ${msgs.home_rail_inference_p99()}`,
            description: msgs.home_help_inference_percentiles(),
        },
    ]);

    let gate_help = $derived([
        {
            label: msgs.home_help_gate_seq_label(),
            description: msgs.home_help_gate_seq(),
        },
        {
            label: msgs.home_rail_gate_decision(),
            description: msgs.home_help_gate_decision(),
        },
        {
            label: msgs.home_rail_gate_words(),
            description: msgs.home_help_gate_words(),
        },
        {
            label: msgs.home_help_gate_distance_label(),
            description: msgs.home_help_gate_distance(),
        },
        {
            label: msgs.home_help_gate_time_label(),
            description: msgs.home_help_gate_time(),
        },
    ]);

    function set_details_open(open: boolean) {
        app_state.obj.home_right_rail.open = open;
        app_state.sync();
    }

    function set_section_open(section: DetailSection, open: boolean) {
        app_state.obj.home_right_rail[section] = open;
        app_state.sync();
    }

    function format_ms(ms: number | null) {
        if (ms === null) return "-";
        return ms < 10 ? ms.toFixed(1) : ms.toFixed(0);
    }

    function format_metric_ms(ms: number | null, empty = false) {
        if (empty || ms === null || !Number.isFinite(ms)) return "-";
        return `${format_ms(ms)} ms`;
    }

    function format_rms(value: number | null) {
        if (value === null || !Number.isFinite(value) || value <= 0) return "0.000";
        return value < 1 ? value.toFixed(3) : value.toFixed(2);
    }

    function format_percent(value: number | null, empty = false) {
        if (empty || value === null || !Number.isFinite(value)) return "-";
        return `${Math.round(value * 100)}%`;
    }

    function format_distance(entry: GateEvaluationTelemetryEntry) {
        if (entry.distance === null) return "-";
        return String(entry.distance);
    }

    function decision_label(entry: GateEvaluationTelemetryEntry) {
        if (entry.decision === "Emit") return msgs.home_rail_gate_emit();
        return reason_label(entry.suppression_reason);
    }

    function reason_label(reason: SegmentSuppressionReason | null) {
        switch (reason) {
            case "Empty":
                return msgs.home_rail_gate_reason_empty();
            case "DuplicateNormalizedText":
                return msgs.home_rail_gate_reason_duplicate();
            case "PendingDrasticChange":
                return msgs.home_rail_gate_reason_drastic();
            case "NoVoiceActivity":
                return msgs.home_rail_gate_reason_no_voice();
            case "KnownHallucination":
                return msgs.home_rail_gate_reason_known_hallucination();
            case "AmbiguousHallucination":
                return msgs.home_rail_gate_reason_ambiguous_hallucination();
            default:
                return msgs.home_rail_gate_suppress();
        }
    }
</script>

{#snippet sectionTrigger(label: string, open: boolean)}
    <span class="text-foreground text-sm font-medium">{label}</span>
    <ChevronDown
        data-disclosure-chevron
        class="text-muted-foreground ml-auto size-4 transition-transform duration-(--scrybe-duration-standard) ease-out {open
            ? 'rotate-180'
            : ''}"
    />
{/snippet}

{#snippet detailsContent()}
    <div class="flex h-full min-h-0 flex-col">
        <div data-details-scroll class="min-h-0 flex-1 overflow-y-auto">
            <section class="border-border border-b px-5 py-4 pr-16">
                <h2 class="text-foreground text-sm font-medium">
                    {msgs.home_rail_session()}
                </h2>
                <dl
                    class="mt-4 grid grid-cols-[repeat(auto-fit,minmax(min(100%,7rem),1fr))] gap-x-4 gap-y-3 text-xs"
                >
                    {#each stats as stat (stat.label)}
                        <div class="min-w-0">
                            <dt class="text-muted-foreground">
                                {stat.label}
                            </dt>
                            <dd class="mt-1 font-mono tabular-nums">
                                {stat.value}
                            </dd>
                        </div>
                    {/each}
                </dl>
            </section>

            <Collapsible.Root
                open={show_audio_metrics}
                onOpenChange={(open) => set_section_open("audio_metrics", open)}
                class="border-border border-b"
            >
                <div
                    class="hover:bg-accent flex items-center gap-2 pl-3 transition-colors duration-(--scrybe-duration-fast)"
                >
                    <SectionHelp
                        id="home-audio-help"
                        label={msgs.home_rail_audio_metrics()}
                        entries={audio_help}
                    />
                    <Collapsible.Trigger
                        class="focus-visible:ring-scrybe-ring focus-visible:ring-offset-card flex min-h-12 min-w-0 flex-1 items-center gap-2 py-3 pr-5 text-left focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:outline-none"
                    >
                        {#snippet child({ props })}
                            <Button
                                {...props}
                                variant="ghost"
                                class={`justify-start pl-0 font-normal hover:bg-transparent [&_svg]:shrink ${props.class ?? ""}`}
                            >
                                {@render sectionTrigger(
                                    msgs.home_rail_audio_metrics(),
                                    show_audio_metrics,
                                )}
                            </Button>
                        {/snippet}
                    </Collapsible.Trigger>
                </div>
                <Collapsible.Content
                    class="data-[state=open]:animate-collapsible-down data-[state=closed]:animate-collapsible-up overflow-hidden duration-(--scrybe-duration-standard) ease-out"
                >
                    <dl
                        class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,7rem),1fr))] gap-x-4 gap-y-3 px-5 pt-1 pb-4 text-xs"
                    >
                        {#each audio_stats as stat (stat.label)}
                            <div class="min-w-0">
                                <dt class="text-muted-foreground break-words">
                                    {stat.label}
                                </dt>
                                <dd class="mt-1 font-mono tabular-nums">
                                    {stat.value}
                                </dd>
                            </div>
                        {/each}
                    </dl>
                    <dl
                        class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,7rem),1fr))] gap-3 px-5 pb-5 text-xs"
                    >
                        {#each inference_distribution_stats as stat (stat.label)}
                            <div class="min-w-0">
                                <dt class="text-muted-foreground break-words">
                                    {stat.label}
                                </dt>
                                <dd class="mt-1 font-mono tabular-nums">
                                    {stat.value}
                                </dd>
                            </div>
                        {/each}
                    </dl>
                </Collapsible.Content>
            </Collapsible.Root>

            <Collapsible.Root
                open={show_gate}
                onOpenChange={(open) => set_section_open("gate", open)}
            >
                <div
                    class="hover:bg-accent flex items-center gap-2 pl-3 transition-colors duration-(--scrybe-duration-fast)"
                >
                    <SectionHelp
                        id="home-filtering-help"
                        label={msgs.home_rail_gate()}
                        entries={gate_help}
                    />
                    <Collapsible.Trigger
                        class="focus-visible:ring-scrybe-ring focus-visible:ring-offset-card flex min-h-12 min-w-0 flex-1 items-center gap-2 py-3 pr-5 text-left focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:outline-none"
                    >
                        {#snippet child({ props })}
                            <Button
                                {...props}
                                variant="ghost"
                                class={`justify-start pl-0 font-normal hover:bg-transparent [&_svg]:shrink ${props.class ?? ""}`}
                            >
                                {@render sectionTrigger(
                                    msgs.home_rail_gate(),
                                    show_gate,
                                )}
                            </Button>
                        {/snippet}
                    </Collapsible.Trigger>
                </div>
                <Collapsible.Content
                    class="data-[state=open]:animate-collapsible-down data-[state=closed]:animate-collapsible-up overflow-hidden duration-(--scrybe-duration-standard) ease-out"
                >
                    {#if latest_gate_entries.length === 0}
                        <p class="text-muted-foreground px-5 pt-1 pb-5 text-sm">
                            {msgs.home_rail_gate_empty()}
                        </p>
                    {:else}
                        <ol
                            data-caption-filtering
                            use:fit_gate_entries={latest_gate_entries}
                            role="list"
                            aria-label={msgs.home_rail_gate()}
                            class="divide-border min-w-0 divide-y px-5 pt-1 pb-5 text-xs"
                        >
                            {#each latest_gate_entries as entry (entry.sequence)}
                                <li class="min-w-0 py-3">
                                    <div
                                        class="flex flex-wrap items-baseline gap-x-3 gap-y-1"
                                    >
                                        <span
                                            class="text-muted-foreground max-w-full font-mono wrap-anywhere tabular-nums"
                                        >
                                            {msgs.home_rail_gate_seq()}{entry.sequence}
                                        </span>
                                        <span
                                            class="min-w-0 flex-1 wrap-anywhere {entry.decision ===
                                            'Emit'
                                                ? 'text-status-live'
                                                : 'text-muted-foreground'}"
                                            title={entry.segment_id}
                                        >
                                            {decision_label(entry)}
                                        </span>
                                    </div>
                                    <dl
                                        class="mt-2 grid grid-cols-[repeat(auto-fit,minmax(min(100%,4.5rem),1fr))] gap-x-3 gap-y-2"
                                    >
                                        {#each [{ label: msgs.home_rail_gate_words(), value: String(entry.candidate_words) }, { label: msgs.home_rail_gate_distance(), value: format_distance(entry) }, { label: msgs.home_rail_gate_time(), value: format_ms(entry.evaluate_ms) }] as metric (metric.label)}
                                            <div class="min-w-0 wrap-anywhere">
                                                <dt
                                                    class="text-muted-foreground"
                                                >
                                                    {metric.label}
                                                </dt>
                                                <dd
                                                    class="mt-1 font-mono tabular-nums"
                                                >
                                                    {metric.value}
                                                </dd>
                                            </div>
                                        {/each}
                                    </dl>
                                </li>
                            {/each}
                        </ol>
                    {/if}
                </Collapsible.Content>
            </Collapsible.Root>
        </div>
    </div>
{/snippet}

{#if wide_layout.current}
    <aside
        id="home-details"
        class="bg-card flex shrink-0 justify-end overflow-hidden border-l transition-[width,border-color] duration-(--scrybe-duration-standard) ease-linear {details_open
            ? 'border-border w-[21.25rem]'
            : 'w-0 border-transparent'}"
        aria-label={msgs.home_details_title()}
        aria-hidden={!details_open}
        inert={!details_open}
    >
        <div class="h-full w-[21.25rem] shrink-0">
            {@render detailsContent()}
        </div>
    </aside>
{:else}
    <Sheet.Root open={details_open} onOpenChange={set_details_open}>
        <Sheet.Content
            id="home-details"
            closeLabel={msgs.home_details_close()}
            class="w-[22.5rem] max-w-full p-0 sm:max-w-[22.5rem]"
            onCloseAutoFocus={(event) => {
                event.preventDefault();
                if (!details_open)
                    document.getElementById("home-details-toggle")?.focus();
            }}
        >
            <Sheet.Title class="sr-only">
                {msgs.home_details_title()}
            </Sheet.Title>
            <Sheet.Description class="sr-only">
                {msgs.home_toolbar_details()}
            </Sheet.Description>
            {@render detailsContent()}
        </Sheet.Content>
    </Sheet.Root>
{/if}
