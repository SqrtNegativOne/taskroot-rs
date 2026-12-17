<script lang="ts">
    import type {
        AppCalendar,
        AppTask,
        AppTaskStatus,
        TaskAlarmTrigger,
        TaskPatch,
        TaskPriority,
    } from '../../lib/domain';
    import { calendarsForComponent, DEFAULT_TASK_PRIORITY } from '../../lib/domain';
    import { localTimeZone, localWallClockToZone } from '../../lib/time';
    import { formatTimestamp, formatTrackedDuration } from './format';
    import NumberInput from '../inputs/NumberInput.svelte';
    import SegmentedControl from '../inputs/SegmentedControl.svelte';
    import SelectInput from '../inputs/SelectInput.svelte';
    import TagsInput from '../inputs/TagsInput.svelte';
    import DatePickerField from './DatePickerField.svelte';
    import InspectorField from './InspectorField.svelte';
    import MetaFooter from './MetaFooter.svelte';
    import ParentTaskField from './ParentTaskField.svelte';
    import RecurrenceEditor from './RecurrenceEditor.svelte';
    import SubtasksSection from './SubtasksSection.svelte';

    interface Props {
        task: AppTask;
        tasks: AppTask[];
        calendars?: AppCalendar[];
        availableTags?: string[];
        updateTask: (id: string, patches: TaskPatch[]) => void;
        createSubtask: (title: string) => Promise<boolean>;
        connectSubtask: (childId: string) => Promise<boolean>;
        onSelectTask?: (target: AppTask) => void;
        readOnly?: boolean;
        onDelete?: () => void;
    }

    let {
        task,
        tasks,
        calendars = [],
        availableTags = [],
        updateTask,
        createSubtask,
        connectSubtask,
        onSelectTask,
        readOnly = false,
        onDelete,
    }: Props = $props();

    const STATUSES = ['todo', 'next-up', 'done', 'cancelled'] as const;

    const PRIORITY_OPTIONS = [
        { value: '0', label: 'ε', ariaLabel: 'No priority', color: 'var(--priority-0)' },
        { value: '1', label: '1', ariaLabel: 'Low priority', color: 'var(--priority-1)' },
        { value: '2', label: '2', ariaLabel: 'Medium priority', color: 'var(--priority-2)' },
        { value: '3', label: '3', ariaLabel: 'High priority', color: 'var(--priority-3)' },
        { value: '4', label: '4', ariaLabel: 'Urgent priority', color: 'var(--priority-4)' },
    ];

    let listOptions = $derived.by(() => {
        const todos = calendarsForComponent(calendars, 'VTODO');
        const current = todos.find(c => c.id === task.remoteCollectionId);
        const writable = todos.filter(c => c.writable);
        const selectable = current && !current.writable ? [...writable, current] : writable;
        const mapped = selectable.map(c => ({
            label: c.summary || c.id,
            value: c.id,
            ...(c.color ? { color: c.color } : {}),
        }));
        if (!task.remoteCollectionId) {
            return [{ label: 'Default list', value: '' }, ...mapped];
        }
        return mapped;
    });

    let dependencyNames = $derived(
        (task.dependencies ?? []).map(id => tasks.find(c => c.id === id)?.title ?? id),
    );

    function isAppTaskStatus(value: string): value is AppTaskStatus {
        return STATUSES.some(status => status === value);
    }

    function isTaskPriority(value: number): value is TaskPriority {
        return Number.isInteger(value) && value >= 0 && value <= 4;
    }

    function handleStatusChange(value: string): void {
        if (!isAppTaskStatus(value)) return;
        updateTask(task.id, [{ field: 'status', value }]);
    }

    function handlePriorityChange(raw: string): void {
        const value = Number(raw);
        if (isTaskPriority(value)) updateTask(task.id, [{ field: 'priority', value }]);
    }

    function handleDateTimeChange(field: 'start' | 'due', value: string | null): void {
        const isTimed = Boolean(value?.includes('T'));
        const hadTimed = Boolean(task.start?.includes('T') || task.due?.includes('T'));
        const promotedTz = isTimed && !hadTimed && !task.timezone
            ? localTimeZone()
            : undefined;
        const targetTz = isTimed ? (promotedTz ?? task.timezone) : undefined;
        const encoded = value ? localWallClockToZone(value, targetTz) : null;
        updateTask(task.id, [
            field === 'start' ? { field: 'start', value: encoded } : { field: 'due', value: encoded },
            ...(promotedTz ? [{ field: 'timezone' as const, value: promotedTz }] : []),
        ]);
    }

    function handleTagsChange(newTags: string[]): void {
        updateTask(task.id, [{
            field: 'tags',
            value: newTags.map(name => ({ id: crypto.randomUUID(), name })),
        }]);
    }

    function formatMinutes(minutes: number): string {
        if (minutes === 0) return 'At';
        if (minutes % 1440 === 0) return `${minutes / 1440}d`;
        if (minutes % 60 === 0) return `${minutes / 60}h`;
        return `${minutes}m`;
    }

    function describeReminder(alarm: TaskAlarmTrigger): string {
        if (alarm.kind === 'absolute') return alarm.at;
        return `${formatMinutes(alarm.minutesBefore)} before ${alarm.anchor}`;
    }
