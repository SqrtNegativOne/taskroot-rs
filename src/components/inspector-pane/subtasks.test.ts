import { describe, expect, it } from 'vitest';
import type { AppCalendar, AppTask } from '../../lib/domain';
import {
    ancestorIds,
    buildNewSubtask,
    connectableSubtaskCandidates,
    descendantIds,
    directSubtasks,
    parentCandidates,
    searchTasks,
    subtaskProgress,
} from './subtasks';

const calendars: AppCalendar[] = [
    { id: '/tasks/', summary: 'Tasks', writable: true, component: 'VTODO' },
    { id: '/shared-ro/', summary: 'Shared', writable: false, component: 'VTODO' },
];

function makeTask(id: string, title: string, overrides: Partial<AppTask> = {}): AppTask {
    return { id, title, status: 'todo', ...overrides };
}

describe('subtasks helpers', () => {
    it('collects direct subtasks and computes completion progress', () => {
        const tasks = [
            makeTask('parent', 'Ship v2'),
            makeTask('child-1', 'Draft release notes', { parentTask: 'parent', status: 'done' }),
            makeTask('child-2', 'Tag build', { parentTask: 'parent', status: 'todo' }),
            makeTask('grandchild', 'Proofread', { parentTask: 'child-1', status: 'done' }),
            makeTask('other', 'Unrelated'),
        ];

        const subs = directSubtasks('parent', tasks);
        expect(subs.map((t) => t.id)).toEqual(['child-1', 'child-2']);
        expect(subtaskProgress(subs)).toEqual({ done: 1, total: 2 });
    });

    it('prevents cycles and read-only mutations when listing connectable subtask candidates', () => {
        const tasks = [
            makeTask('root', 'Root', { remoteCollectionId: '/tasks/' }),
            makeTask('mid', 'Middle', { parentTask: 'root', remoteCollectionId: '/tasks/' }),
            makeTask('leaf', 'Leaf', { parentTask: 'mid', remoteCollectionId: '/tasks/' }),
            makeTask('already-child', 'Existing child', { parentTask: 'mid', remoteCollectionId: '/tasks/' }),
            makeTask('grandchild', 'Grandchild', { parentTask: 'leaf', remoteCollectionId: '/tasks/' }),
            makeTask('free', 'Standalone', { remoteCollectionId: '/tasks/' }),
            makeTask('readonly', 'Read-only task', { remoteCollectionId: '/shared-ro/' }),
        ];

        const mid = tasks[1]!;
        const candidates = connectableSubtaskCandidates(mid, tasks, calendars);

        expect(candidates.map((t) => t.id)).toEqual(['grandchild', 'free']);
    });

    it('prevents cycles when listing parent candidates, even if existing data contains a cycle', () => {
        const tasks = [
            makeTask('a', 'Task A', { parentTask: 'c' }),
            makeTask('b', 'Task B', { parentTask: 'a' }),
            makeTask('c', 'Task C', { parentTask: 'b' }),
            makeTask('d', 'Task D'),
        ];

        expect(ancestorIds('a', tasks)).toEqual(new Set(['c', 'b']));
        expect(descendantIds('a', tasks)).toEqual(new Set(['b', 'c']));
        expect(parentCandidates(tasks[0]!, tasks).map((t) => t.id)).toEqual(['d']);
    });

    it('ranks search matches by title prefix, word prefix, substring, tag, notes, and open status', () => {
        const tasks = [
            makeTask('notes-match', 'Weekly sync', { notes: 'Review auth rollout' }),
            makeTask('tag-match', 'Rotate keys', { tags: [{ id: 't1', name: 'auth' }] }),
            makeTask('done-prefix', 'Auth cleanup', { status: 'done' }),
            makeTask('sub-match', 'Oauth provider'),
            makeTask('word-match', 'Fix auth timeout'),
            makeTask('open-prefix', 'Auth middleware'),
            makeTask('unrelated', 'Buy groceries'),
        ];

        expect(searchTasks(tasks, 'auth').map((t) => t.id)).toEqual([
            'open-prefix',
            'done-prefix',
            'word-match',
            'sub-match',
            'tag-match',
            'notes-match',
        ]);
        expect(searchTasks(tasks, '#auth').map((t) => t.id)).toEqual(['tag-match']);
        expect(searchTasks(tasks, '').map((t) => t.id)).toEqual([
            'notes-match',
            'tag-match',
            'sub-match',
            'word-match',
            'open-prefix',
            'unrelated',
            'done-prefix',
        ]);
    });

    it('builds a new subtask inheriting a writable parent list and rejecting blank titles', () => {
        const writableParent = makeTask('p1', 'Launch', { remoteCollectionId: '/tasks/' });
        const readonlyParent = makeTask('p2', 'Shared', { remoteCollectionId: '/shared-ro/' });

        expect(buildNewSubtask(writableParent, '   ', calendars)).toBeNull();

        const created = buildNewSubtask(writableParent, '  Write changelog  ', calendars);
        expect(created).toMatchObject({
            title: 'Write changelog',
            status: 'todo',
            parentTask: 'p1',
            remoteCollectionId: '/tasks/',
        });

        const fromReadOnly = buildNewSubtask(readonlyParent, 'Follow up', calendars);
        expect(fromReadOnly?.remoteCollectionId).toBeUndefined();
        expect(fromReadOnly?.parentTask).toBe('p2');
    });
});
