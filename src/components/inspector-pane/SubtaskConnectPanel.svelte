<script lang="ts">
    import { onMount, tick } from 'svelte';
    import type { AppTask } from '../../lib/domain';
    import Icon from '../Icon.svelte';
    import { searchTasks } from './subtasks';
    import './subtasks.css';

    interface Props {
        candidates: AppTask[];
        taskById: ReadonlyMap<string, AppTask>;
        connectingIds: readonly string[];
        isAdding: boolean;
        onConnect: (candidate: AppTask) => Promise<boolean>;
        onCreate: (title: string) => Promise<boolean>;
        onClose: () => void;
    }

    let {
        candidates,
        taskById,
        connectingIds,
        isAdding,
        onConnect,
        onCreate,
        onClose,
    }: Props = $props();

    const uid = $props.id();
    const listboxId = `${uid}-connect-subtask-listbox`;

    let searchQuery = $state('');
    let highlightedIndex = $state(0);
    let searchInputRef = $state<HTMLInputElement | null>(null);

    let filtered = $derived(searchTasks(candidates, searchQuery));
    let activeIndex = $derived(
        filtered.length === 0
            ? -1
            : Math.max(0, Math.min(highlightedIndex, filtered.length - 1)),
    );
    let activeDescendant = $derived(
        activeIndex >= 0 ? `${listboxId}-opt-${activeIndex}` : undefined,
    );
    let trimmedQuery = $derived(searchQuery.trim());

    onMount(() => {
        searchInputRef?.focus();
    });

    async function handlePick(candidate: AppTask): Promise<void> {
        const ok = await onConnect(candidate);
        if (ok) {
            searchQuery = '';
            highlightedIndex = 0;
            await tick();
            searchInputRef?.focus();
        }
    }

    async function handleCreate(): Promise<void> {
        if (!trimmedQuery || isAdding) return;
        const ok = await onCreate(trimmedQuery);
        if (ok) {
            searchQuery = '';
            highlightedIndex = 0;
            await tick();
            searchInputRef?.focus();
        }
    }

    function handleKeyDown(e: KeyboardEvent): void {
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
                e.preventDefault();
                const picked = activeIndex >= 0 ? filtered[activeIndex] : undefined;
                if (picked) void handlePick(picked);
                else if (trimmedQuery) void handleCreate();
                break;
            }
            case 'Escape':
                e.preventDefault();
                e.stopPropagation();
                onClose();
                break;
            default:
                break;
        }
    }

    function candidateMeta(candidate: AppTask): string | null {
        if (candidate.parentTask) {
            const parentTitle = taskById.get(candidate.parentTask)?.title;
            return parentTitle ? `in ${parentTitle}` : null;
        }
        const firstTag = candidate.tags?.[0]?.name;
        return firstTag ? `#${firstTag}` : null;
    }
</script>

<div class="inspector-task-search-panel">
    <div class="inspector-task-search-bar">
        <Icon name="search" size={14} style="color: var(--fg-dim);" />
        <input
            bind:this={searchInputRef}
            type="text"
            class="inspector-task-search-input"
            placeholder="Search tasks to connect..."
            role="combobox"
            aria-label="Search tasks to connect"
            aria-autocomplete="list"
            aria-expanded={true}
            aria-controls={listboxId}
            aria-activedescendant={activeDescendant}
            bind:value={searchQuery}
            oninput={() => { highlightedIndex = 0; }}
            onkeydown={handleKeyDown}
        />
    </div>

    <div
        id={listboxId}
        role="listbox"
        aria-label="Connectable tasks"
        class="inspector-task-search-list"
    >
        {#if filtered.length === 0}
            <div class="inspector-task-search-empty">
                <span>{trimmedQuery ? 'No matching tasks' : 'No other tasks available to connect'}</span>
                {#if trimmedQuery}
                    <button
                        type="button"
                        class="inspector-task-search-create"
                        disabled={isAdding}
                        onclick={() => void handleCreate()}
                    >
                        <Icon name="add" size={14} />
                        Create "{trimmedQuery}" as subtask
                    </button>
                {/if}
            </div>
        {:else}
            {#each filtered as candidate, index (candidate.id)}
                {@const isDone = candidate.status === 'done'}
                {@const meta = candidateMeta(candidate)}
                <button
                    type="button"
                    id={`${listboxId}-opt-${index}`}
                    role="option"
                    aria-selected={index === activeIndex}
                    class="inspector-task-search-option"
                    class:is-active={index === activeIndex}
                    class:is-done={isDone}
                    disabled={connectingIds.includes(candidate.id)}
                    onmouseenter={() => { highlightedIndex = index; }}
                    onclick={() => void handlePick(candidate)}
                >
                    <Icon
                        name={isDone ? 'check_circle' : 'radio_button_unchecked'}
                        size={14}
                        style="color: var(--fg-dim); flex-shrink: 0;"
                    />
                    <span class="inspector-task-search-option-title">
                        {candidate.title}
                    </span>
                    {#if meta}
                        <span class="inspector-task-search-option-meta">{meta}</span>
                    {/if}
                </button>
            {/each}
        {/if}
    </div>
</div>
