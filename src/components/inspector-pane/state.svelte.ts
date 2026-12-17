import { untrack } from 'svelte';
import type {
    AppCalendar,
    AppEvent,
    AppTask,
    EventPatch,
    EventScope,
    TaskPatch,
} from '../../lib/domain';
import {
    DEFAULT_TASK_PRIORITY,
    isCalendarReadOnly,
    isEventReadOnly,
    isRecurring,
    resolveDefaultCalendar,
} from '../../lib/domain';
import { allEvents, allTasks } from '../../lib/queries';
import { commands, useAutoQuery, type AutoQueryResult } from '../../lib/safeInvoke.svelte';
import { useActiveCalendars, useTags } from '../../lib/sharedQueries.svelte';
import { store } from '../../lib/store.svelte';
import { notifyError } from '../../lib/toast';
import { applyTaskPatchesLocally } from './draftPatches';
import { eventStartDate } from './eventDates';
import { buildTaskQuickEditPatches, type TaskTitleQuickEdit } from './quickEdit';
import { buildNewSubtask } from './subtasks';

export type InspectorTarget =
    | { type: 'task'; id: string; draft?: AppTask; isNew?: boolean }
    | { type: 'event'; id: string; occurrenceStart?: string; draft?: AppEvent };

/** Reactive inspector state: queries, local new-task draft, mutations and recurring prompts. */
export class InspectorPaneState {
    recurringModalOpen = $state(false);
    recurringAction = $state<'delete' | 'convert'>('delete');
    private eventPendingAction = $state<AppEvent | undefined>(undefined);
    private eventPendingStart = $state<string | undefined>(undefined);
    private localDraft = $state<AppTask | undefined>(undefined);
    private draftDirty = $state(false);
    private trackedDraftId: string | undefined;
    private readonly pendingCreates = new Map<string, Promise<boolean>>();

    private readonly tasksQuery: AutoQueryResult<AppTask[]>;
    private readonly eventsQuery: AutoQueryResult<AppEvent[]>;
    private readonly tagsQuery: AutoQueryResult<string[]>;
    private readonly calendarsQuery: AutoQueryResult<AppCalendar[]> | undefined;

    constructor(
        private readonly getTarget: () => InspectorTarget | undefined,
        private readonly onClose: () => void,
        private readonly onConverted: (task: AppTask) => void = onClose,
        private readonly getCalendars?: () => AppCalendar[] | undefined,
        private readonly onDraftCommitted?: (task: AppTask) => void,
    ) {
        const isOpen = () => this.getTarget() !== undefined;
        this.tasksQuery = useAutoQuery(commands.queryTasks, allTasks, {
            enabled: isOpen,
            scope: 'tasks',
        });
        this.eventsQuery = useAutoQuery(commands.queryEvents, allEvents, {
            enabled: () => this.getTarget()?.type === 'event',
            scope: 'events',
        });
        this.tagsQuery = useTags(isOpen);
        this.calendarsQuery = getCalendars === undefined || untrack(() => getCalendars() === undefined)
            ? useActiveCalendars(isOpen)
            : undefined;

        $effect(() => {
            const target = this.getTarget();
            if (target?.type === 'task' && target.isNew && target.draft) {
                if (this.trackedDraftId !== target.id) {
                    this.trackedDraftId = target.id;
                    this.localDraft = target.draft;
                    this.draftDirty = false;
                }
            } else {
                this.trackedDraftId = undefined;
                this.localDraft = undefined;
                this.draftDirty = false;
            }
        });
    }

    get tasks(): AppTask[] {
        return this.tasksQuery.data ?? [];
    }

    get events(): AppEvent[] {
        return this.eventsQuery.data ?? [];
    }

    get availableTags(): string[] {
        return this.tagsQuery.data ?? [];
    }

    get calendars(): AppCalendar[] {
        return this.getCalendars?.() ?? this.calendarsQuery?.data ?? [];
    }

    get isNewTask(): boolean {
        const target = this.getTarget();
        return target?.type === 'task' && Boolean(target.isNew) && this.localDraft?.id === target.id;
    }

    get currentTask(): AppTask | undefined {
        const target = this.getTarget();
        if (target?.type !== 'task') return undefined;
        if (target.isNew && this.localDraft?.id === target.id) return this.localDraft;
        return this.taskFor(target.id);
    }

    get currentEvent(): AppEvent | undefined {
        const target = this.getTarget();
        if (target?.type !== 'event') return undefined;
        return this.eventFor(target.id);
    }

    get currentItem(): AppTask | AppEvent | undefined {
        return this.currentTask ?? this.currentEvent;
    }

