import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { StopwatchState } from '../../../lib/domain';
const SCREEN_EFFECT = 'screen-effect';
import { mockTauriInvoke } from '../../../test/tauriMock';
import {
    StopwatchController,
    stopwatchDisplay,
    stopwatchState,
    type StopwatchDisplaySource,
} from './engine.svelte';

vi.mock('@tauri-apps/api/core', async () => {
    const { mockTauriInvoke } = await import('../../../test/tauriMock');
    return { invoke: mockTauriInvoke().invoke };
});

const runtime = vi.hoisted(() => ({
    label: 'main',
    now: 1_000_000,
    emit: vi.fn(),
    listen: vi.fn(() => Promise.resolve(() => { /* noop */ })),
}));

vi.mock('@tauri-apps/api/window', () => ({
    getCurrentWindow: () => ({ label: runtime.label }),
}));

vi.mock('@tauri-apps/api/event', () => ({
    listen: runtime.listen,
    emit: runtime.emit,
}));

vi.mock('../../../lib/useNow.svelte', () => ({
    useNow: () => ({ get ms() { return runtime.now; } }),
}));

const tauri = mockTauriInvoke();
const playedSounds: string[] = [];

function snapshot(overrides: Partial<StopwatchState> = {}): StopwatchState {
    return {
        phase: 'paused', workElapsed: 0, workRunningSince: null,
        breakDuration: 0, breakStartedAt: null, pausedUntil: null,
        taskId: null, taskTitle: null, label: null, labelSource: 'unset',
        ...overrides,
    };
}

function apply(overrides: Partial<StopwatchState>): void {
    flushSync(() => { stopwatchState.updateFromPayload(snapshot(overrides)); });
}

beforeEach(async () => {
    runtime.label = 'main';
    runtime.now = 1_000_000;
    tauri.reset();
    runtime.emit.mockClear();
    runtime.listen.mockReset();
    runtime.listen.mockImplementation(() => Promise.resolve(() => { /* noop */ }));
    vi.spyOn(HTMLMediaElement.prototype, 'play').mockImplementation(function (this: HTMLMediaElement) {
        playedSounds.push(new URL(this.src).pathname);
        return Promise.resolve();
    });
    tauri.stubCommandValue('get_stopwatch_state', snapshot());
    await stopwatchState.init();
    flushSync();
    tauri.reset();
    runtime.emit.mockClear();
    playedSounds.length = 0;
});

describe('stopwatch clock projection', () => {
    it('adds running time to the stored elapsed work without changing focus', () => {
        apply({
            phase: 'running', workElapsed: 30_000, workRunningSince: runtime.now - 5_000,
            taskId: 'proposal', label: 'Write proposal', labelSource: 'task',
        });

        expect(stopwatchState.currentMs).toBe(35_000);
        expect(stopwatchState.taskId).toBe('proposal');
        expect(stopwatchState.label).toBe('Write proposal');
        playedSounds.length = 0;
        runtime.now += 2_000;
        expect(stopwatchState.workMs).toBe(37_000);
        expect(playedSounds).toEqual([]);
    });

    it('shows the timed pause then resumes work from its deadline', () => {
        apply({ phase: 'running', workElapsed: 30_000, pausedUntil: runtime.now + 60_000 });

        expect(stopwatchState.isTimedPause).toBe(true);
        expect(stopwatchState.isPaused).toBe(true);
        expect(stopwatchState.isActivelyWorking).toBe(false);
        expect(stopwatchState.currentMs).toBe(60_000);
        runtime.now += 65_000;
        expect(stopwatchState.isTimedPause).toBe(false);
        expect(stopwatchState.isPaused).toBe(false);
        expect(stopwatchState.isActivelyWorking).toBe(true);
        expect(stopwatchState.currentMs).toBe(35_000);
    });

    it('reports manual pause as paused without marking it as a timed pause', () => {
        apply({ phase: 'paused', workElapsed: 45_000 });

        expect(stopwatchState.isPaused).toBe(true);
        expect(stopwatchState.isTimedPause).toBe(false);
        expect(stopwatchState.isActivelyWorking).toBe(false);
    });
});

