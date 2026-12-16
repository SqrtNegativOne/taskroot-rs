import { commands, events, safeInvoke } from '../../../lib/safeInvoke.svelte';
import type {
    StopwatchLabelSource,
    StopwatchPhase,
    StopwatchState,
} from '../../../lib/domain';
import { store } from '../../../lib/store.svelte';
import { useNow } from '../../../lib/useNow.svelte';
import { notifyBreakTransition, playErrorSound, playTaskStartSound } from './feedback';

export { splitTime, stopwatchDisplay, type StopwatchDisplaySource } from './display';

let now: { get ms(): number };
$effect.root(() => {
    now = useNow();
});

export class StopwatchController {
    phase = $state<StopwatchPhase>('paused');
    workElapsed = $state(0);
    workRunningSince = $state<number | undefined>(undefined);
    breakDuration = $state(0);
    breakStartedAt = $state<number | undefined>(undefined);
    pausedUntil = $state<number | undefined>(undefined);
    taskId = $state<string | undefined>(undefined);
    taskTitle = $state<string | undefined>(undefined);
    label = $state<string | undefined>(undefined);
    labelSource = $state<StopwatchLabelSource>('unset');
    hydrated = $state(false);

    private unlisten: (() => void) | undefined;
    private connection: Promise<void> | undefined;
    private disposed = false;

    constructor() {
        void this.init();
    }

    async init(): Promise<void> {
        this.hydrated = false;
        const result = await safeInvoke(commands.getStopwatchState());
        if (this.disposed) return;
        if (result.isOk() && (result.value as StopwatchState | undefined) !== undefined) {
            this.updateFromPayload(result.value);
        }
        this.hydrated = true;

        await this.connect();
    }

    dispose(): void {
        this.disposed = true;
        this.unlisten?.();
        this.unlisten = undefined;
        this.connection = undefined;
    }

    private connect(): Promise<void> {
        if (this.disposed) return Promise.resolve();
        this.connection ??= events.stopwatchUpdated.listen((event) => {
            this.updateFromPayload(event.payload);
        }).then((unlisten) => {
            if (this.disposed) {
                unlisten();
                return;
            }
            this.unlisten = unlisten;
        });
        return this.connection;
    }

    updateFromPayload(payload: StopwatchState): void {
        this.phase = payload.phase;
        this.workElapsed = payload.workElapsed;
        this.workRunningSince = payload.workRunningSince ?? undefined;
        this.breakDuration = payload.breakDuration;
        this.breakStartedAt = payload.breakStartedAt ?? undefined;
        this.pausedUntil = payload.pausedUntil ?? undefined;
        this.taskId = payload.taskId ?? undefined;
        this.taskTitle = payload.taskTitle ?? undefined;
        this.label = payload.label ?? undefined;
        this.labelSource = payload.labelSource;
    }

    /** Work is actively ticking (running and not inside a timed pause). */
    get isActivelyWorking(): boolean {
        return this.phase === 'running' && !this.isTimedPause;
    }

    get isBreak(): boolean {
        return this.phase === 'breaking';
    }

    get isStopped(): boolean {
        return this.phase === 'stopped';
    }

    get isCountdown(): boolean {
        return this.isBreak && store.settings?.clock_style === 'flowtime';
    }

    /** Timed pause (`P`) is currently counting down. */
    get isTimedPause(): boolean {
        return this.pausedUntil !== undefined && this.pausedUntil > now.ms;
    }

    /** Work is paused, either manually (`Space`) or by a timed pause (`P`). */
    get isPaused(): boolean {
        return this.phase === 'paused' || this.isTimedPause;
    }

    get activeTaskTitle(): string | undefined {
        if (this.labelSource !== 'task') return undefined;
        return this.taskTitle ?? this.label;
    }

    get customLabel(): string | undefined {
        if (this.labelSource !== 'custom') return undefined;
        return this.label !== undefined && this.label !== '' ? this.label : undefined;
    }

    get pauseRemainingMs(): number {
        return this.pausedUntil === undefined ? 0 : Math.max(0, this.pausedUntil - now.ms);
    }