    get isReadOnly(): boolean {
        const calendars = this.calendars;
        const event = this.currentEvent;
        if (event !== undefined) return isEventReadOnly(event, calendars);

        const task = this.currentTask;
        if (task === undefined) return false;
        const calendar = calendars.find((candidate) => candidate.id === task.remoteCollectionId);
        return calendar !== undefined && isCalendarReadOnly(calendar);
    }

    private taskFor(id: string): AppTask | undefined {
        const found = this.tasks.find((task) => task.id === id);
        if (found !== undefined) return found;
        const target = this.getTarget();
        return target?.type === 'task' && target.id === id ? target.draft : undefined;
    }

    private eventFor(id: string): AppEvent | undefined {
        const found = this.events.find((event) => event.id === id);
        if (found !== undefined) return found;
        const target = this.getTarget();
        return target?.type === 'event' && target.id === id ? target.draft : undefined;
    }

    private commitDraft(fallbackTitle?: string): void {
        const draft = this.localDraft;
        if (!draft) return;
        const title = draft.title.trim() || fallbackTitle;
        if (!title) return;

        const finalTask: AppTask = { ...draft, title };
        this.localDraft = undefined;
        this.trackedDraftId = undefined;
        this.draftDirty = false;
        this.onDraftCommitted?.(finalTask);

        const createPromise = store
            .mutate('Failed to create task', () => commands.createTask(finalTask))
            .then((result) => {
                if (result.isErr() && this.getTarget()?.id === finalTask.id) {
                    this.onClose();
                }
                return result.isOk();
            })
            .finally(() => {
                this.pendingCreates.delete(finalTask.id);
            });
        this.pendingCreates.set(finalTask.id, createPromise);
    }

    flushDraftBeforeClose = (): void => {
        if (!this.isNewTask || !this.localDraft) return;
        if (this.localDraft.title.trim() !== '' || this.draftDirty) {
            this.commitDraft('Untitled');
        }
    };

    updateTask = (id: string, patches: TaskPatch[]): void => {
        if (this.isNewTask && this.localDraft?.id === id) {
            this.localDraft = applyTaskPatchesLocally(this.localDraft, patches);
            this.draftDirty = true;
            return;
        }
        const pending = this.pendingCreates.get(id);
        if (pending) {
            void pending.then((created) => {
                if (created) {
                    void store.mutate('Failed to update task', () => commands.updateTask(id, patches));
                }
            });
            return;
        }
        void store.mutate('Failed to update task', () => commands.updateTask(id, patches));
    };

    private async ensureTaskPersisted(taskId: string): Promise<boolean> {
        if (this.isNewTask && this.localDraft?.id === taskId) {
            this.commitDraft('Untitled');
        }
        const pending = this.pendingCreates.get(taskId);
        return pending ? pending : true;
    }

    createSubtask = async (parent: AppTask, rawTitle: string): Promise<boolean> => {
        if (this.isReadOnly) return false;
        const subtask = buildNewSubtask(parent, rawTitle, this.calendars);
        if (!subtask) return false;
        if (!(await this.ensureTaskPersisted(parent.id))) return false;
        const result = await store.mutate('Failed to create subtask', () =>
            commands.createTask(subtask),
        );
        return result.isOk();
    };

    connectSubtask = async (parent: AppTask, childId: string): Promise<boolean> => {
        if (this.isReadOnly || childId === parent.id) return false;
        if (!(await this.ensureTaskPersisted(parent.id))) return false;
        const result = await store.mutate('Failed to connect subtask', () =>
            commands.updateTask(childId, [{ field: 'parentTask', value: parent.id }]),
        );
        return result.isOk();
    };

    updateEvent = (id: string, patches: EventPatch[]): void => {
        void store.mutate('Failed to update event', () => commands.updateEvent(id, patches));
    };

    handleTitleChange = (value: string): void => {
        const task = this.currentTask;
        if (task) {
            if (this.isNewTask && this.localDraft?.id === task.id) {
                this.localDraft = { ...this.localDraft, title: value };
                if (value.trim() !== '') {
                    this.commitDraft();
                }
                return;
            }
            this.updateTask(task.id, [{ field: 'title', value }]);
            return;
        }
        const event = this.currentEvent;
        if (event) this.updateEvent(event.id, [{ field: 'title', value }]);
    };

