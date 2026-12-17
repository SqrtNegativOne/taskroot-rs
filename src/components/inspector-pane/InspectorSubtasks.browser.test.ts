import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { mockTauriInvoke, type InvokeArgs } from '../../test/tauriMock';
import type { AppCalendar, AppTask } from '../../lib/domain';
import InspectorPane from './InspectorPane.svelte';

vi.mock('@tauri-apps/api/core', async () => {
    const { mockTauriInvoke } = await import('../../test/tauriMock');
    return { invoke: mockTauriInvoke().invoke };
});

const tauri = mockTauriInvoke();

function allInvokedArgs(command: string): Array<InvokeArgs | undefined> {
    return tauri.invoke.mock.calls
        .filter(([name]) => name === command)
        .map(([, args]) => args);
}

const calendars: AppCalendar[] = [
    { id: '/work/', summary: 'Work', writable: true, component: 'VTODO' },
    { id: '/shared-ro/', summary: 'Shared', writable: false, component: 'VTODO' },
];

describe('InspectorPane subtasks and parent search', () => {
    beforeEach(() => {
        tauri.reset();
        tauri.stubCommandValue('query_tasks', []);
        tauri.stubCommandValue('query_events', []);
        tauri.stubCommandValue('list_tags', []);
        tauri.stubCommandValue('get_active_calendars', calendars);
        tauri.stubCommandValue('get_ui_state', undefined);
        tauri.stubCommand('create_task', (args) => args?.task);
        tauri.stubCommandValue('update_task', undefined);
    });

    it('quick-adds subtasks inline without leaving the inspector and keeps focus for sequential entry', async () => {
        const parent: AppTask = {
            id: 'parent-1',
            title: 'Launch v2',
            status: 'todo',
            remoteCollectionId: '/work/',
        };
        tauri.stubCommandValue('query_tasks', [parent]);
        const onClose = vi.fn();
        const onSelect = vi.fn();

        render(InspectorPane, {
            props: {
                inspectorState: { type: 'task', id: parent.id },
                calendars,
                onClose,
                onSelect,
            },
        });

        const addInput = (await screen.findByRole('textbox', { name: 'Add subtask' })) as HTMLInputElement;
        addInput.focus();
        await fireEvent.input(addInput, { target: { value: 'Draft release notes' } });
        await fireEvent.keyDown(addInput, { key: 'Enter' });

        await waitFor(() => {
            expect(allInvokedArgs('create_task')).toEqual([
                {
                    task: expect.objectContaining({
                        title: 'Draft release notes',
                        status: 'todo',
                        parentTask: 'parent-1',
                        remoteCollectionId: '/work/',
                    }),
                },
            ]);
        });
        expect(addInput.value).toBe('');
        expect(document.activeElement).toBe(addInput);
        expect(onClose).not.toHaveBeenCalled();
        expect(onSelect).not.toHaveBeenCalled();

        await fireEvent.input(addInput, { target: { value: 'Temporary text' } });
        await fireEvent.keyDown(addInput, { key: 'Escape' });
        expect(addInput.value).toBe('');
        expect(onClose).not.toHaveBeenCalled();

        await fireEvent.input(addInput, { target: { value: 'Tag release' } });
        await fireEvent.click(screen.getByRole('button', { name: 'Add' }));

        await waitFor(() => {
            expect(allInvokedArgs('create_task')).toHaveLength(2);
        });
        expect(allInvokedArgs('create_task')[1]).toEqual({
            task: expect.objectContaining({
                title: 'Tag release',
                parentTask: 'parent-1',
            }),
        });
    });

    it('persists an unsaved draft parent before creating a subtask under it', async () => {
        const draft: AppTask = {
            id: 'draft-parent',
            title: '',
            status: 'todo',
            remoteCollectionId: '/work/',
        };
        const onDraftCommitted = vi.fn();

        render(InspectorPane, {
            props: {
                inspectorState: { type: 'task', id: draft.id, draft, isNew: true },
                calendars,
                onClose: vi.fn(),
                onDraftCommitted,
            },
        });

        const addInput = await screen.findByRole('textbox', { name: 'Add subtask' });
        await fireEvent.input(addInput, { target: { value: 'First step' } });
        await fireEvent.keyDown(addInput, { key: 'Enter' });

        await waitFor(() => {
            expect(allInvokedArgs('create_task')).toEqual([
                { task: expect.objectContaining({ id: 'draft-parent', title: 'Untitled' }) },
                { task: expect.objectContaining({ title: 'First step', parentTask: 'draft-parent' }) },
            ]);
        });
        expect(onDraftCommitted).toHaveBeenCalledWith(
            expect.objectContaining({ type: 'task', id: 'draft-parent' }),
        );
    });

    it('renders direct subtasks with progress, toggles completion, navigates, and unlinks without deleting', async () => {
        const parent: AppTask = { id: 'p1', title: 'Ship feature', remoteCollectionId: '/work/' };
        const sub1: AppTask = { id: 's1', title: 'Write spec', status: 'done', parentTask: 'p1', remoteCollectionId: '/work/' };
        const sub2: AppTask = { id: 's2', title: 'Build UI', status: 'todo', parentTask: 'p1', remoteCollectionId: '/work/' };
        const grand: AppTask = { id: 'g1', title: 'Nested child', status: 'todo', parentTask: 's2', remoteCollectionId: '/work/' };
        tauri.stubCommandValue('query_tasks', [parent, sub1, sub2, grand]);
        const onSelect = vi.fn();

        render(InspectorPane, {
            props: {
                inspectorState: { type: 'task', id: 'p1' },
                calendars,
                onClose: vi.fn(),
                onSelect,
            },
        });

        expect(await screen.findByText('1/2')).not.toBeNull();
        expect(screen.getByRole('button', { name: 'Write spec' })).not.toBeNull();
        expect(screen.getByRole('button', { name: 'Build UI' })).not.toBeNull();
        expect(screen.queryByText('Nested child')).toBeNull();

        await fireEvent.click(screen.getByRole('button', { name: 'Toggle subtask Build UI' }));
        await fireEvent.click(screen.getByRole('button', { name: 'Unlink subtask Write spec' }));

        await waitFor(() => {
            expect(allInvokedArgs('update_task')).toEqual([
                { id: 's2', patches: [{ field: 'status', value: 'done' }] },
                { id: 's1', patches: [{ field: 'parentTask', value: null }] },
            ]);
        });
        expect(allInvokedArgs('delete_task')).toHaveLength(0);

        await fireEvent.click(screen.getByRole('button', { name: 'Build UI' }));
        expect(onSelect).toHaveBeenCalledWith({ type: 'task', id: 's2', draft: sub2 });
    });

    it('searches connectable tasks, enforces cycle and read-only rules, connects via keyboard, and offers create fallback', async () => {
        const root: AppTask = { id: 'root', title: 'Quarterly goal', remoteCollectionId: '/work/' };
        const current: AppTask = { id: 'mid', title: 'Backend refactor', parentTask: 'root', remoteCollectionId: '/work/' };
        const existingSub: AppTask = { id: 'sub', title: 'Already linked', parentTask: 'mid', remoteCollectionId: '/work/' };
        const candidate1: AppTask = { id: 'c1', title: 'Fix auth timeout', tags: [{ id: 't1', name: 'api' }], remoteCollectionId: '/work/' };
        const candidate2: AppTask = { id: 'c2', title: 'Auth middleware', remoteCollectionId: '/work/' };
        const roTask: AppTask = { id: 'ro', title: 'Auth readonly', remoteCollectionId: '/shared-ro/' };
        tauri.stubCommandValue('query_tasks', [root, current, existingSub, candidate1, candidate2, roTask]);
        const onClose = vi.fn();

        render(InspectorPane, {
            props: {
                inspectorState: { type: 'task', id: 'mid' },
                calendars,
                onClose,
            },
        });

        await fireEvent.click(await screen.findByRole('button', { name: 'Connect existing task' }));

        const searchInput = await screen.findByRole('combobox', { name: 'Search tasks to connect' });
        const initialOptions = Array.from(
            screen.getByRole('listbox', { name: 'Connectable tasks' }).querySelectorAll('[role="option"]'),
        ).map((el) => el.textContent?.trim());
        expect(initialOptions).toEqual(['Fix auth timeout #api', 'Auth middleware']);

        await fireEvent.input(searchInput, { target: { value: 'auth' } });
        const rankedOptions = Array.from(
            screen.getByRole('listbox', { name: 'Connectable tasks' }).querySelectorAll('[role="option"]'),
        ).map((el) => el.textContent?.trim());
        expect(rankedOptions).toEqual(['Auth middleware', 'Fix auth timeout #api']);

        await fireEvent.keyDown(searchInput, { key: 'ArrowDown' });
        await fireEvent.keyDown(searchInput, { key: 'Enter' });

        await waitFor(() => {
            expect(allInvokedArgs('update_task')).toEqual([
                { id: 'c1', patches: [{ field: 'parentTask', value: 'mid' }] },
            ]);
        });

        await fireEvent.input(searchInput, { target: { value: 'Brand new piece' } });
        await fireEvent.click(await screen.findByRole('button', { name: /Create "Brand new piece" as subtask/ }));

        await waitFor(() => {
            expect(allInvokedArgs('create_task')).toEqual([
                {
                    task: expect.objectContaining({
                        title: 'Brand new piece',
                        parentTask: 'mid',
                    }),
                },
            ]);
        });

        await fireEvent.keyDown(searchInput, { key: 'Escape' });
        expect(screen.queryByRole('combobox', { name: 'Search tasks to connect' })).toBeNull();
        expect(onClose).not.toHaveBeenCalled();
    });

    it('searches, sets, navigates to, and clears the parent task while guarding against descendant cycles', async () => {
        const current: AppTask = { id: 'p1', title: 'Project Alpha', remoteCollectionId: '/work/' };
        const child: AppTask = { id: 'c1', title: 'Alpha subtask', parentTask: 'p1', remoteCollectionId: '/work/' };
        const epic: AppTask = { id: 'e1', title: 'Q4 Roadmap', remoteCollectionId: '/work/' };
        tauri.stubCommandValue('query_tasks', [current, child, epic]);
        const onClose = vi.fn();
        const onSelect = vi.fn();

        const { rerender } = render(InspectorPane, {
            props: {
                inspectorState: { type: 'task', id: 'p1' },
                calendars,
                onClose,
                onSelect,
            },
        });

        await fireEvent.click(await screen.findByRole('button', { name: 'Parent task' }));
        const parentSearch = await screen.findByRole('combobox', { name: 'Search parent task' });

        const parentOptions = Array.from(
            screen.getByRole('listbox', { name: 'Parent task options' }).querySelectorAll('[role="option"]'),
        ).map((el) => el.textContent?.trim());
        expect(parentOptions).toEqual(['Q4 Roadmap']);

        await fireEvent.keyDown(parentSearch, { key: 'Escape' });
        expect(screen.queryByRole('combobox', { name: 'Search parent task' })).toBeNull();
        expect(onClose).not.toHaveBeenCalled();

        await fireEvent.click(screen.getByRole('button', { name: 'Parent task' }));
        const reopened = await screen.findByRole('combobox', { name: 'Search parent task' });
        await fireEvent.input(reopened, { target: { value: 'road' } });
        await fireEvent.keyDown(reopened, { key: 'Enter' });

        await waitFor(() => {
            expect(allInvokedArgs('update_task')).toEqual([
                { id: 'p1', patches: [{ field: 'parentTask', value: 'e1' }] },
            ]);
        });

        const updatedParent: AppTask = { ...current, parentTask: 'e1' };
        tauri.stubCommandValue('query_tasks', [updatedParent, child, epic]);
        await rerender({
            inspectorState: { type: 'task', id: 'p1', draft: updatedParent },
            calendars,
            onClose,
            onSelect,
        });

        await fireEvent.click(await screen.findByRole('button', { name: 'Open parent task Q4 Roadmap' }));
        expect(onSelect).toHaveBeenCalledWith({ type: 'task', id: 'e1', draft: epic });

        await fireEvent.click(screen.getByRole('button', { name: 'Clear parent task' }));
        await waitFor(() => {
            expect(allInvokedArgs('update_task').at(-1)).toEqual({
                id: 'p1',
                patches: [{ field: 'parentTask', value: null }],
            });
        });
    });

    it('disables subtask editing and parent selection for tasks in read-only calendars', async () => {
        const roParent: AppTask = { id: 'ro-p', title: 'Read-only parent', remoteCollectionId: '/shared-ro/' };
        const roSub: AppTask = { id: 'ro-s', title: 'Read-only child', parentTask: 'ro-p', remoteCollectionId: '/shared-ro/' };
        tauri.stubCommandValue('query_tasks', [roParent, roSub]);

        render(InspectorPane, {
            props: {
                inspectorState: { type: 'task', id: 'ro-p' },
                calendars,
                onClose: vi.fn(),
            },
        });

        const parentBtn = (await screen.findByRole('button', { name: 'Parent task' })) as HTMLButtonElement;
        expect(parentBtn.disabled).toBe(true);
        const toggleBtn = screen.getByRole('button', { name: 'Toggle subtask Read-only child' }) as HTMLButtonElement;
        expect(toggleBtn.disabled).toBe(true);
        expect(screen.queryByRole('textbox', { name: 'Add subtask' })).toBeNull();
        expect(screen.queryByRole('button', { name: 'Connect existing task' })).toBeNull();
        expect(screen.queryByRole('button', { name: 'Unlink subtask Read-only child' })).toBeNull();
    });
});
