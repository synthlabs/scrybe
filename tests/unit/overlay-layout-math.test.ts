import { test } from "vitest";
import assert from "node:assert/strict";
import {
    canvasViewportTransform,
    clampCanvas,
    DEFAULT_OVERLAY_CONFIG,
    hexToRgb,
    paddingPixels,
    resolutionPresetId,
} from "$lib/overlay/layout-math.js";

test("clampCanvas enforces minimum dimensions and rounds values", () => {
    assert.deepEqual(clampCanvas({ width: 50, height: 10 }), {
        width: 200,
        height: 60,
    });
    assert.deepEqual(clampCanvas({ width: 1919.6, height: 1080.2 }), {
        width: 1920,
        height: 1080,
    });
});

test("canvasViewportTransform scales and centers a stream canvas in a smaller viewport", () => {
    assert.deepEqual(
        canvasViewportTransform(
            { width: 1920, height: 1080 },
            { width: 960, height: 540 },
        ),
        { scale: 0.5, x: 0, y: 0 },
    );
    assert.deepEqual(
        canvasViewportTransform(
            { width: 1920, height: 1080 },
            { width: 960, height: 720 },
        ),
        { scale: 0.5, x: 0, y: 90 },
    );
});

test("padding presets map to stream-space pixels", () => {
    assert.deepEqual(paddingPixels("none"), { x: 0, y: 0 });
    assert.deepEqual(paddingPixels("normal"), { x: 16, y: 8 });
    assert.deepEqual(paddingPixels("large"), { x: 32, y: 16 });
    assert.deepEqual(paddingPixels("tight"), { x: 0, y: 0 });
    assert.deepEqual(paddingPixels("wide"), { x: 32, y: 16 });
    assert.deepEqual(paddingPixels("unknown"), { x: 16, y: 8 });
});

test("resolutionPresetId matches known presets and falls back to custom", () => {
    assert.equal(resolutionPresetId({ width: 1920, height: 1080 }), "1080p");
    assert.equal(
        resolutionPresetId({ width: 3440, height: 1440 }),
        "ultrawide",
    );
    assert.equal(resolutionPresetId({ width: 1600, height: 900 }), "custom");
});

test("hexToRgb parses short, long, and invalid hex values", () => {
    assert.deepEqual(hexToRgb("#e98963"), { r: 233, g: 137, b: 99 });
    assert.deepEqual(hexToRgb("#fff"), { r: 255, g: 255, b: 255 });
    assert.deepEqual(hexToRgb("not-a-color"), { r: 0, g: 0, b: 0 });
});

test("default overlay style keeps text outline disabled", () => {
    assert.equal(DEFAULT_OVERLAY_CONFIG.style.font_size, 32);
    assert.equal(DEFAULT_OVERLAY_CONFIG.style.stroke_width, 0);
    assert.equal(DEFAULT_OVERLAY_CONFIG.style.stroke_color, "#000000");
    assert.equal(DEFAULT_OVERLAY_CONFIG.clear_after_s, 6);
});