</script>

<InspectorField icon="check_circle" label="Status" disabled={readOnly}>
    <SelectInput
        value={task.status ?? 'todo'}
        onchange={handleStatusChange}
        options={[
            { label: 'Todo', value: 'todo' },
            { label: 'Next Up', value: 'next-up' },
            { label: 'Done', value: 'done' },
            { label: 'Cancelled', value: 'cancelled' },
        ]}
        variant="bare"
        disabled={readOnly}
        ariaLabel="Status"
    />
</InspectorField>

<InspectorField icon="flag" label="Priority" disabled={readOnly}>
    <SegmentedControl
        value={String(task.priority ?? DEFAULT_TASK_PRIORITY)}
        onchange={handlePriorityChange}
        options={PRIORITY_OPTIONS}
        disabled={readOnly}
        ariaLabel="Priority"
    />
</InspectorField>

<InspectorField icon="list" label="List" disabled={readOnly}>
    <SelectInput
        value={task.remoteCollectionId ?? ''}
        onchange={(value) => updateTask(task.id, [{ field: 'remoteCollectionId', value: value || null }])}
        options={listOptions}
        variant="bare"
        disabled={readOnly}
        ariaLabel="List"
    />
</InspectorField>

<InspectorField icon="calendar_month" label="Start" disabled={readOnly}>
    <DatePickerField
        value={task.start}
        timezone={task.timezone}
        placeholder="No start date"
        ariaLabel="Start date"
        timeAriaLabel="Start time"
        disabled={readOnly}
        onchange={(value) => handleDateTimeChange('start', value)}
    />
</InspectorField>

<InspectorField icon="hourglass" label="Deadline" disabled={readOnly}>
    <DatePickerField
        value={task.due}
        timezone={task.timezone}
        placeholder="No due date"
        ariaLabel="Due date"
        timeAriaLabel="Due time"
        disabled={readOnly}
        onchange={(value) => handleDateTimeChange('due', value)}
    />
</InspectorField>

<InspectorField icon="timer" label="Estimate" disabled={readOnly}>
    <div class="inspector-inline">
        <NumberInput
            min={0}
            value={task.est ?? ''}
            onchange={(value) => updateTask(task.id, [{ field: 'est', value: value || null }])}
            variant="bare"
            disabled={readOnly}
            ariaLabel="Estimate in minutes"
            placeholder="No estimate"
        />
        <span class="inspector-suffix">min</span>
    </div>
</InspectorField>

<InspectorField icon="sell" label="Tags" disabled={readOnly}>
    <TagsInput
        id={`tags-${task.id}`}
        tags={task.tags ? task.tags.map(t => t.name) : []}
        suggestions={availableTags}
        onchange={handleTagsChange}
        disabled={readOnly}
        variant="bare"
        ariaLabel="Tags"
    />
</InspectorField>

<ParentTaskField
    {task}
    {tasks}
    {readOnly}
    onChangeParent={(parentId) => updateTask(task.id, [{ field: 'parentTask', value: parentId }])}
    {onSelectTask}
/>

<SubtasksSection
    {task}
    {tasks}
    {calendars}
    {readOnly}
    onUpdateTask={updateTask}
    onCreateSubtask={createSubtask}
    onConnectSubtask={connectSubtask}
    {onSelectTask}
/>

<InspectorField icon="repeat" label="Repeat" disabled={readOnly}>
    <RecurrenceEditor
        value={task.rrule}
        onchange={(value) => updateTask(task.id, [{ field: 'rrule', value: value ?? null }])}
        disabled={readOnly}
    />
</InspectorField>

{#if dependencyNames.length > 0}
    <InspectorField icon="hub" label="Depends on">
        <span class="inspector-readonly-value">{dependencyNames.join(', ')}</span>
    </InspectorField>
{/if}

{#if task.alarms && task.alarms.length > 0}
    <InspectorField icon="notifications" label="Reminders">
        <span class="inspector-readonly-value">
            {task.alarms.map(describeReminder).join(', ')}
        </span>
    </InspectorField>
{/if}

{#if task.timeSpent && task.timeSpent > 0}
    <InspectorField icon="schedule" label="Time spent">
        <span class="inspector-readonly-value">{formatTrackedDuration(task.timeSpent)}</span>
    </InspectorField>
{/if}

{#if task.completedAt}
    <InspectorField icon="task_alt" label="Completed">
        <span class="inspector-readonly-value">{formatTimestamp(task.completedAt)}</span>
    </InspectorField>
{/if}

<MetaFooter
    created={task.added}
    modified={task.updatedAt}
    onDelete={onDelete}
    deleteLabel="Delete task"
    deleteDisabled={readOnly}
/>
