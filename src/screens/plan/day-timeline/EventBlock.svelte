<script lang="ts">
    import {
        COMPACT_EVENT_HEIGHT_PX,
        EVENT_INSET_PX,
        PX_PER_MIN,
        SNAP_MIN,
    } from './constants';
    import type { AppCalendar, EventInstance } from '../../../lib/domain';
    import { isEventInstancePast } from '../../../lib/domain';
    import { resolveEventColor } from '../../../lib/eventColor';
    import { eventColorVars } from '../../../lib/themes/eventTheme.svelte';
    import { formatHhMm } from '../../../lib/time';
    import { MINUTES_PER_DAY, snapPixels } from '../snapping';
    import {
        createPointerGestureRecognizer,
        suppressUpcomingClick,
    } from '../drag/pointer.svelte';
    import TaskCircle from '../../../components/TaskCircle.svelte';

    const MIN_EVENT_HEIGHT_PX = 18;
    const SHORT_EVENT_DURATION_MINS = 30;

    let {
        event,
        startMins,
        endMins,
        lane,
        lanes,
        startMinute = 0,
        selected,
        isDragging = false,
        onResize,
        onDragStart,
        onEventClick,
        onToggleTask,
        readOnly = false,
        calendars = [],
        nowMs = Date.now(),
    }: {
        event: EventInstance;
        startMins: number;
        endMins: number;
        lane: number;
        lanes: number;
        startMinute?: number;
        selected?: boolean;
        isDragging?: boolean;
        onResize?: (event: EventInstance, start: number, end: number) => void;
        onDragStart?: (e: PointerEvent, event: EventInstance) => void;
        onEventClick?: (e: EventInstance) => void;
        onToggleTask?: (taskId: string) => void;
        readOnly?: boolean;
        calendars?: AppCalendar[];
        nowMs?: number;
    } = $props();

    let resizeRange = $state<{ start: number; end: number } | undefined>(undefined);

    const displayStart = $derived(resizeRange?.start ?? startMins);
    const displayEnd = $derived(resizeRange?.end ?? endMins);
    const visibleStart = $derived(Math.max(displayStart, startMinute));
    const visibleDuration = $derived(Math.max(0, displayEnd - visibleStart));
    const slotHeight = $derived(visibleDuration * PX_PER_MIN);
    const top = $derived((visibleStart - startMinute) * PX_PER_MIN + EVENT_INSET_PX);
    const height = $derived(Math.max(slotHeight - 2 * EVENT_INSET_PX, MIN_EVENT_HEIGHT_PX));
    const compact = $derived(slotHeight < COMPACT_EVENT_HEIGHT_PX);
    const isShort = $derived(visibleDuration <= SHORT_EVENT_DURATION_MINS);
    const isPast = $derived(isEventInstancePast(event, nowMs));

    const trackPointerGesture = createPointerGestureRecognizer();

    function clamp(value: number, min: number, max: number) {
        return Math.min(max, Math.max(min, value));
    }

    function onResizeStart(edge: 'top' | 'bottom') {
        return (e: PointerEvent) => {
            if (e.button !== 0) return;
            e.stopPropagation();
            e.preventDefault();
            const startY = e.clientY;
            const startStart = startMins;
            const startEnd = endMins;
            let finalStart = startStart;
            let finalEnd = startEnd;

            trackPointerGesture({
                onMove: (ev) => {
                    const dm = snapPixels(ev.clientY - startY);
                    if (edge === 'bottom') {
                        finalEnd = clamp(startEnd + dm, startStart + SNAP_MIN, MINUTES_PER_DAY);
                        finalStart = startStart;
                    } else {
                        const minStart = Math.min(startStart, startMinute);
                        finalStart = clamp(startStart + dm, minStart, startEnd - SNAP_MIN);
                        finalEnd = startEnd;
                    }
                    resizeRange = { start: finalStart, end: finalEnd };
                },
                onEnd: () => {
                    const changed = finalStart !== startStart || finalEnd !== startEnd;
                    resizeRange = undefined;
                    if (changed) {
                        suppressUpcomingClick();
                        onResize?.(event, finalStart, finalEnd);
                    }
                },
                onCancel: () => {
                    resizeRange = undefined;
                },
            });
        };
    }

    function onBodyDown(e: PointerEvent) {
        if (!(e.target instanceof Element)) return;
        if (e.target.closest('.day-event-handle, .task-circle')) return;
        if (e.button !== 0 || readOnly) return;
        onDragStart?.(e, event);
    }

    function onBodyClick(e: MouseEvent) {
        if (!(e.target instanceof Element)) return;
        if (e.target.closest('.day-event-handle, .task-circle')) return;
        e.stopPropagation();
        onEventClick?.(event);
    }
</script>

<div
    class="day-event"
    class:ev-plan={!!event.taskId}
    class:is-done={event.taskStatus === 'done'}
    class:is-compact={compact}
    class:is-short={isShort && !compact}
    class:is-ghost={isDragging}
    class:is-readonly={readOnly}
    class:is-past={isPast}
    class:is-selected={selected && !isDragging}
    style="
        top: {top}px;
        height: {height}px;
        --event-lane: {lane};
        --event-lanes: {lanes};
        {eventColorVars(resolveEventColor(event, calendars))}
    "
    onpointerdown={isDragging || readOnly ? undefined : onBodyDown}
    onclick={onBodyClick}
>
    <div
        role="separator"
        tabindex="-1"
        class="day-event-handle day-event-handle-top"
        onpointerdown={isDragging || readOnly ? undefined : onResizeStart('top')}
    ></div>

    <div class="day-event-inner">
        <div class="day-event-title" style="display: flex; align-items: center; gap: 4px;">
            {#if event.taskId}
                <TaskCircle
                    size="sm"
                    isDoneOrChecking={event.taskStatus === 'done'}
                    onclick={(e) => {
                        e.stopPropagation();
                        onToggleTask?.(event.taskId!);
                    }}
                />
            {/if}
            {#if event.recurring}
                <span style="flex-shrink: 0; font-size: 14px;">↻</span>
            {/if}
            <span class="day-event-title-text">{event.title}</span>
        </div>
        <div class="day-event-time">
            {formatHhMm(displayStart)} – {formatHhMm(displayEnd)}
        </div>
    </div>

    <div
        role="separator"
        tabindex="-1"
        class="day-event-handle day-event-handle-bottom"
        onpointerdown={isDragging || readOnly ? undefined : onResizeStart('bottom')}
    ></div>
</div>