    handleTaskQuickEdit = (edit: TaskTitleQuickEdit): void => {
        const task = this.currentTask;
        if (!task) return;
        const patches = buildTaskQuickEditPatches(task, edit);
        if (this.isNewTask && this.localDraft?.id === task.id) {
            if (patches.length > 0) {
                this.localDraft = applyTaskPatchesLocally(this.localDraft, patches);
                this.draftDirty = true;
            }
            if (this.localDraft.title.trim() !== '' || this.draftDirty) {
                this.commitDraft('Untitled');
            }
            return;
        }
        if (patches.length === 0) return;
        this.updateTask(task.id, patches);
    };

    handleDescriptionChange = (value: string): void => {
        const task = this.currentTask;
        if (task) {
            this.updateTask(task.id, [{ field: 'notes', value: value || null }]);
            return;
        }
        const event = this.currentEvent;
        if (event) this.updateEvent(event.id, [{ field: 'description', value: value || null }]);
    };

    handleDelete = (): void => {
        if (this.isReadOnly) return;
        const task = this.currentTask;
        if (task) {
            if (this.isNewTask) {
                this.localDraft = undefined;
                this.draftDirty = false;
                this.onClose();
                return;
            }
            void store.mutate('Failed to delete task', () => commands.deleteTask(task.id));
            this.onClose();
            return;
        }
        const event = this.currentEvent;
        if (!event) return;
        if (isRecurring(event)) {
            this.eventPendingAction = event;
            const target = this.getTarget();
            this.eventPendingStart = target?.type === 'event' ? target.occurrenceStart : undefined;
            this.recurringAction = 'delete';
            this.recurringModalOpen = true;
            return;
        }
        void store.mutate('Failed to delete event', () => commands.deleteEvent(event.id, 'all', null));
        this.onClose();
    };

    handleConvertToTask = (): void => {
        if (this.isReadOnly) return;
        const event = this.currentEvent;
        if (!event) return;
        const target = this.getTarget();
        const occurrenceStart = target?.type === 'event' ? target.occurrenceStart : undefined;

        if (isRecurring(event)) {
            this.eventPendingAction = event;
            this.eventPendingStart = occurrenceStart;
            this.recurringAction = 'convert';
            this.recurringModalOpen = true;
            return;
        }

        void this.convertEvent(event, 'all', undefined);
    };

    private async convertEvent(
        event: AppEvent,
        scope: EventScope,
        occurrenceStart: string | undefined,
    ): Promise<void> {
        const taskList = resolveDefaultCalendar(
            this.calendars,
            'VTODO',
            store.settings?.default_task_list,
        );
        if (taskList === undefined) {
            notifyError('Convert to task: no writable task list is available.');
            return;
        }

        const start = scope === 'all'
            ? eventStartDate(event)
            : occurrenceStart?.slice(0, 10) ?? eventStartDate(event);
        if (start === undefined) {
            notifyError('Convert to task: the event has no start date.');
            return;
        }

        const task: AppTask = {
            id: crypto.randomUUID(),
            title: event.title,
            status: 'todo',
            priority: event.priority ?? DEFAULT_TASK_PRIORITY,
            tags: event.tags?.map((tag) => ({ id: crypto.randomUUID(), name: tag.name })),
            notes: event.description,
            start,
        };

        const deleteStart = isRecurring(event) ? (occurrenceStart ?? null) : null;
        const result = await store.mutate('Failed to convert event to task', () =>
            commands.convertEventToTask(event.id, scope, deleteStart, task),
        );
        if (result.isErr()) return;
        this.onConverted(task);
    }

    handleRecurringConfirm = (scope: EventScope): void => {
        this.recurringModalOpen = false;
        const pending = this.eventPendingAction;
        const action = this.recurringAction;
        if (!pending) {
            this.onClose();
            return;
        }

        const occurrenceStart = this.eventPendingStart;
        this.eventPendingAction = undefined;
        this.eventPendingStart = undefined;
        this.recurringAction = 'delete';

        if (action === 'convert') {
            void this.convertEvent(pending, scope, occurrenceStart);
            return;
        }

        void store.mutate('Failed to delete event', () =>
            commands.deleteEvent(pending.id, scope, occurrenceStart ?? null),
        );
        this.onClose();
    };

    handleRecurringCancel = (): void => {
        this.recurringModalOpen = false;
        this.recurringAction = 'delete';
        this.eventPendingAction = undefined;
        this.eventPendingStart = undefined;
    };
}

export function createInspectorState(
    getTarget: () => InspectorTarget | undefined,
    onClose: () => void,
    onConverted?: (task: AppTask) => void,
    getCalendars?: () => AppCalendar[] | undefined,
    onDraftCommitted?: (task: AppTask) => void,
): InspectorPaneState {
    return new InspectorPaneState(getTarget, onClose, onConverted, getCalendars, onDraftCommitted);
}
