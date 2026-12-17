<script lang="ts">
    import { store } from '../../lib/store.svelte';
    import { persistedKeys } from '../../lib/persisted.svelte';
    import type { AppTask, EventInstance, TaskPatch } from '../../lib/domain';
    import { buildNewEvent, DEFAULT_TASK_PRIORITY } from '../../lib/domain';
    import { parseLocalYmd } from '../../lib/time';
    import { commands } from '../../lib/safeInvoke.svelte';
    import { useActiveCalendars } from '../../lib/sharedQueries.svelte';
    import type { InspectorTarget } from '../../components/inspector-pane/state.svelte';

    import SplitPane from '../../components/SplitPane.svelte';
    import TaskListPane from '../../components/tasklist/TaskListPane.svelte';
    import InspectorPane from '../../components/inspector-pane/InspectorPane.svelte';
    import RecurringActionModal from '../../components/RecurringActionModal.svelte';
    import DateGrid from './date-grid/DateGrid.svelte';
    import DayTimeline from './day-timeline/DayTimeline.svelte';
    import { stopwatchState } from '../do/stopwatch/engine.svelte';
    import {
        createEventDragController,
        createTaskDragController,
        createTaskMarkerDragController,
    } from './drag/controllers.svelte';
    import type { TaskScheduleSlot } from './drag/payloads';
    import type { DragState } from './drag/pointer.svelte';
    import { createReschedulePrompt } from './drag/reschedule.svelte';
    let dragState = $state<DragState | undefined>(undefined);

    const reschedulePrompt = createReschedulePrompt();

    const startEventDrag = createEventDragController({
        setDragState: (ds) => { dragState = ds; },
        onReschedule: (event, payload) => {
            reschedulePrompt.request(
                event,
                payload.startTime,
                payload.endTime,
                payload.isAllDay,
                'Failed to move event',
            );
        },
    });

    let inspectorState = $state<InspectorTarget | undefined>(undefined);

    const calendarsQuery = useActiveCalendars();
    let calendars = $derived(calendarsQuery.data ?? []);

    function scheduleTask(task: { id: string; title: string }, slot: TaskScheduleSlot) {
        const event = buildNewEvent(parseLocalYmd(slot.date), {
            startMinutes: slot.minute,
            endMinutes: slot.minute + slot.duration,
            title: task.title,
            taskId: task.id,
        });
        inspectorState = { type: 'event', id: event.id, draft: event };
        void store
            .mutate('Failed to schedule task', () => commands.createEvent(event))
            .then((result) => {
                if (result.isErr() && inspectorState?.id === event.id) inspectorState = undefined;
            });
    }

    const startTaskDrag = createTaskDragController({
        setDragState: (ds) => { dragState = ds; },
        defaultDuration: () => store.settings?.default_task_duration || 30,
        onSetStart: (task, date) => {
            void store.mutate('Failed to set task start', () =>
                commands.updateTask(task.id, [{ field: 'start', value: date }]));
        },
        onSchedule: (task, slot) => scheduleTask(task, slot),
    });

    const startTaskMarkerDrag = createTaskMarkerDragController({
        setDragState: (ds) => { dragState = ds; },
        defaultDuration: () => store.settings?.default_task_duration || 30,
        onMoveDate: (marker, field, value) => {
            const label = field === 'due'
                ? 'Failed to move task due date'
                : 'Failed to move task start date';
            void store.mutate(label, () =>
                commands.updateTask(marker.taskId, [{ field, value }]));
        },
        onSchedule: (marker, slot) => scheduleTask({ id: marker.taskId, title: marker.title }, slot),
    });

    function onAddTask(defaults?: Partial<AppTask>) {
        const newTask: AppTask = {
            id: crypto.randomUUID(),
            title: defaults?.title ?? '',
            ...defaults,
            status: defaults?.status ?? 'todo',
            priority: defaults?.priority ?? DEFAULT_TASK_PRIORITY,
        };
        inspectorState = { type: 'task', id: newTask.id, draft: newTask, isNew: true };
    }

    function onDeleteTask(id: string) {
        void store.mutate('Failed to delete task', () => commands.deleteTask(id));
        if (inspectorState?.id === id) inspectorState = undefined;
    }

    async function onAddEvent(
        date: Date,
        startMins?: number,
        endMins?: number,
    ): Promise<string | undefined> {
        const newEvent = buildNewEvent(date, {
            startMinutes: startMins,
            endMinutes: endMins,
        });
        inspectorState = { type: 'event', id: newEvent.id, draft: newEvent };
        const result = await store.mutate('Failed to create event', () => commands.createEvent(newEvent));
        if (result.isOk()) return newEvent.id;
        if (inspectorState?.id === newEvent.id) inspectorState = undefined;
        return undefined;
    }

    function onEventClick(ev: EventInstance) {
        inspectorState = { type: 'event', id: ev.id, occurrenceStart: ev.occurrenceStart };
    }
