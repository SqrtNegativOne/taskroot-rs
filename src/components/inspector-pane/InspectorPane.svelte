<script lang="ts">
    import './inspector.css';
    import { clickOutside } from '../../lib/clickOutside';
    import type { AppCalendar, AppTask } from '../../lib/domain';
    import { notifyError } from '../../lib/toast';
    import DescriptionInput from '../inputs/DescriptionInput.svelte';
    import InspectorEventFields from './InspectorEventFields.svelte';
    import InspectorTaskFields from './InspectorTaskFields.svelte';
    import InspectorTitle from './InspectorTitle.svelte';
    import RecurringActionModal from '../RecurringActionModal.svelte';
    import { createInspectorState, type InspectorTarget } from './state.svelte';

    let {
        inspectorState,
        calendars,
        onClose,
        onConverted,
        onDraftCommitted,
        onSelect,
    }: {
        inspectorState?: InspectorTarget;
        calendars?: AppCalendar[];
        onClose: () => void;
        onConverted?: (target: InspectorTarget) => void;
        onDraftCommitted?: (target: InspectorTarget) => void;
        onSelect?: (target: InspectorTarget) => void;
    } = $props();

    let paneRef = $state<HTMLDivElement | null>(null);

    const inspector = createInspectorState(
        () => inspectorState,
        () => onClose(),
        (task) => {
            if (onConverted) {
                onConverted({ type: 'task', id: task.id, draft: task });
                return;
            }
            onClose();
        },
        () => calendars,
        (task) => {
            onDraftCommitted?.({ type: 'task', id: task.id, draft: task });
        },
    );

    function closeInspector(): void {
        if (
            document.activeElement instanceof HTMLElement &&
            paneRef?.contains(document.activeElement)
        ) {
            document.activeElement.blur();
        }
        inspector.flushDraftBeforeClose();
        onClose();
    }

    function selectRelatedTask(target: AppTask): void {
        if (!onSelect) return;
        inspector.flushDraftBeforeClose();
        onSelect({ type: 'task', id: target.id, draft: target });
    }

    const currentTask = $derived(inspector.currentTask);
    const currentEvent = $derived(inspector.currentEvent);
    const currentItem = $derived(inspector.currentItem);
    const isReadOnly = $derived(inspector.isReadOnly);

    function hasOpenPopover(): boolean {
        return document.querySelector('[data-inspector-popover]') !== null;
    }

    $effect(() => {
        if (!currentItem) return;

        function handleKeyDown(e: KeyboardEvent) {
            if (e.key !== 'Escape' || e.defaultPrevented || inspector.recurringModalOpen || hasOpenPopover()) {
                return;
            }
            e.preventDefault();
            closeInspector();
        }

        document.addEventListener('keydown', handleKeyDown);
        return () => { document.removeEventListener('keydown', handleKeyDown); };
    });
</script>

<div
    bind:this={paneRef}
    class="inspector-pane"
    class:is-open={currentItem !== undefined}
    aria-hidden={currentItem === undefined}
    {@attach clickOutside(() => { closeInspector(); }, {
        enabled: Boolean(inspectorState) && !inspector.recurringModalOpen,
        shouldIgnore: hasOpenPopover,
    })}
>
    {#if currentItem}
        <header class="inspector-hd">
            {#key currentItem.id}
                <InspectorTitle
                    value={currentItem.title}
                    onchange={inspector.handleTitleChange}
                    disabled={isReadOnly}
                    isNew={inspector.isNewTask}
                    quickEdit={currentTask && !isReadOnly ? {
                        calendars: inspector.calendars,
                        onCommit: inspector.handleTaskQuickEdit,
                        onError: notifyError,
                    } : undefined}
                />
            {/key}
            <div class="inspector-description">
                <DescriptionInput
                    value={currentTask ? currentTask.notes : currentEvent?.description}
                    onchange={inspector.handleDescriptionChange}
                    disabled={isReadOnly}
                />
            </div>
        </header>

        <div class="inspector-body">
            {#if currentTask}
                <InspectorTaskFields
                    task={currentTask}
                    tasks={inspector.tasks}
                    calendars={inspector.calendars}
                    availableTags={inspector.availableTags}
                    updateTask={inspector.updateTask}
                    createSubtask={(title) => inspector.createSubtask(currentTask, title)}
                    connectSubtask={(childId) => inspector.connectSubtask(currentTask, childId)}
                    onSelectTask={onSelect ? selectRelatedTask : undefined}
                    readOnly={isReadOnly}
                    onDelete={inspector.handleDelete}
                />
            {:else if currentEvent}
                <InspectorEventFields
                    event={currentEvent}
                    tasks={inspector.tasks}
                    calendars={inspector.calendars}
                    availableTags={inspector.availableTags}
                    updateEvent={inspector.updateEvent}
                    readOnly={isReadOnly}
                    onDelete={inspector.handleDelete}
                    onConvert={inspector.handleConvertToTask}
                />
            {/if}

            {#if isReadOnly}
                <p class="inspector-readonly-note">
                    This item is in a read-only calendar.
                </p>
            {/if}
        </div>
    {/if}
</div>

<RecurringActionModal
    isOpen={inspector.recurringModalOpen}
    actionType={inspector.recurringAction}
    onConfirm={inspector.handleRecurringConfirm}
    onCancel={inspector.handleRecurringCancel}
/>
