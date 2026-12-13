import {
    DEFAULT_SAVED_DWELL_MS,
    DEFAULT_SPINNER_DELAY_MS,
    DEFAULT_WORKING_BEAT_MS,
    remainingBeatMs,
} from "$utils/motion";

export type ApplyStatusPhase =
    | "idle"
    | "dirty"
    | "working"
    | "applied"
    | "error";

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
    private pendingBusy = false;
    private latestDirty = false;
    private latestDirtyLabel = "";
    private latestWorkingLabel = "";
    private latestAppliedLabel = "";
    private latestErrorLabel = "";

    private spinnerDelayTimer: ReturnType<typeof setTimeout> | undefined;
    private workingBeatTimer: ReturnType<typeof setTimeout> | undefined;
    private savedDismissTimer: ReturnType<typeof setTimeout> | undefined;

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

        this.latestDirty = input.dirty;
        this.latestDirtyLabel = input.dirtyLabel;
        this.latestWorkingLabel = input.workingLabel;
        this.latestAppliedLabel = input.appliedLabel;
        this.latestErrorLabel = input.errorLabel;

        if (!this.initialized) {
            this.initialized = true;
            this.lastSeenSequence = input.applySequence;

            if (input.hasError || input.result === "error") {
                this.phase = "error";
                this.label = input.errorLabel;
                this.errorCycle = 1;
                if (input.busy) this.armSpinnerDelay();
                return;
            }
            if (input.busy) {
                this.armSpinnerDelay();
                return;
            }
            if (input.dirty) {
                this.phase = "dirty";
                this.label = input.dirtyLabel;
            }
            return;
        }

        const hasNewSettlement = input.applySequence > this.lastSeenSequence;
        if (hasNewSettlement) {
            this.lastSeenSequence = input.applySequence;
        }

        if (
            (hasNewSettlement && input.result === "error") ||
            (input.hasError && this.phase !== "error" && !input.busy)
        ) {
            this.clearAllTimers();
            this.busyShownAt = null;
            this.phase = "error";
            this.label = input.errorLabel;
            this.errorCycle += 1;
            if (input.busy) this.armSpinnerDelay();
            return;
        }

        if (input.busy) {
            if (this.phase === "working") {
                this.clearWorkingBeat();
                this.label = input.workingLabel;
                return;
            }
            if (this.phase === "applied") {
                this.clearSavedDismiss();
            }
            if (!this.pendingBusy) {
                this.armSpinnerDelay();
            }
            return;
        }

        if (hasNewSettlement && input.result === "applied") {
            this.clearSpinnerDelay();
            if (this.phase === "working") {
                const remaining = this.remainingWorkingBeat();
                if (remaining === 0) {
                    this.enterApplied();
                } else {
                    this.scheduleWorkingBeat(remaining, () =>
                        this.enterApplied(),
                    );
                }
            } else {
                this.enterApplied();
            }
            return;
        }

        this.clearSpinnerDelay();

        if (this.workingBeatTimer) {
            return;
        }

        if (input.hasError) {
            this.phase = "error";
            this.label = input.errorLabel;
            return;
        }

        if (input.dirty) {
            this.clearAllTimers();
            this.busyShownAt = null;
            this.phase = "dirty";
            this.label = input.dirtyLabel;
            return;
        }

        if (this.phase === "applied") {
            this.label = input.appliedLabel;
            if (!this.savedDismissTimer) {
                this.scheduleSavedDismiss();
            }
            return;
        }

        this.clearAllTimers();
        this.busyShownAt = null;
        this.phase = "idle";
        this.label = "";
    }

    dispose(): void {
        this.disposed = true;
        this.clearAllTimers();
    }

    private remainingWorkingBeat(): number {
        if (this.busyShownAt === null) return 0;
        return remainingBeatMs(
            this.busyShownAt,
            this.workingBeatMs,
            this.now(),
        );
    }

    private enterApplied(): void {
        this.clearAllTimers();
        this.busyShownAt = null;
        this.phase = "applied";
        this.label = this.latestAppliedLabel;
        this.confirmCycle += 1;
        this.scheduleSavedDismiss();
    }

    private armSpinnerDelay(): void {
        this.clearSpinnerDelay();
        this.pendingBusy = true;
        const id = ++this.transitionId;
        this.spinnerDelayTimer = setTimeout(() => {
            if (this.disposed || id !== this.transitionId) return;
            this.spinnerDelayTimer = undefined;
            this.pendingBusy = false;
            this.clearSavedDismiss();
            this.clearWorkingBeat();
            this.busyShownAt = this.now();
            this.phase = "working";
            this.label = this.latestWorkingLabel;
        }, this.spinnerDelayMs);
    }

    private scheduleWorkingBeat(delayMs: number, onComplete: () => void): void {
        this.clearWorkingBeat();
        const id = ++this.transitionId;
        this.workingBeatTimer = setTimeout(() => {
            if (this.disposed || id !== this.transitionId) return;
            this.workingBeatTimer = undefined;
            onComplete();
        }, delayMs);
    }

    private scheduleSavedDismiss(): void {
        this.clearSavedDismiss();
        const id = ++this.transitionId;
        this.savedDismissTimer = setTimeout(() => {
            if (this.disposed || id !== this.transitionId) return;
            this.savedDismissTimer = undefined;
            if (this.latestDirty) {
                this.phase = "dirty";
                this.label = this.latestDirtyLabel;
            } else {
                this.phase = "idle";
                this.label = "";
            }
        }, this.savedDwellMs);
    }

    private clearSpinnerDelay(): void {
        if (this.spinnerDelayTimer !== undefined) {
            clearTimeout(this.spinnerDelayTimer);
            this.spinnerDelayTimer = undefined;
        }
        this.pendingBusy = false;
    }

    private clearWorkingBeat(): void {
        if (this.workingBeatTimer !== undefined) {
            clearTimeout(this.workingBeatTimer);
            this.workingBeatTimer = undefined;
        }
    }

    private clearSavedDismiss(): void {
        if (this.savedDismissTimer !== undefined) {
            clearTimeout(this.savedDismissTimer);
            this.savedDismissTimer = undefined;
        }
    }

    private clearAllTimers(): void {
        this.transitionId += 1;
        this.clearSpinnerDelay();
        this.clearWorkingBeat();
        this.clearSavedDismiss();
    }
}
