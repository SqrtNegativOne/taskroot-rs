import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { mockTauriInvoke } from '../../test/tauriMock';
import type { AppCalendar, AppTaskFilter, FilterGroup } from '../../lib/domain';
import { filterGroup } from '../../lib/domain';
import { defaultTaskListFilters, taskListState } from '../../lib/taskList.svelte';
import TaskListPane from './TaskListPane.svelte';

vi.mock('@tauri-apps/api/core', async () => {
    const { mockTauriInvoke } = await import('../../test/tauriMock');
    return { invoke: mockTauriInvoke().invoke };
});

const tauri = mockTauriInvoke();

const calendars: AppCalendar[] = [
    { id: 'cal-events', summary: 'Event Calendar', writable: true, component: 'VEVENT' },
    { id: 'cal-tasks', summary: 'Task List', writable: true, component: 'VTODO' },
];

describe('TaskListPane calendar filter', () => {
    beforeEach(() => {
        tauri.reset();
        taskListState.filters = defaultTaskListFilters();
        taskListState.sort = [];
        tauri.stubCommandValue('get_active_calendars', calendars);
        tauri.stubCommandValue('query_tasks', []);
        tauri.stubCommandValue('get_past_due_task_ids', []);
        tauri.stubCommandValue('get_ui_state', undefined);
    });

    it('offers only task lists as calendar filter values from the view menu', async () => {
        render(TaskListPane, { props: { onAddTask: vi.fn() } });

        await fireEvent.click(await screen.findByTitle('View'));
        await fireEvent.click(screen.getByRole('button', { name: /add filter/i }));
        const selects = screen.getAllByRole('combobox', { name: 'Filter property' });
        await fireEvent.change(selects[selects.length - 1]!, { target: { value: 'remoteCollectionId' } });
        await fireEvent.click(await screen.findByRole('button', { name: /select\.\.\./i }));

        expect(screen.getByRole('checkbox', { name: 'Task List' })).toBeTruthy();
        expect(screen.queryByRole('checkbox', { name: 'Event Calendar' })).toBeNull();
    });

    it('queries a nested definition and creates tasks with only unconditional typed defaults', async () => {
        const filters: FilterGroup<AppTaskFilter> = { operator: 'and', children: [
            { kind: 'condition', filter: { column: 'priority', operator: 'is', value: ['3'] } },
            { kind: 'condition', filter: { column: 'tags', operator: 'is', value: ['work'] } },
            { kind: 'group', ...filterGroup<AppTaskFilter>([
                { column: 'status', operator: 'is', value: ['todo'] },
                { column: 'status', operator: 'is', value: ['next-up'] },
            ], 'or') },
        ] };
        taskListState.filters = filters;
        const onAddTask = vi.fn();
        render(TaskListPane, { props: { onAddTask } });
        await waitFor(() => { expect(tauri.invoke).toHaveBeenCalledWith('query_tasks', { filters, sort: [], query: '' }, undefined); });
        await fireEvent.click(screen.getByTitle('Add Task'));
        expect(onAddTask).toHaveBeenCalledWith({ status: undefined, priority: 3, tags: [expect.objectContaining({ name: 'work' })] });
    });

    it('opens context menu with Do, Next up, Delete and toggles next-up status', async () => {
        tauri.stubCommandValue('query_tasks', [
            { id: 't1', title: 'Write docs', status: 'todo' },
            { id: 't2', title: 'Fix bug', status: 'next-up' },
        ]);
        const onUpdateTask = vi.fn();
        render(TaskListPane, { props: { onAddTask: vi.fn(), onUpdateTask } });

        const todoRow = (await screen.findByText('Write docs')).closest('.task-row')!;
        await fireEvent.contextMenu(todoRow);

        const items = screen.getAllByRole('menuitem');
        expect(items.map((el) => el.textContent?.trim())).toEqual(['Do', 'Next up', 'Delete']);

        await fireEvent.click(screen.getByRole('menuitem', { name: 'Next up' }));
        expect(onUpdateTask).toHaveBeenCalledWith('t1', [{ field: 'status', value: 'next-up' }]);
        expect(screen.queryByRole('menu')).toBeNull();

        const nextUpRow = screen.getByText('Fix bug').closest('.task-row')!;
        await fireEvent.contextMenu(nextUpRow);
        await fireEvent.click(screen.getByRole('menuitem', { name: 'Next up' }));
        expect(onUpdateTask).toHaveBeenCalledWith('t2', [{ field: 'status', value: 'todo' }]);
        expect(screen.queryByRole('menu')).toBeNull();
    });

    it('offers Status as a sort column and queries tasks sorted by status', async () => {
        render(TaskListPane, { props: { onAddTask: vi.fn() } });

        await fireEvent.click(await screen.findByTitle('View'));
        await fireEvent.click(screen.getByRole('button', { name: /add sort/i }));

        const sortSelect = screen.getByRole('combobox', { name: 'Sort property' }) as HTMLSelectElement;
        expect(Array.from(sortSelect.options).map((opt) => opt.value)).toContain('status');

        await fireEvent.change(sortSelect, { target: { value: 'status' } });

        await waitFor(() => {
            expect(tauri.invoke).toHaveBeenCalledWith(
                'query_tasks',
                {
                    filters: defaultTaskListFilters(),
                    sort: [{ column: 'status', direction: 'asc' }],
                    query: '',
                },
                undefined,
            );
        });
    });
});
