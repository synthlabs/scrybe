import {
    DEFAULT_SAVED_DWELL_MS,
    DEFAULT_SPINNER_DELAY_MS,
    DEFAULT_WORKING_BEAT_MS,
    remainingBeatMs,
} from "$utils/motion";

export type ApplyStatusPhase =
    "idle" | "dirty" | "working" | "applied" | "error";

export type ApplyStatusResult = "idle" | "applied" | "error";

export interface ApplyStatusInput {
    dirty: boolean;
    busy: boolean;
    hasError: boolean;
    applySequence: number;
    result: ApplyStatusResult;
    dirtyLabel: string;
    workingLabel: string;
    appliedLabel: string;
    errorLabel: string;
}

export interface ApplyStatusControllerOptions {
    spinnerDelayMs?: number;
    workingBeatMs?: number;
    savedDwellMs?: number;
    now?: () => number;
}

type TimerKind = "spinner" | "working" | "saved";

export class ApplyStatusController {
    phase = $state<ApplyStatusPhase>("idle");
    label = $state("");
    confirmCycle = $state(0);
    errorCycle = $state(0);

    private readonly spinnerDelayMs: number;
    private readonly workingBeatMs: number;
    private readonly savedDwellMs: number;
    private readonly now: () => number;

    private initialized = false;
    private disposed = false;
    private lastSeenSequence = 0;
    private transitionId = 0;
    private busyShownAt: number | null = null;
    private latest: ApplyStatusInput | null = null;
    private timer: ReturnType<typeof setTimeout> | undefined;
    private timerKind: TimerKind | null = null;

    constructor(options: ApplyStatusControllerOptions = {}) {
        this.spinnerDelayMs =
            options.spinnerDelayMs ?? DEFAULT_SPINNER_DELAY_MS;
        this.workingBeatMs = options.workingBeatMs ?? DEFAULT_WORKING_BEAT_MS;
        this.savedDwellMs = options.savedDwellMs ?? DEFAULT_SAVED_DWELL_MS;
        this.now = options.now ?? (() => Date.now());
    }

    get open(): boolean {
        return this.phase !== "idle";
    }

    sync(input: ApplyStatusInput): void {
        if (this.disposed) return;
        this.latest = input;

        if (!this.initialized) {
            this.initialized = true;
            this.lastSeenSequence = input.applySequence;

            if (input.hasError || input.result === "error") {
                this.phase = "error";
                this.label = input.errorLabel;
                this.errorCycle = 1;
                if (input.busy) this.armSpinnerDelay();
            } else if (input.busy) {
                this.armSpinnerDelay();
            } else if (input.dirty) {
                this.phase = "dirty";
                this.label = input.dirtyLabel;
            }
            return;
        }

        const hasNewSettlement = input.applySequence > this.lastSeenSequence;
        if (hasNewSettlement) this.lastSeenSequence = input.applySequence;

        if (
            (hasNewSettlement && input.result === "error") ||
            (input.hasError && this.phase !== "error" && !input.busy)
        ) {
            this.clearTimer();
            this.busyShownAt = null;
            this.phase = "error";
            this.label = input.errorLabel;
            this.errorCycle += 1;
            if (input.busy) this.armSpinnerDelay();
            return;
        }

        if (input.busy) {
            if (this.phase === "working") {
                if (this.timerKind === "working") this.clearTimer();
                this.label = input.workingLabel;
                return;
            }
            if (this.phase === "applied" && this.timerKind === "saved") {
                this.clearTimer();
            }
            if (this.timerKind !== "spinner") this.armSpinnerDelay();
            return;
        }

        if (hasNewSettlement && input.result === "applied") {
            if (this.timerKind === "spinner") this.clearTimer();
            if (this.phase === "working" && this.busyShownAt !== null) {
                const remaining = remainingBeatMs(
                    this.busyShownAt,
                    this.workingBeatMs,
                    this.now(),
                );
                if (remaining > 0) {
                    this.schedule("working", remaining, () =>
                        this.enterApplied(),
                    );
                    return;
                }
            }
            this.enterApplied();
            return;
        }

        if (this.timerKind === "spinner") this.clearTimer();
        if (this.timerKind === "working") return;

        if (input.hasError) {
            this.phase = "error";
            this.label = input.errorLabel;
        } else if (input.dirty) {
            this.clearTimer();
            this.busyShownAt = null;
            this.phase = "dirty";
            this.label = input.dirtyLabel;
        } else if (this.phase === "applied") {
            this.label = input.appliedLabel;
            if (this.timerKind !== "saved") this.scheduleSavedDismiss();
        } else {
            this.clearTimer();
            this.busyShownAt = null;
            this.phase = "idle";
            this.label = "";
        }
    }

    dispose(): void {
        this.disposed = true;
        this.clearTimer();
    }

    private enterApplied(): void {
        this.clearTimer();
        this.busyShownAt = null;
        this.phase = "applied";
        this.label = this.latest?.appliedLabel ?? "";
        this.confirmCycle += 1;
        this.scheduleSavedDismiss();
    }

    private armSpinnerDelay(): void {
        this.schedule("spinner", this.spinnerDelayMs, () => {
            this.busyShownAt = this.now();
            this.phase = "working";
            this.label = this.latest?.workingLabel ?? "";
        });
    }

    private scheduleSavedDismiss(): void {
        this.schedule("saved", this.savedDwellMs, () => {
            if (this.latest?.dirty) {
                this.phase = "dirty";
                this.label = this.latest.dirtyLabel;
            } else {
                this.phase = "idle";
                this.label = "";
            }
        });
    }

    private schedule(
        kind: TimerKind,
        delayMs: number,
        onFire: () => void,
    ): void {
        this.clearTimer();
        this.timerKind = kind;
        const id = this.transitionId;
        this.timer = setTimeout(() => {
            if (this.disposed || id !== this.transitionId) return;
            this.timer = undefined;
            this.timerKind = null;
            onFire();
        }, delayMs);
    }

    private clearTimer(): void {
        this.transitionId += 1;
        if (this.timer !== undefined) {
            clearTimeout(this.timer);
            this.timer = undefined;
        }
        this.timerKind = null;
    }
}
