<script lang="ts">
    import { tick, untrack } from 'svelte';
    import { clickOutside } from '../../lib/clickOutside';
    import type { AppTask } from '../../lib/domain';
    import Icon from '../Icon.svelte';
    import InspectorField from './InspectorField.svelte';
    import { parentCandidates, searchTasks } from './subtasks';
    import './subtasks.css';

    interface Props {
        task: AppTask;
        tasks: AppTask[];
        readOnly?: boolean;
        onChangeParent: (parentId: string | null) => void;
        onSelectTask?: (target: AppTask) => void;
    }

    let {
        task,
        tasks,
        readOnly = false,
        onChangeParent,
        onSelectTask,
    }: Props = $props();

    const uid = $props.id();
    const listboxId = `${uid}-parent-listbox`;

    let open = $state(false);
    let query = $state('');
    let highlightedIndex = $state(0);
    let searchInputRef = $state<HTMLInputElement | null>(null);
    let lastTaskId = untrack(() => task.id);

    $effect(() => {
        if (task.id !== lastTaskId) {
            lastTaskId = task.id;
            open = false;
            query = '';
            highlightedIndex = 0;
        }
    });

    let currentParent = $derived(
        task.parentTask ? tasks.find((candidate) => candidate.id === task.parentTask) : undefined,
    );
    let candidates = $derived(parentCandidates(task, tasks));
    let filtered = $derived(searchTasks(candidates, query));
    let activeIndex = $derived(
        filtered.length === 0 ? -1 : Math.max(0, Math.min(highlightedIndex, filtered.length - 1)),
    );
    let activeDescendant = $derived(
        open && activeIndex >= 0 ? `${listboxId}-opt-${activeIndex}` : undefined,
    );

    async function toggleOpen(): Promise<void> {
        if (readOnly) return;
        open = !open;
        if (open) {
            query = '';
            highlightedIndex = 0;
            await tick();
            searchInputRef?.focus();
        }
    }

    function close(): void {
        open = false;
        query = '';
        highlightedIndex = 0;
    }

    function choose(parentId: string | null): void {
        if (readOnly) return;
        onChangeParent(parentId);
        close();
    }

    function handleSearchKeyDown(e: KeyboardEvent): void {
        switch (e.key) {
            case 'ArrowDown':
                e.preventDefault();
                if (filtered.length > 0) highlightedIndex = (activeIndex + 1) % filtered.length;
                break;
            case 'ArrowUp':
                e.preventDefault();
                if (filtered.length > 0) {
                    highlightedIndex = (activeIndex - 1 + filtered.length) % filtered.length;
                }
                break;
            case 'Enter': {
                const picked = activeIndex >= 0 ? filtered[activeIndex] : undefined;
                if (picked) {
                    e.preventDefault();
                    choose(picked.id);
                }
                break;
            }
            case 'Escape':
                e.preventDefault();
                e.stopPropagation();
                close();
                break;
            default:
                break;
        }
    }
</script>

<InspectorField icon="account_tree" label="Parent task" disabled={readOnly}>
    <div
        class="inspector-parent-picker"
        {@attach clickOutside(close, { enabled: open })}
    >
        <div class="inspector-picker-row">
            <button
                type="button"
                class="inspector-picker-trigger inspector-parent-trigger"
                class:is-empty={!task.parentTask}
                disabled={readOnly}
                aria-label="Parent task"
                aria-expanded={open}
                onclick={toggleOpen}
            >
                <span class="inspector-picker-label">
                    {currentParent ? currentParent.title : task.parentTask ? task.parentTask : 'No parent'}
                </span>
                <span class="material-symbols-outlined inspector-parent-arrow" aria-hidden="true">
                    arrow_drop_down
                </span>
            </button>

            {#if currentParent && onSelectTask}
                <button
                    type="button"
                    class="inspector-clear"
                    aria-label={`Open parent task ${currentParent.title}`}
                    title="Open parent task"
                    onclick={() => onSelectTask(currentParent)}
                >
                    <Icon name="north_east" size={14} />
                </button>
            {/if}

            {#if task.parentTask && !readOnly}
                <button
                    type="button"
                    class="inspector-clear"
                    aria-label="Clear parent task"
                    title="Remove parent"
                    onclick={() => choose(null)}
                >
                    <Icon name="close" size={14} />
                </button>
            {/if}
        </div>

        {#if open}
            <div class="inspector-parent-dropdown">
                <div class="inspector-task-search-bar">
                    <Icon name="search" size={14} style="color: var(--fg-dim);" />
                    <input
                        bind:this={searchInputRef}
                        type="text"
                        class="inspector-task-search-input"
                        placeholder="Search parent task..."
                        role="combobox"
                        aria-label="Search parent task"
                        aria-autocomplete="list"
                        aria-expanded={true}
                        aria-controls={listboxId}
                        aria-activedescendant={activeDescendant}
                        bind:value={query}
                        oninput={() => { highlightedIndex = 0; }}
                        onkeydown={handleSearchKeyDown}
                    />
                </div>

                <div
                    id={listboxId}
                    role="listbox"
                    aria-label="Parent task options"
                    class="inspector-task-search-list"
                >
                    {#if task.parentTask && !query.trim()}
                        <button
                            type="button"
                            class="inspector-task-search-option"
                            onclick={() => choose(null)}
                        >
                            <Icon name="close" size={14} style="color: var(--fg-dim);" />
                            <span class="inspector-task-search-option-title">None (remove parent)</span>
                        </button>
                    {/if}

                    {#if filtered.length === 0}
                        <div class="inspector-task-search-empty">
                            {query.trim() ? 'No matching tasks' : 'No other tasks available'}
                        </div>
                    {:else}
                        {#each filtered as candidate, index (candidate.id)}
                            {@const isDone = candidate.status === 'done'}
                            <button
                                type="button"
                                id={`${listboxId}-opt-${index}`}
                                role="option"
                                aria-selected={candidate.id === task.parentTask}
                                class="inspector-task-search-option"
                                class:is-active={index === activeIndex}
                                class:is-selected={candidate.id === task.parentTask}
                                class:is-done={isDone}
                                onmouseenter={() => { highlightedIndex = index; }}
                                onclick={() => choose(candidate.id)}
                            >
                                <Icon
                                    name={isDone ? 'check_circle' : 'radio_button_unchecked'}
                                    size={14}
                                    style="color: var(--fg-dim); flex-shrink: 0;"
                                />
                                <span class="inspector-task-search-option-title">
                                    {candidate.title}
                                </span>
                            </button>
                        {/each}
                    {/if}
                </div>
            </div>
        {/if}
    </div>
</InspectorField>
