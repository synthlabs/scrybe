<script lang="ts">
    import { onMount } from "svelte";
    import type {
        AppState_Serialize as AppState,
        InternalState_Serialize as InternalState,
        OverlayConfig_Serialize as OverlayConfig,
        OverlayTestState_Serialize as OverlayTestState,
        TranslationConfig_Serialize as TranslationConfig,
        TranslationRuntimeState_Serialize as TranslationRuntimeState,
        WebsocketRequest_Serialize as WebsocketRequest,
        WebsocketResponse_Serialize as WebsocketResponse,
        TranscriptSegment_Serialize as TranscriptSegment,
    } from "$lib/bindings";
    import TextOverlay from "$lib/components/overlay/text-overlay.svelte";
    import CaptionSample from "$lib/components/overlay/caption-sample.svelte";
    import { DefaultAppState, DefaultInternalState } from "$lib/defaults";
    import { resolveOverlayCaption } from "$lib/overlay/caption-display.js";
    import { canvasViewportTransform } from "$lib/overlay/layout-math.js";
    import { placementStyle } from "$lib/overlay/placement.js";

    const emptySegment = (): TranscriptSegment => ({
        id: "",
        index: 0,
        items: [],
        is_final: false,
        translation: null,
    });

    let config: OverlayConfig = $state(DefaultAppState.overlay_config);
    let translation_config: TranslationConfig = $state(
        DefaultAppState.translation,
    );
    let translation_runtime: TranslationRuntimeState = $state(
        DefaultInternalState.translation_runtime,
    );
    const emptyTest = (): OverlayTestState => ({
        id: "",
        config: null,
        text: "",
        started_at_ms: 0,
        expires_at_ms: 0,
        revision: 0,
    });
    let test = $state<OverlayTestState>(emptyTest());
    let segment: TranscriptSegment = $state(emptySegment());
    let previous_translated = $state("");
    let last_segment_update_at = $state(0);
    let viewport = $state({ width: 1, height: 1 });
    let now = $state(Date.now());
    const testing = $derived(
        test !== null && test.config !== null && test.expires_at_ms > now,
    );
    const displayed = $derived(testing && test?.config ? test.config : config);
    const caption_hidden = $derived(
        config.clear_after_s > 0 &&
            last_segment_update_at > 0 &&
            now - last_segment_update_at >= config.clear_after_s * 1000,
    );
    const resolved_caption = $derived(
        resolveOverlayCaption({
            segment,
            translationConfig: translation_config,
            translationReady: translation_runtime.status === "ready",
            previousTranslated: caption_hidden ? "" : previous_translated,
        }),
    );
    const transform = $derived(
        canvasViewportTransform(displayed.canvas, viewport),
    );
    const clear = () => {
        segment = emptySegment();
        previous_translated = "";
        last_segment_update_at = 0;
        test = emptyTest();
    };

    onMount(() => {
        const classes = [
            "m-0",
            "h-full",
            "w-full",
            "overflow-hidden",
            "!bg-transparent",
        ];
        document.body.classList.add(...classes);
        document.documentElement.classList.add("!bg-transparent");
        const measure = () =>
            (viewport = { width: innerWidth, height: innerHeight });
        measure();
        window.addEventListener("resize", measure);
        const timer = setInterval(() => (now = Date.now()), 100);
        const ws = new WebSocket("ws://localhost:3030/ws");
        ws.onmessage = (event) => {
            const response: WebsocketResponse = JSON.parse(event.data);
            switch (response.kind) {
                case "session_reset":
                    segment = emptySegment();
                    previous_translated = "";
                    last_segment_update_at = 0;
                    break;
                case "segment_update": {
                    const next: TranscriptSegment = JSON.parse(response.data);
                    segment = next;
                    if (next.translation?.text?.trim()) {
                        previous_translated = next.translation.text.trim();
                    }
                    last_segment_update_at = next.items.length ? Date.now() : 0;
                    break;
                }
                case "app_state_update": {
                    const state: AppState = JSON.parse(response.data);
                    config = state.overlay_config;
                    if (state.translation) {
                        translation_config = state.translation;
                    }
                    break;
                }
                case "internal_state_update": {
                    const state: InternalState = JSON.parse(response.data);
                    if (state.translation_runtime) {
                        translation_runtime = state.translation_runtime;
                    }
                    break;
                }
                case "overlay_test_update": {
                    const state: OverlayTestState = JSON.parse(response.data);
                    if (
                        state.started_at_ms < test.started_at_ms ||
                        (state.started_at_ms === test.started_at_ms &&
                            state.revision < test.revision)
                    )
                        break;
                    test = state;
                    break;
                }
            }
        };
        ws.onopen = () => {
            const app_request: WebsocketRequest = {
                kind: "get_appstate",
                data: "{}",
            };
            const internal_request: WebsocketRequest = {
                kind: "get_internalstate",
                data: "{}",
            };
            const test_request: WebsocketRequest = {
                kind: "get_overlay_test",
                data: "{}",
            };
            ws.send(JSON.stringify(app_request));
            ws.send(JSON.stringify(internal_request));
            ws.send(JSON.stringify(test_request));
        };
        ws.onclose = clear;
        ws.onerror = clear;
        return () => {
            ws.close();
            clearInterval(timer);
            window.removeEventListener("resize", measure);
            document.body.classList.remove(...classes);
            document.documentElement.classList.remove("!bg-transparent");
        };
    });
</script>

<div class="fixed inset-0 overflow-hidden bg-transparent">
    <div
        class="absolute origin-top-left"
        style:left={transform.x + "px"}
        style:top={transform.y + "px"}
        style:width={displayed.canvas.width + "px"}
        style:height={displayed.canvas.height + "px"}
        style:transform={`scale(${transform.scale})`}
    >
        <div class="absolute" style={placementStyle(displayed.layout)}>
            {#if testing && test}
                <CaptionSample
                    text={test.text}
                    style={displayed.style}
                    max_width={displayed.layout.max_width}
                    started_at_ms={test.started_at_ms}
                />
            {:else}
                <div
                    data-caption-visibility={caption_hidden
                        ? "hidden"
                        : "visible"}
                    class="transition-opacity duration-300 motion-reduce:transition-none"
                    class:opacity-0={caption_hidden}
                >
                    <TextOverlay
                        style={displayed.style}
                        max_width={displayed.layout.max_width}
                        primary_text={resolved_caption.primary}
                        secondary_text={resolved_caption.secondary}
                    />
                </div>
            {/if}
        </div>
    </div>
</div>
