import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import type { EventCallback } from '@tauri-apps/api/event';
import type { StopwatchState } from '../../../lib/domain';
const STOPWATCH_UPDATED = 'stopwatch-updated';
import { mockTauriInvoke } from '../../../test/tauriMock';
import { stopwatchState } from './engine.svelte';
import Stopwatch from './Stopwatch.svelte';

vi.mock('@tauri-apps/api/core', async () => {
    const { mockTauriInvoke } = await import('../../../test/tauriMock');
    return { invoke: mockTauriInvoke().invoke };
});

vi.mock('@tauri-apps/api/window', () => ({
    getCurrentWindow: () => ({ label: 'main' }),
}));

const events = vi.hoisted(() => new Map<string, Set<EventCallback<StopwatchState>>>());

vi.mock('@tauri-apps/api/event', () => ({
    listen: (name: string, handler: EventCallback<StopwatchState>) => {
        const listeners = events.get(name) ?? new Set<EventCallback<StopwatchState>>();
        events.set(name, listeners);
        listeners.add(handler);
        return Promise.resolve(() => { listeners.delete(handler); });
    },
}));

const tauri = mockTauriInvoke();
const selectedTask = { id: 'selected', title: 'Write the proposal' };
const otherTask = { id: 'other', title: 'Review the budget' };

function snapshot(overrides: Partial<StopwatchState> = {}): StopwatchState {
    return {
        phase: 'paused',
        workElapsed: 0,
        workRunningSince: null,
        breakDuration: 0,
        breakStartedAt: null,
        pausedUntil: null,
        taskId: null,
        taskTitle: null,
        label: null,
        labelSource: 'unset',
        ...overrides,
    };
}

function publish(name: string, payload: StopwatchState): void {
    for (const handler of events.get(name) ?? []) {
        handler({ event: name, id: 1, payload });
    }
}

async function loadFocus(overrides: Partial<StopwatchState>): Promise<void> {
    tauri.stubCommandValue('get_stopwatch_state', snapshot(overrides));
    await stopwatchState.init();
}

beforeEach(async () => {
    tauri.reset();
    await loadFocus({});
    tauri.invoke.mockClear();
});

describe('Do screen shared focus', () => {
    it('shows the hydrated taskTitle without running any query_tasks IPC', async () => {
        await loadFocus({
            taskId: selectedTask.id,
            taskTitle: selectedTask.title,
            label: 'Old title',
            labelSource: 'task',
        });
        tauri.invoke.mockClear();
        render(Stopwatch);

        expect(await screen.findByText(selectedTask.title)).toBeTruthy();
        expect(tauri.invoke).not.toHaveBeenCalledWith('query_tasks', expect.anything(), undefined);
        expect(screen.queryByRole('dialog')).toBeNull();
        expect(screen.queryByRole('button', { name: /task selector/i })).toBeNull();
        expect(screen.queryByRole('button', { name: 'Mini Tracker' })).toBeNull();
        expect(screen.queryByRole('button', { name: 'Take Break' })).toBeNull();
    });

    it('falls back to saved label until backend resolves taskTitle', async () => {
        await loadFocus({
            phase: 'running',
            taskId: selectedTask.id,
            taskTitle: null,
            label: selectedTask.title,
            labelSource: 'task',
        });
        render(Stopwatch);

        expect(await screen.findByText(selectedTask.title)).toBeTruthy();
        expect(screen.queryByRole('dialog')).toBeNull();

        publish(STOPWATCH_UPDATED, snapshot({
            phase: 'running',
            taskId: selectedTask.id,
            taskTitle: 'Updated proposal title',
            label: selectedTask.title,
            labelSource: 'task',
        }));
        expect(await screen.findByText('Updated proposal title')).toBeTruthy();
    });

    it('follows task, custom text and cleared focus updates from the mini tracker', async () => {
        render(Stopwatch);
        await waitFor(() => { expect(events.get(STOPWATCH_UPDATED)?.size).toBeGreaterThan(0); });

        publish(STOPWATCH_UPDATED, snapshot({
            taskId: selectedTask.id, taskTitle: selectedTask.title, label: selectedTask.title, labelSource: 'task',
        }));
        expect(await screen.findByText(selectedTask.title)).toBeTruthy();

        publish(STOPWATCH_UPDATED, snapshot({
            taskId: otherTask.id, taskTitle: otherTask.title, label: otherTask.title, labelSource: 'task',
        }));
        expect(await screen.findByText(otherTask.title)).toBeTruthy();
        expect(screen.queryByText(selectedTask.title)).toBeNull();

        publish(STOPWATCH_UPDATED, snapshot({ label: 'Thinking time', labelSource: 'custom' }));
        expect(await screen.findByText('Thinking time')).toBeTruthy();
        expect(screen.queryByText(otherTask.title)).toBeNull();

        publish(STOPWATCH_UPDATED, snapshot());
        expect(await screen.findByText(/No task selected/)).toBeTruthy();
        expect(screen.queryByText('Thinking time')).toBeNull();
        expect(screen.queryByRole('dialog')).toBeNull();
    });

    it('starts without a selection popup and preserves custom focus when toggling', async () => {
        const focused = snapshot({ label: 'Reading', labelSource: 'custom' });
        await loadFocus(focused);
        tauri.stubCommandValue('toggle_stopwatch', { ...focused, phase: 'running' });
        render(Stopwatch);

        await fireEvent.click(screen.getByRole('button', { name: 'Toggle stopwatch' }));
        await waitFor(() => { expect(stopwatchState.isActivelyWorking).toBe(true); });
        expect(await screen.findByText('Reading')).toBeTruthy();
        expect(screen.queryByRole('dialog')).toBeNull();
    });

    it('keeps Space as a clock shortcut without opening a task selector', async () => {
        tauri.stubCommandValue('toggle_stopwatch', snapshot({ phase: 'running' }));
        render(Stopwatch);

        await fireEvent.keyDown(window, { code: 'Space' });
        await waitFor(() => { expect(stopwatchState.isActivelyWorking).toBe(true); });
        await fireEvent.keyDown(window, { code: 'Enter', ctrlKey: true });
        expect(screen.queryByRole('dialog')).toBeNull();
    });
});

