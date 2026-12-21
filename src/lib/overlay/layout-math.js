/** @typedef {'none' | 'normal' | 'large'} OverlayPadding */
/** @typedef {'left' | 'center' | 'right'} OverlayAlign */
/** @typedef {{ width: number, height: number }} OverlayCanvas */
/** @typedef {{ width: number, height: number }} OverlayViewport */
/** @typedef {{ align: OverlayAlign, font_size: number, text_color: string, stroke_color: string, stroke_width: number, background_color: string, background_opacity: number, border_radius: number, padding: OverlayPadding }} OverlayStyle */
/** @typedef {import("../bindings").OverlayConfig_Serialize} OverlayConfig */

export const MIN_BOX_WIDTH = 200;
export const MIN_BOX_HEIGHT = 60;

export const PADDING_PIXELS = {
    none: { x: 0, y: 0 },
    normal: { x: 16, y: 8 },
    large: { x: 32, y: 16 },
};

export const RESOLUTION_PRESETS = [
    { id: "720p", label: "720p · 1280 × 720", width: 1280, height: 720 },
    { id: "1080p", label: "1080p · 1920 × 1080", width: 1920, height: 1080 },
    { id: "1440p", label: "1440p · 2560 × 1440", width: 2560, height: 1440 },
    { id: "4k", label: "4K · 3840 × 2160", width: 3840, height: 2160 },
    {
        id: "ultrawide",
        label: "Ultrawide · 3440 × 1440",
        width: 3440,
        height: 1440,
    },
    { id: "custom", label: "Custom…", width: 1920, height: 1080 },
];

/** @type {OverlayConfig} */
export const DEFAULT_OVERLAY_CONFIG = {
    canvas: { width: 1920, height: 1080 },
    layout: { anchor: "bottom_center", x: 960, y: 1037, max_width: 1152 },
    style: {
        align: "center",
        font_size: 32,
        text_color: "#ffffff",
        stroke_color: "#000000",
        stroke_width: 0,
        background_color: "#000000",
        background_opacity: 55,
        border_radius: 12,
        padding: "normal",
    },
    clear_after_s: 6,
};

/** @param {unknown} value */
export function asFiniteNumber(value) {
    const number = Number(value);
    return Number.isFinite(number) ? number : 0;
}

/**
 * @param {number} value
 * @param {number} min
 * @param {number} max
 */
export function clampNumber(value, min, max) {
    return Math.max(min, Math.min(max, value));
}

/** @param {OverlayCanvas} canvas */
export function clampCanvas(canvas) {
    return {
        width: Math.max(
            MIN_BOX_WIDTH,
            Math.round(asFiniteNumber(canvas.width)),
        ),
        height: Math.max(
            MIN_BOX_HEIGHT,
            Math.round(asFiniteNumber(canvas.height)),
        ),
    };
}

/**
 * @param {OverlayCanvas} canvas
 * @param {OverlayViewport} viewport
 */
export function canvasViewportTransform(canvas, viewport) {
    const safeCanvas = clampCanvas(canvas);
    const safeViewport = {
        width: Math.max(1, asFiniteNumber(viewport.width)),
        height: Math.max(1, asFiniteNumber(viewport.height)),
    };
    const scale = Math.min(
        safeViewport.width / safeCanvas.width,
        safeViewport.height / safeCanvas.height,
    );

    return {
        scale,
        x: Math.round((safeViewport.width - safeCanvas.width * scale) / 2),
        y: Math.round((safeViewport.height - safeCanvas.height * scale) / 2),
    };
}

/** @param {OverlayPadding | string | undefined} padding */
export function normalizePadding(padding) {
    if (padding === "none" || padding === "tight") return "none";
    if (padding === "large" || padding === "wide") return "large";
    return "normal";
}

/** @param {OverlayPadding | string | undefined} padding */
export function paddingPixels(padding) {
    return PADDING_PIXELS[normalizePadding(padding)];
}

/** @param {OverlayCanvas} canvas */
export function resolutionPresetId(canvas) {
    const preset = RESOLUTION_PRESETS.find(
        (item) =>
            item.id !== "custom" &&
            item.width === canvas.width &&
            item.height === canvas.height,
    );
    return preset?.id ?? "custom";
}

/** @param {string} hex */
export function hexToRgb(hex) {
    const normalized = hex.replace(
        /^#?([a-f\d])([a-f\d])([a-f\d])$/i,
        (_match, r, g, b) => `${r}${r}${g}${g}${b}${b}`,
    );
    const result = /^#?([a-f\d]{2})([a-f\d]{2})([a-f\d]{2})$/i.exec(normalized);

    return result
        ? {
              r: Number.parseInt(result[1], 16),
              g: Number.parseInt(result[2], 16),
              b: Number.parseInt(result[3], 16),
          }
        : { r: 0, g: 0, b: 0 };
}
