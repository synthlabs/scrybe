import assert from "node:assert/strict";
import { test, vi } from "vitest";
import {
    ApplyStatusController,
    type ApplyStatusInput,
} from "$lib/components/console/apply-status-controller.svelte";

function baseInput(
    overrides: Partial<ApplyStatusInput> = {},
): ApplyStatusInput {
    return {
        dirty: false,
        busy: false,
        hasError: false,
        applySequence: 0,
        result: "idle",
        dirtyLabel: "Unapplied changes",
        workingLabel: "Applying settings…",
        appliedLabel: "Settings applied",
        errorLabel: "Apply failed",
        ...overrides,
    };
}

test("instant apply (<300ms) skips spinner, shows check-trace, and retracts after dwell", async () => {
    vi.useFakeTimers();
    try {
        const ctrl = new ApplyStatusController({ now: () => Date.now() });
        ctrl.sync(baseInput());
        assert.equal(ctrl.phase, "idle");
        assert.equal(ctrl.open, false);

        ctrl.sync(baseInput({ dirty: true }));
        assert.equal(ctrl.phase, "dirty");
        assert.equal(ctrl.open, true);

        ctrl.sync(baseInput({ dirty: true, busy: true }));
        await vi.advanceTimersByTimeAsync(150);
        assert.equal(ctrl.phase, "dirty");

        ctrl.sync(
            baseInput({
                dirty: false,
                busy: false,
                applySequence: 1,
                result: "applied",
            }),
        );
        assert.equal(ctrl.phase, "applied");
        assert.equal(ctrl.confirmCycle, 1);

        await vi.advanceTimersByTimeAsync(2179);
        assert.equal(ctrl.phase, "applied");
        await vi.advanceTimersByTimeAsync(1);
        assert.equal(ctrl.phase, "idle");
        assert.equal(ctrl.open, false);

        ctrl.dispose();
    } finally {
        vi.useRealTimers();
    }
});

test("slow apply (>=300ms) shows spinner and enforces 850ms working beat before applied", async () => {
    vi.useFakeTimers();
    try {
        const ctrl = new ApplyStatusController({ now: () => Date.now() });
        ctrl.sync(baseInput({ dirty: true }));
        ctrl.sync(baseInput({ dirty: true, busy: true }));

        await vi.advanceTimersByTimeAsync(300);
        assert.equal(ctrl.phase, "working");
        assert.equal(ctrl.label, "Applying settings…");

        await vi.advanceTimersByTimeAsync(200);
        ctrl.sync(
            baseInput({
                dirty: false,
                busy: false,
                applySequence: 1,
                result: "applied",
            }),
        );
        assert.equal(ctrl.phase, "working");

        await vi.advanceTimersByTimeAsync(649);
        assert.equal(ctrl.phase, "working");
        await vi.advanceTimersByTimeAsync(1);
        assert.equal(ctrl.phase, "applied");
        assert.equal(ctrl.confirmCycle, 1);

        ctrl.dispose();
    } finally {
        vi.useRealTimers();
    }
});

test("errors clear active timers and increment errorCycle; discard returns to idle", async () => {
    vi.useFakeTimers();
    try {
        const ctrl = new ApplyStatusController({ now: () => Date.now() });
        ctrl.sync(baseInput({ dirty: true }));
        ctrl.sync(baseInput({ dirty: true, busy: true }));
        await vi.advanceTimersByTimeAsync(300);
        assert.equal(ctrl.phase, "working");

        ctrl.sync(
            baseInput({
                dirty: true,
                busy: false,
                hasError: true,
                applySequence: 1,
                result: "error",
            }),
        );
        assert.equal(ctrl.phase, "error");
        assert.equal(ctrl.errorCycle, 1);

        ctrl.sync(
            baseInput({ dirty: false, hasError: false, applySequence: 1 }),
        );
        assert.equal(ctrl.phase, "idle");
        ctrl.dispose();
    } finally {
        vi.useRealTimers();
    }
});
