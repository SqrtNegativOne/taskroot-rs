<script lang="ts">
    import { tick, untrack } from 'svelte';
    import type { AppCalendar, AppTask, TaskPatch } from '../../lib/domain';
    import Icon from '../Icon.svelte';
    import TaskCircle from '../TaskCircle.svelte';
    import SubtaskConnectPanel from './SubtaskConnectPanel.svelte';
    import {
        connectableSubtaskCandidates,
        directSubtasks,
        isTaskInReadOnlyCalendar,
        subtaskProgress,
    } from './subtasks';
    import './subtasks.css';

    interface Props {
        task: AppTask;
        tasks: AppTask[];
        calendars?: AppCalendar[];
        readOnly?: boolean;
        onUpdateTask: (id: string, patches: TaskPatch[]) => void;
        onCreateSubtask: (title: string) => Promise<boolean>;
        onConnectSubtask: (childId: string) => Promise<boolean>;
        onSelectTask?: (target: AppTask) => void;
    }

    let {
        task,
        tasks,
        calendars = [],
        readOnly = false,
        onUpdateTask,
        onCreateSubtask,
        onConnectSubtask,
        onSelectTask,
    }: Props = $props();

    let newTitle = $state('');
    let isAdding = $state(false);
    let connectOpen = $state(false);
    let connectingIds = $state<string[]>([]);
    let addInputRef = $state<HTMLInputElement | null>(null);
    let lastTaskId = untrack(() => task.id);

    $effect(() => {
        if (task.id !== lastTaskId) {
            lastTaskId = task.id;
            newTitle = '';
            connectOpen = false;
            connectingIds = [];
        }
    });

    let taskById = $derived.by(() => {
        const map = new Map<string, AppTask>();
        for (const item of tasks) map.set(item.id, item);
        return map;
    });
    let subtasks = $derived(directSubtasks(task.id, tasks));
    let progress = $derived(subtaskProgress(subtasks));
    let connectable = $derived(connectableSubtaskCandidates(task, tasks, calendars));
    let trimmedNewTitle = $derived(newTitle.trim());

    async function createSubtask(title: string): Promise<boolean> {
        if (readOnly || isAdding || !title.trim()) return false;
        isAdding = true;
        try {
            return await onCreateSubtask(title);
        } finally {
            isAdding = false;
        }
    }

    async function submitQuickAdd(): Promise<void> {
        const ok = await createSubtask(trimmedNewTitle);
        if (ok) {
            newTitle = '';
            await tick();
            addInputRef?.focus();
        }
    }

    async function connectCandidate(candidate: AppTask): Promise<boolean> {
        if (readOnly || connectingIds.includes(candidate.id)) return false;
        connectingIds = [...connectingIds, candidate.id];
        try {
            return await onConnectSubtask(candidate.id);
        } finally {
            connectingIds = connectingIds.filter((id) => id !== candidate.id);
        }
    }

    function toggleSubtaskDone(subtask: AppTask): void {
        if (readOnly || isTaskInReadOnlyCalendar(subtask, calendars)) return;
        const nextStatus = subtask.status === 'done' ? 'todo' : 'done';
        onUpdateTask(subtask.id, [{ field: 'status', value: nextStatus }]);
    }

    function unlinkSubtask(subtask: AppTask): void {
        if (readOnly || isTaskInReadOnlyCalendar(subtask, calendars)) return;
        onUpdateTask(subtask.id, [{ field: 'parentTask', value: null }]);
    }

    function handleAddKeyDown(e: KeyboardEvent): void {
        if (e.key === 'Enter') {
            e.preventDefault();
            void submitQuickAdd();
            return;
        }
        if (e.key === 'Escape' && newTitle) {
            e.preventDefault();
            e.stopPropagation();
            newTitle = '';
        }
    }
</script>

<section
    class="inspector-subtasks"
    class:is-disabled={readOnly}
    aria-label="Subtasks"
    data-field="Subtasks"
>
    <div class="inspector-subtasks-hd">
        <span class="inspector-field-icon" aria-hidden="true">
            <Icon name="checklist" size={18} />
        </span>
        <span class="inspector-subtasks-title">
            Subtasks
            {#if progress.total > 0}
                <span class="inspector-subtasks-count" aria-label={`${progress.done} of ${progress.total} done`}>
                    {progress.done}/{progress.total}
                </span>
            {/if}
        </span>

        {#if !readOnly}
            <button
                type="button"
                class="inspector-subtasks-connect-btn"
                class:is-active={connectOpen}
                aria-expanded={connectOpen}
                aria-label={connectOpen ? 'Close task search' : 'Connect existing task'}
                onclick={() => { connectOpen = !connectOpen; }}
            >
                <Icon name={connectOpen ? 'close' : 'link'} size={14} />
                {connectOpen ? 'Close' : 'Connect'}
            </button>
        {/if}
    </div>

    {#if subtasks.length > 0}
        <ul class="inspector-subtasks-list">
            {#each subtasks as subtask (subtask.id)}
                {@const isDone = subtask.status === 'done'}
                {@const subReadOnly = readOnly || isTaskInReadOnlyCalendar(subtask, calendars)}
                <li class="inspector-subtask-row" class:is-done={isDone}>
                    <TaskCircle
                        size="sm"
                        priority={subtask.priority ?? undefined}
                        isDoneOrChecking={isDone}
                        disabled={subReadOnly}
                        ariaLabel={`Toggle subtask ${subtask.title}`}
                        onclick={() => toggleSubtaskDone(subtask)}
                    />
                    {#if onSelectTask}
                        <button
                            type="button"
                            class="inspector-subtask-title"
                            title={subtask.title}
                            onclick={() => onSelectTask(subtask)}
                        >
                            {subtask.title}
                        </button>
                    {:else}
                        <span class="inspector-subtask-title" title={subtask.title}>
                            {subtask.title}
                        </span>
                    {/if}
                    {#if !subReadOnly}
                        <button
                            type="button"
                            class="inspector-subtask-unlink"
                            aria-label={`Unlink subtask ${subtask.title}`}
                            title="Disconnect subtask"
                            onclick={() => unlinkSubtask(subtask)}
                        >
                            <Icon name="link_off" size={14} />
                        </button>
                    {/if}
                </li>
            {/each}
        </ul>
    {/if}

    {#if connectOpen && !readOnly}
        <SubtaskConnectPanel
            candidates={connectable}
            {taskById}
            {connectingIds}
            {isAdding}
            onConnect={connectCandidate}
            onCreate={createSubtask}
            onClose={() => { connectOpen = false; }}
        />
    {/if}

    {#if !readOnly}
        <div class="inspector-subtasks-add">
            <span class="inspector-subtasks-add-icon" aria-hidden="true">
                <Icon name="add" size={16} />
            </span>
            <input
                bind:this={addInputRef}
                type="text"
                class="inspector-subtasks-add-input"
                placeholder="Add subtask..."
                aria-label="Add subtask"
                bind:value={newTitle}
                onkeydown={handleAddKeyDown}
            />
            {#if trimmedNewTitle}
                <button
                    type="button"
                    class="inspector-subtasks-add-submit"
                    disabled={isAdding}
                    onclick={() => void submitQuickAdd()}
                >
                    Add
                </button>
            {/if}
        </div>
    {/if}
</section>