    get workMs(): number {
        if (this.phase !== 'running') return this.workElapsed;
        if (this.workRunningSince !== undefined) {
            return this.workElapsed + Math.max(0, now.ms - this.workRunningSince);
        }
        if (this.pausedUntil !== undefined && now.ms >= this.pausedUntil) {
            return this.workElapsed + (now.ms - this.pausedUntil);
        }
        return this.workElapsed;
    }

    get breakElapsedMs(): number {
        if (!this.isBreak || this.breakStartedAt === undefined) return 0;
        return Math.max(0, now.ms - this.breakStartedAt);
    }

    get breakRemainingMs(): number {
        return Math.max(0, this.breakDuration - this.breakElapsedMs);
    }

    get currentMs(): number {
        if (this.isTimedPause) return this.pauseRemainingMs;
        if (this.isBreak) return this.isCountdown ? this.breakRemainingMs : this.breakElapsedMs;
        if (this.isStopped) return 0;
        return this.workMs;
    }

    get isPristine(): boolean {
        return this.phase === 'paused' && this.workMs === 0 && !this.isTimedPause;
    }

    async toggle(): Promise<void> {
        const result = await safeInvoke(commands.toggleStopwatch());
        if (result.isErr()) {
            playErrorSound();
            return;
        }
        this.updateFromPayload(result.value);
    }

    async toggleBreak(): Promise<void> {
        const result = await safeInvoke(commands.toggleBreak());
        if (result.isErr()) {
            playErrorSound();
            return;
        }
        this.updateFromPayload(result.value);
    }

    async setLabel(label: string | null, source: StopwatchLabelSource): Promise<void> {
        const result = await safeInvoke(commands.setStopwatchLabel(label, source));
        if (result.isOk()) this.updateFromPayload(result.value);
    }

    async setTask(taskId: string | null, label: string | null): Promise<boolean> {
        const result = await safeInvoke(commands.setStopwatchTask(taskId, label));
        if (result.isErr()) return false;
        this.updateFromPayload(result.value);
        return true;
    }

    async startTask(task: { id: string; title?: string }): Promise<void> {
        const result = await safeInvoke(commands.startFocusTask(task.id));
        if (result.isErr()) {
            playErrorSound();
            return;
        }
        this.updateFromPayload(result.value);
    }

    async stopFocus(): Promise<void> {
        const result = await safeInvoke(commands.stopFocus());
        if (result.isOk()) this.updateFromPayload(result.value);
    }

    async clearTask(): Promise<void> {
        await this.setTask(null, null);
    }

    async togglePause(): Promise<void> {
        const result = await safeInvoke(commands.togglePause());
        if (result.isOk()) this.updateFromPayload(result.value);
    }

    async adjustPause(deltaMinutes: number): Promise<void> {
        const result = await safeInvoke(commands.adjustPause(deltaMinutes));
        if (result.isOk()) this.updateFromPayload(result.value);
    }

    async reset(): Promise<void> {
        const result = await safeInvoke(commands.resetStopwatch());
        if (result.isOk()) this.updateFromPayload(result.value);
    }
}

export const stopwatchState = new StopwatchController();

let lastInBreak: boolean | undefined;
let lastTaskId: string | undefined;
let taskIdInitialized = false;

if (typeof window !== 'undefined') {
    $effect.root(() => {
        $effect(() => {
            if (!stopwatchState.hydrated) {
                lastInBreak = undefined;
                return;
            }
            const inBreak = stopwatchState.phase === 'breaking';
            if (lastInBreak !== undefined && lastInBreak !== inBreak) {
                notifyBreakTransition(stopwatchState.phase);
            }
            lastInBreak = inBreak;
        });

        $effect(() => {
            if (!stopwatchState.hydrated) {
                taskIdInitialized = false;
                lastTaskId = undefined;
                return;
            }
            const nextTaskId = stopwatchState.taskId;
            if (taskIdInitialized && nextTaskId !== undefined && nextTaskId !== lastTaskId) {
                playTaskStartSound();
            }
            lastTaskId = nextTaskId;
            taskIdInitialized = true;
        });
    });
}