describe('Do screen clock shortcuts', () => {
    it.each(['input', 'textarea', 'div'])('does not intercept keys while editing a %s', async (tag) => {
        tauri.stubCommandValue('toggle_stopwatch', snapshot({ phase: 'running' }));
        render(Stopwatch);
        const editor = document.createElement(tag);
        if (tag === 'div') editor.setAttribute('contenteditable', 'true');
        document.body.append(editor);

        const allowedDefault = await fireEvent.keyDown(editor, { code: 'Space' });
        editor.remove();

        expect(allowedDefault).toBe(true);
        expect(stopwatchState.isActivelyWorking).toBe(false);
        expect(tauri.invoke).not.toHaveBeenCalledWith('toggle_stopwatch', undefined, undefined);
    });

    it('toggles a timed pause without sending settings args and adjusts with arrow keys', async () => {
        const paused = snapshot({ phase: 'running', pausedUntil: Date.now() + 60_000 });
        tauri.stubCommandValue('toggle_pause', paused);
        tauri.stubCommandValue('adjust_pause', paused);
        render(Stopwatch);

        expect(await fireEvent.keyDown(window, { code: 'KeyP' })).toBe(false);
        await waitFor(() => { expect(stopwatchState.isTimedPause).toBe(true); });
        expect(tauri.invoke).toHaveBeenCalledWith('toggle_pause', undefined, undefined);

        expect(await fireEvent.keyDown(window, { code: 'ArrowRight' })).toBe(false);
        expect(tauri.invoke).toHaveBeenCalledWith('adjust_pause', { deltaMinutes: 1 }, undefined);
        expect(await fireEvent.keyDown(window, { code: 'ArrowDown' })).toBe(false);
        expect(tauri.invoke).toHaveBeenCalledWith('adjust_pause', { deltaMinutes: -1 }, undefined);
    });

    it('leaves arrow keys alone outside a timed pause', async () => {
        render(Stopwatch);

        expect(await fireEvent.keyDown(window, { code: 'ArrowUp' })).toBe(true);
        expect(tauri.invoke).not.toHaveBeenCalledWith('adjust_pause', expect.anything(), undefined);
    });

    it('resets through Ctrl+R and stops handling shortcuts after unmount', async () => {
        await loadFocus({ workElapsed: 60_000 });
        tauri.stubCommandValue('reset_stopwatch', snapshot());
        tauri.stubCommandValue('toggle_stopwatch', snapshot({ phase: 'running' }));
        const { unmount } = render(Stopwatch);

        expect(await fireEvent.keyDown(window, { code: 'KeyR', ctrlKey: true })).toBe(false);
        await waitFor(() => { expect(stopwatchState.workMs).toBe(0); });
        unmount();
        expect(await fireEvent.keyDown(window, { code: 'Space' })).toBe(true);
        expect(stopwatchState.isActivelyWorking).toBe(false);
        expect(tauri.invoke).not.toHaveBeenCalledWith('toggle_stopwatch', undefined, undefined);
    });
});
