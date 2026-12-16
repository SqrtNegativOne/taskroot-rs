import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { mockTauriInvoke } from '../../test/tauriMock';
import { makeEvent } from '../../test/factories';
import type { AppCalendar, AppEvent, AppTask, EventPatch } from '../../lib/domain';
import InspectorEventFields from './InspectorEventFields.svelte';
import InspectorTaskFields from './InspectorTaskFields.svelte';

vi.mock('@tauri-apps/api/core', async () => {
    const { mockTauriInvoke } = await import('../../test/tauriMock');
    return { invoke: mockTauriInvoke().invoke };
});

const tauri = mockTauriInvoke();

const calendars: AppCalendar[] = [
    { id: 'cal-events', summary: 'Event Calendar', writable: true, component: 'VEVENT', color: '#123456' },
    { id: 'cal-other', summary: 'Other Calendar', writable: true, component: 'VEVENT', color: '#654321' },
    { id: 'cal-tasks', summary: 'Task List', writable: true, component: 'VTODO' },
];

function renderEventFields(event: AppEvent) {
    const updateEvent = vi.fn<(id: string, patches: EventPatch[]) => void>();
    render(InspectorEventFields, {
        props: { event, tasks: [], calendars, updateEvent },
    });
    return updateEvent;
}

describe('inspector calendar options', () => {
    beforeEach(() => {
        tauri.reset();
    });

    it('offers only event calendars to an event without querying get_active_calendars', async () => {
        renderEventFields(makeEvent({ remoteCollectionId: 'cal-events' }));

        await fireEvent.click(await screen.findByRole('button', { name: 'Calendar' }));

        expect(screen.getByRole('button', { name: 'Event Calendar' })).toBeTruthy();
        expect(screen.queryByRole('button', { name: 'Task List' })).toBeNull();
        expect(tauri.invoke).not.toHaveBeenCalledWith('get_active_calendars', expect.anything(), expect.anything());
    });

    it('offers only task lists to a task without querying get_active_calendars', async () => {
        const task: AppTask = {
            id: 'task-1',
            title: 'Task',
            remoteCollectionId: 'cal-tasks',
        };

        render(InspectorTaskFields, {
            props: { task, tasks: [task], calendars, updateTask: vi.fn() },
        });

        await fireEvent.click(await screen.findByRole('button', { name: 'List' }));

        expect(screen.getByRole('button', { name: 'Task List' })).toBeTruthy();
        expect(screen.queryByRole('button', { name: 'Event Calendar' })).toBeNull();
        expect(tauri.invoke).not.toHaveBeenCalledWith('get_active_calendars', expect.anything(), expect.anything());
    });
});

describe('event colour field', () => {
    beforeEach(() => {
        tauri.reset();
    });

    it('inherits the calendar colour when the event has no override', async () => {
        renderEventFields(makeEvent({ remoteCollectionId: 'cal-events' }));

        const input = (await screen.findByLabelText('Event colour')) as HTMLInputElement;
        await waitFor(() => expect(input.value).toBe('#123456'));
        expect(screen.getByText('From calendar')).toBeTruthy();
        expect(screen.queryByRole('button', { name: 'Clear event colour' })).toBeNull();
    });

    it('writes a custom override and clears it back to calendar inheritance', async () => {
        const event = makeEvent({ id: 'ev-1', remoteCollectionId: 'cal-events' });
        const updateEvent = renderEventFields(event);
        const input = await screen.findByLabelText('Event colour');

        await fireEvent.change(input, { target: { value: '#ff0000' } });
        expect(updateEvent).toHaveBeenLastCalledWith('ev-1', [{ field: 'color', value: '#ff0000' }]);

        const overridden = makeEvent({ id: 'ev-2', remoteCollectionId: 'cal-events', color: '#ff0000' });
        const updateOverridden = renderEventFields(overridden);
        await fireEvent.click(await screen.findByRole('button', { name: 'Clear event colour' }));
        expect(updateOverridden).toHaveBeenLastCalledWith('ev-2', [{ field: 'color', value: null }]);
    });

    it('emits an atomic date patch bundle when toggling all-day', async () => {
        const event = makeEvent({
            id: 'ev-timed',
            startTime: '2026-10-19T11:00:00',
            endTime: '2026-10-19T12:00:00',
            isAllDay: false,
        });
        const updateEvent = renderEventFields(event);

        await fireEvent.click(await screen.findByRole('button', { name: 'When' }));
        await fireEvent.click(await screen.findByRole('switch', { name: 'All day event' }));
        expect(updateEvent).toHaveBeenLastCalledWith('ev-timed', [
            { field: 'startTime', value: '2026-10-19' },
            { field: 'endTime', value: '2026-10-20' },
            { field: 'isAllDay', value: true },
        ]);
    });

    it('stamps the local timezone when toggling an all-day event to timed', async () => {
        const event = makeEvent({
            id: 'ev-allday',
            startTime: '2026-12-08',
            endTime: '2026-12-09',
            isAllDay: true,
        });
        const updateEvent = renderEventFields(event);

        await fireEvent.click(await screen.findByRole('button', { name: 'When' }));
        await fireEvent.click(await screen.findByRole('switch', { name: 'All day event' }));
        expect(updateEvent).toHaveBeenLastCalledWith('ev-allday', [
            { field: 'startTime', value: '2026-12-08T09:00:00' },
            { field: 'endTime', value: '2026-12-08T10:00:00' },
            { field: 'isAllDay', value: false },
            { field: 'timezone', value: Intl.DateTimeFormat().resolvedOptions().timeZone },
        ]);
    });

    it('displays a UTC event in local time and converts inspector edits back into UTC', async () => {
        const startUtc = new Date('2026-12-08T04:30:00Z');
        const endUtc = new Date('2026-12-08T07:30:00Z');
        const pad = (n: number) => String(n).padStart(2, '0');
        const localStart = `${pad(startUtc.getHours())}:${pad(startUtc.getMinutes())}`;
        const localEnd = `${pad(endUtc.getHours())}:${pad(endUtc.getMinutes())}`;
        const event = makeEvent({
            id: 'ev-utc',
            startTime: '2026-12-08T04:30:00',
            endTime: '2026-12-08T07:30:00',
            isAllDay: false,
            timezone: 'UTC',
        });
        const updateEvent = renderEventFields(event);

        const trigger = await screen.findByRole('button', { name: 'When' });
        expect(trigger.textContent).toContain(localStart);
        expect(trigger.textContent).toContain(localEnd);

        await fireEvent.click(trigger);
        const newEndHour = (endUtc.getHours() + 1) % 24;
        const editedLocalEnd = `${pad(newEndHour)}:${pad(endUtc.getMinutes())}`;
        await fireEvent.change(screen.getByLabelText('End time'), { target: { value: editedLocalEnd } });

        const expectedEndDate = new Date(
            startUtc.getFullYear(),
            startUtc.getMonth(),
            startUtc.getDate(),
            newEndHour,
            endUtc.getMinutes(),
            0,
        );
        if (expectedEndDate <= startUtc) expectedEndDate.setDate(expectedEndDate.getDate() + 1);
        expect(updateEvent).toHaveBeenLastCalledWith('ev-utc', [
            { field: 'startTime', value: '2026-12-08T04:30:00' },
            { field: 'endTime', value: expectedEndDate.toISOString().slice(0, 19) },
            { field: 'isAllDay', value: false },
        ]);
    });
});