describe('stopwatch display', () => {
    function source(overrides: Partial<StopwatchDisplaySource> = {}): StopwatchDisplaySource {
        return {
            isTimedPause: false,
            pauseRemainingMs: 0,
            isBreak: false,
            isCountdown: false,
            breakRemainingMs: 0,
            breakElapsedMs: 0,
            isStopped: false,
            workMs: 0,
            isPristine: false,
            ...overrides,
        };
    }

    it('shows whole minutes while working', () => {
        expect(stopwatchDisplay(source({ workMs: 125_000 })).primaryText).toBe('02');
    });

    it('shows total elapsed seconds during a break', () => {
        expect(stopwatchDisplay(source({
            isBreak: true, breakElapsedMs: 65_000, breakRemainingMs: 0,
        })).primaryText).toBe('65');
    });

    it('shows remaining seconds for a countdown break', () => {
        expect(stopwatchDisplay(source({
            isBreak: true, isCountdown: true, breakElapsedMs: 15_000, breakRemainingMs: 45_000,
        })).primaryText).toBe('45');
    });

});

describe('stopwatch feedback', () => {
    it('announces entering a break once, not on every break update', async () => {
        apply({ phase: 'breaking', breakStartedAt: runtime.now, breakDuration: 60_000 });
        apply({ phase: 'breaking', breakStartedAt: runtime.now, breakDuration: 120_000 });

        expect(playedSounds).toEqual(['/sounds/work_to_break.wav']);
        await vi.waitFor(() => { expect(runtime.emit).toHaveBeenCalledWith(SCREEN_EFFECT, undefined); });
        expect(runtime.emit).toHaveBeenCalledTimes(1);
    });

    it('announces leaving a break for work with the transition overlay', async () => {
        apply({ phase: 'breaking', breakStartedAt: runtime.now, breakDuration: 60_000 });
        await vi.waitFor(() => { expect(runtime.emit).toHaveBeenCalledTimes(1); });
        playedSounds.length = 0;
        runtime.emit.mockClear();

        apply({ phase: 'running', workRunningSince: runtime.now });

        expect(playedSounds).toEqual(['/sounds/break_to_work.wav']);
        await vi.waitFor(() => { expect(runtime.emit).toHaveBeenCalledWith(SCREEN_EFFECT, undefined); });
    });

    it('rings the break-over alarm without an overlay when the break stops', async () => {
        apply({ phase: 'breaking', breakStartedAt: runtime.now, breakDuration: 60_000 });
        await vi.waitFor(() => { expect(runtime.emit).toHaveBeenCalledTimes(1); });
        playedSounds.length = 0;
        runtime.emit.mockClear();
        tauri.reset();

        apply({ phase: 'stopped' });

        expect(stopwatchState.currentMs).toBe(0);
        expect(playedSounds).toEqual(['/sounds/wine-glass-alarm.ogg']);
        expect(tauri.invoke).not.toHaveBeenCalledWith('show_screen_effect', undefined, undefined);
        expect(runtime.emit).not.toHaveBeenCalled();
    });

    it('does not duplicate feedback in a companion window', async () => {
        runtime.label = 'minitracker';
        apply({ phase: 'breaking', breakStartedAt: runtime.now, breakDuration: 60_000 });
        await Promise.resolve();

        expect(playedSounds).toEqual([]);
        expect(runtime.emit).not.toHaveBeenCalled();
        expect(tauri.invoke).not.toHaveBeenCalledWith('show_screen_effect', undefined, undefined);
    });

    it('does not emit an overlay event when opening the effect window fails', async () => {
        tauri.stubCommand('show_screen_effect', () => Promise.reject(new Error('unavailable')));
        apply({ phase: 'breaking', breakStartedAt: runtime.now, breakDuration: 60_000 });
        await vi.dynamicImportSettled();

        expect(tauri.invoke).toHaveBeenCalledWith('show_screen_effect', undefined, undefined);
        expect(playedSounds).toEqual(['/sounds/work_to_break.wav']);
        expect(runtime.emit).not.toHaveBeenCalled();
    });

    it('plays the transport error sound and leaves the clock untouched on failure', async () => {
        apply({ workElapsed: 30_000, label: 'Reading', labelSource: 'custom' });
        tauri.stubCommand('toggle_stopwatch', () => Promise.reject(new Error('unavailable')));

        await stopwatchState.toggle();

        expect(stopwatchState.phase).toBe('paused');
        expect(stopwatchState.currentMs).toBe(30_000);
        expect(stopwatchState.label).toBe('Reading');
        expect(playedSounds).toEqual(['/sounds/windows-xp-error.mp3']);
    });

    it('plays the task start sound when switching to a task, and skips hydration or clearing', async () => {
        tauri.stubCommandValue('get_stopwatch_state', snapshot({
            phase: 'paused',
            taskId: 'hydrated-task',
            label: 'Already selected',
            labelSource: 'task',
        }));
        await stopwatchState.init();
        flushSync();
        expect(playedSounds).toEqual([]);

        apply({ taskId: 'task-b', label: 'Task B', labelSource: 'task' });
        expect(playedSounds).toEqual(['/sounds/task_start.wav']);

        apply({ phase: 'running', taskId: 'task-b', label: 'Task B', labelSource: 'task' });
        expect(playedSounds).toEqual(['/sounds/task_start.wav']);

        apply({ taskId: null, label: null, labelSource: 'unset' });
        expect(playedSounds).toEqual(['/sounds/task_start.wav']);

        apply({ taskId: 'task-c', label: 'Task C', labelSource: 'task' });
        expect(playedSounds).toEqual(['/sounds/task_start.wav', '/sounds/task_start.wav']);
    });

    it('does not play break transition feedback when hydrating an already-active break', async () => {
        tauri.stubCommandValue('get_stopwatch_state', snapshot({
            phase: 'breaking',
            breakStartedAt: runtime.now,
            breakDuration: 60_000,
        }));
        await stopwatchState.init();
        flushSync();
        await Promise.resolve();

        expect(playedSounds).toEqual([]);
        expect(tauri.invoke).not.toHaveBeenCalledWith('show_screen_effect', undefined, undefined);
        expect(runtime.emit).not.toHaveBeenCalled();
    });
});

