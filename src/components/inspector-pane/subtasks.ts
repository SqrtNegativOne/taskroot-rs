import {
    DEFAULT_TASK_PRIORITY,
    isCalendarReadOnly,
    type AppCalendar,
    type AppTask,
} from '../../lib/domain';

export interface SubtaskProgress {
    done: number;
    total: number;
}

/** Direct child tasks of `taskId`, preserving their incoming order. */
export function directSubtasks(taskId: string, tasks: readonly AppTask[]): AppTask[] {
    return tasks.filter((candidate) => candidate.parentTask === taskId);
}

/** Count completed (`done`) and total subtasks. */
export function subtaskProgress(subtasks: readonly AppTask[]): SubtaskProgress {
    let done = 0;
    for (const subtask of subtasks) {
        if (subtask.status === 'done') done += 1;
    }
    return { done, total: subtasks.length };
}

/** True when the task belongs to a calendar marked read-only. */
export function isTaskInReadOnlyCalendar(
    task: AppTask,
    calendars: readonly AppCalendar[],
): boolean {
    if (!task.remoteCollectionId) return false;
    const calendar = calendars.find((candidate) => candidate.id === task.remoteCollectionId);
    return calendar !== undefined && isCalendarReadOnly(calendar);
}

/** Ancestor task IDs reachable by following `parentTask` upward from `taskId`. */
export function ancestorIds(taskId: string, tasks: readonly AppTask[]): Set<string> {
    const byId = new Map<string, AppTask>();
    for (const task of tasks) byId.set(task.id, task);

    const ancestors = new Set<string>();
    let current = byId.get(taskId)?.parentTask ?? null;
    while (current && current !== taskId && !ancestors.has(current)) {
        ancestors.add(current);
        current = byId.get(current)?.parentTask ?? null;
    }
    return ancestors;
}

/** Descendant task IDs reachable by following child links downward from `taskId`. */
export function descendantIds(taskId: string, tasks: readonly AppTask[]): Set<string> {
    const childrenByParent = new Map<string, string[]>();
    for (const task of tasks) {
        if (!task.parentTask) continue;
        const list = childrenByParent.get(task.parentTask);
        if (list) list.push(task.id);
        else childrenByParent.set(task.parentTask, [task.id]);
    }

    const descendants = new Set<string>();
    const stack = [...(childrenByParent.get(taskId) ?? [])];
    while (stack.length > 0) {
        const next = stack.pop();
        if (!next || next === taskId || descendants.has(next)) continue;
        descendants.add(next);
        const children = childrenByParent.get(next);
        if (children) stack.push(...children);
    }
    return descendants;
}

/**
 * Existing tasks that can safely become direct subtasks of `task`:
 * excludes self, current direct subtasks, ancestors (cycle guard), and tasks
 * stored in read-only calendars (which cannot have their `parentTask` patched).
 */
export function connectableSubtaskCandidates(
    task: AppTask,
    tasks: readonly AppTask[],
    calendars: readonly AppCalendar[],
): AppTask[] {
    const ancestors = ancestorIds(task.id, tasks);
    return tasks.filter((candidate) => (
        candidate.id !== task.id
        && candidate.parentTask !== task.id
        && !ancestors.has(candidate.id)
        && !isTaskInReadOnlyCalendar(candidate, calendars)
    ));
}

/**
 * Existing tasks that can safely be assigned as `task.parentTask`:
 * excludes self and descendants (cycle guard).
 */
export function parentCandidates(task: AppTask, tasks: readonly AppTask[]): AppTask[] {
    const descendants = descendantIds(task.id, tasks);
    return tasks.filter((candidate) => (
        candidate.id !== task.id && !descendants.has(candidate.id)
    ));
}

function isClosedTask(task: AppTask): boolean {
    return task.status === 'done' || task.status === 'cancelled';
}

function matchRank(task: AppTask, query: string): number | null {
    const title = task.title.toLowerCase();
    if (title.startsWith(query)) return 0;

    const words = title.split(/[\s\-_/]+/);
    if (words.some((word) => word.startsWith(query))) return 1;

    if (title.includes(query)) return 2;

    const tagQuery = query.startsWith('#') ? query.slice(1) : query;
    if (tagQuery && task.tags?.some((tag) => tag.name.toLowerCase().includes(tagQuery))) {
        return 3;
    }

    if (task.notes?.toLowerCase().includes(query)) return 4;

    return null;
}

/**
 * Filter and rank task candidates by search query (title prefix > word prefix >
 * title substring > tag > notes), always sorting open tasks ahead of done/cancelled
 * tasks within the same match tier.
 */
export function searchTasks(candidates: readonly AppTask[], rawQuery: string): AppTask[] {
    const query = rawQuery.trim().toLowerCase();
    if (!query) {
        const open: AppTask[] = [];
        const closed: AppTask[] = [];
        for (const task of candidates) {
            if (isClosedTask(task)) closed.push(task);
            else open.push(task);
        }
        return [...open, ...closed];
    }

    const scored: Array<{ task: AppTask; rank: number; closed: number; index: number }> = [];
    for (let index = 0; index < candidates.length; index += 1) {
        const task = candidates[index];
        if (!task) continue;
        const rank = matchRank(task, query);
        if (rank === null) continue;
        scored.push({ task, rank, closed: isClosedTask(task) ? 1 : 0, index });
    }

    scored.sort((a, b) => (
        a.rank - b.rank
        || a.closed - b.closed
        || a.index - b.index
    ));
    return scored.map((entry) => entry.task);
}

/**
 * Build a new subtask linked to `parent`, inheriting the parent's list when
 * that list is a writable VTODO calendar.
 */
export function buildNewSubtask(
    parent: AppTask,
    rawTitle: string,
    calendars: readonly AppCalendar[],
): AppTask | null {
    const title = rawTitle.trim();
    if (!title) return null;

    const parentList = parent.remoteCollectionId
        ? calendars.find((candidate) => candidate.id === parent.remoteCollectionId)
        : undefined;
    const inheritedCollection = parentList && parentList.writable
        ? parentList.id
        : undefined;

    return {
        id: crypto.randomUUID(),
        title,
        status: 'todo',
        priority: DEFAULT_TASK_PRIORITY,
        parentTask: parent.id,
        ...(inheritedCollection ? { remoteCollectionId: inheritedCollection } : {}),
    };
}