</script>

<main class="main" style="position: relative; display: flex; flex-direction: column;">

    {#if store.error}
        <div style="padding: 20px; color: var(--tag-red); font-family: monospace;">
            Error loading data from backend: {store.error}
        </div>
    {:else if !store.loaded}
        <div style="padding: 20px;">Loading...</div>
    {:else}
        <SplitPane
            direction="horizontal"
            defaultSize={360}
            minSize={200}
            snapThreshold={50}
            persistKey={persistedKeys.planTaskPaneSize}
        >
            {#snippet pane1()}
                <div style="height: 100%; display: flex; flex-direction: column;">
                    <TaskListPane
                        {calendars}
                        onDragStart={startTaskDrag}
                        {onAddTask}
                        {onDeleteTask}
                        selectedTaskId={inspectorState?.type === 'task' ? inspectorState.id : undefined}
                        activeTaskId={stopwatchState.taskId}
                        onStartTask={(task: AppTask) => {
                            void stopwatchState.startTask(task);
                        }}
                        onUpdateTask={(id: string, patches: TaskPatch[]) => {
                            void store.mutate('Failed to update task', () => commands.updateTask(id, patches));
                        }}
                        onTaskClick={(task: AppTask) => {
                            inspectorState = { type: 'task', id: task.id };
                        }}
                    />
                </div>
            {/snippet}

            {#snippet pane2()}
                <div class="right-pane" style="height: 100%; display: flex; flex-direction: column;">
                    <SplitPane
                        direction="vertical"
                        defaultSize={450}
                        minSize={150}
                        snapThreshold={60}
                        persistKey={persistedKeys.planCalendarSplitSize}
                    >
                        {#snippet pane1()}
                            <DateGrid
                                {calendars}
                                {dragState}
                                selectedEventId={inspectorState?.type === 'event' ? inspectorState.id : undefined}
                                onEventDragStart={startEventDrag}
                                onTaskDragStart={startTaskMarkerDrag}
                                {onAddEvent}
                                {onEventClick}
                                onEventResize={(instance, range) => {
                                    reschedulePrompt.request(
                                        instance,
                                        range.startDate,
                                        range.endDateExclusive,
                                        true,
                                        'Failed to resize event',
                                    );
                                }}
                                onTaskClick={(marker) => {
                                    inspectorState = { type: 'task', id: marker.taskId };
                                }}
                            />
                        {/snippet}

                        {#snippet pane2()}
                            <DayTimeline
                                {calendars}
                                {dragState}
                                selectedEventId={inspectorState?.type === 'event' ? inspectorState.id : undefined}
                                onEventDragStart={startEventDrag}
                                onEventResize={(instance, startTime, endTime) => {
                                    reschedulePrompt.request(
                                        instance,
                                        startTime,
                                        endTime,
                                        false,
                                        'Failed to resize event',
                                    );
                                }}
                                {onEventClick}
                                {onAddEvent}
                            />
                        {/snippet}
                    </SplitPane>
                </div>
            {/snippet}
        </SplitPane>
        <InspectorPane
            {inspectorState}
            {calendars}
            onClose={() => { inspectorState = undefined; }}
            onConverted={(target) => { inspectorState = target; }}
            onSelect={(target) => { inspectorState = target; }}
            onDraftCommitted={(target) => {
                if (inspectorState?.id === target.id) inspectorState = target;
            }}
        />

        <RecurringActionModal
            isOpen={reschedulePrompt.isOpen}
            actionType="move"
            modes={['this', 'all']}
            onConfirm={reschedulePrompt.confirm}
            onCancel={reschedulePrompt.cancel}
        />
    {/if}
</main>