describe('stopwatch task selection', () => {
    it('leaves the clock paused and plays error sound when start_focus_task fails', async () => {
        apply({ phase: 'paused' });
        tauri.stubCommand('start_focus_task', () => Promise.reject(new Error('unavailable')));

        await stopwatchState.startTask({ id: 'proposal', title: 'Write proposal' });

        expect(tauri.invoke).toHaveBeenCalledWith('start_focus_task', { taskId: 'proposal' }, undefined);
        expect(tauri.invoke).not.toHaveBeenCalledWith('toggle_stopwatch', undefined, undefined);
        expect(stopwatchState.phase).toBe('paused');
        expect(playedSounds).toEqual(['/sounds/windows-xp-error.mp3']);
    });

    it('starts the clock atomically with a single start_focus_task IPC call', async () => {
        apply({ phase: 'paused' });
        tauri.stubCommandValue('start_focus_task', snapshot({
            phase: 'running',
            workRunningSince: runtime.now,
            taskId: 'proposal',
            taskTitle: 'Write proposal',
            label: 'Write proposal',
            labelSource: 'task',
        }));

        await stopwatchState.startTask({ id: 'proposal', title: 'Write proposal' });

        expect(tauri.invoke).toHaveBeenCalledWith('start_focus_task', { taskId: 'proposal' }, undefined);
        expect(tauri.invoke).not.toHaveBeenCalledWith('set_stopwatch_task', expect.anything(), undefined);
        expect(tauri.invoke).not.toHaveBeenCalledWith('toggle_stopwatch', undefined, undefined);
        expect(stopwatchState.phase).toBe('running');
        expect(stopwatchState.taskTitle).toBe('Write proposal');
    });

    it('stops focus atomically with a single stop_focus IPC call', async () => {
        apply({
            phase: 'running',
            workRunningSince: runtime.now,
            taskId: 'proposal',
            taskTitle: 'Write proposal',
            labelSource: 'task',
        });
        tauri.stubCommandValue('stop_focus', snapshot({ phase: 'paused' }));

        await stopwatchState.stopFocus();

        expect(tauri.invoke).toHaveBeenCalledWith('stop_focus', undefined, undefined);
        expect(stopwatchState.phase).toBe('paused');
        expect(stopwatchState.taskId).toBeUndefined();
        expect(stopwatchState.taskTitle).toBeUndefined();
    });
});

describe('stopwatch engine lifecycle', () => {
    it('unregisters a listener that resolves after disposal', async () => {
        const deferred = Promise.withResolvers<() => void>();
        runtime.listen.mockImplementationOnce(() => deferred.promise);
        const unlisten = vi.fn();

        const engine = new StopwatchController();
        await vi.waitFor(() => { expect(runtime.listen).toHaveBeenCalled(); });
        engine.dispose();
        deferred.resolve(unlisten);

        await vi.waitFor(() => { expect(unlisten).toHaveBeenCalled(); });
    });
});
