<script lang="ts">
    import './day-timeline.css';
    import { onMount, untrack } from 'svelte';
    import type { DragState } from '../drag/pointer.svelte';
    import {
        createEventDragController,
        type EventDragStart,
    } from '../drag/controllers.svelte';
    import { createReschedulePrompt } from '../drag/reschedule.svelte';
    import { MINUTES_IN_HOUR, PX_PER_MIN, NUM_DAYS_OPTIONS } from './constants';
    import { resolveStartHour } from '../snapping';
    import type { AppCalendar, EventInstance, AppEventFilter, FilterGroup } from '../../../lib/domain';
    import { calendarsForComponent, emptyFilterGroup, isEventFilterGroup, isEventReadOnly } from '../../../lib/domain';
    import { minutesSinceMidnight, sameDay, ymd } from '../../../lib/time';
    import { bucketEventsByDay } from './bucketing';
    import { layoutEvents } from './layout';
    import TimelineControls from './components/TimelineControls.svelte';
    import DayColumn from './components/DayColumn.svelte';
    import HourGutter from './components/HourGutter.svelte';
    import RecurringActionModal from '../../../components/RecurringActionModal.svelte';
    import { commands, useAutoQuery } from '../../../lib/safeInvoke.svelte';
    import { useActiveCalendars } from '../../../lib/sharedQueries.svelte';
    import { eventInstances } from '../../../lib/queries';
    import { persistState, persistedKeys } from '../../../lib/persisted.svelte';
    import { useNow } from '../../../lib/useNow.svelte';
    import EventFilterButton from '../../../components/EventFilterButton.svelte';
    import { attachDaySnap } from './scrollSnap';
    import { createInfiniteTimeline } from './infiniteTimeline.svelte';
    import { startOfLocalDay } from '../infiniteScroll';
    import { store } from '../../../lib/store.svelte';

    let {
        calendars: propCalendars,
        dragState,
        selectedEventId,
        onEventDragStart,
        onEventResize,
        onEventClick,
        onAddEvent,
        variant = 'plan',
        startHour: propStartHour,
    }: {
        calendars?: AppCalendar[];
        dragState?: DragState;
        selectedEventId?: string;
        onEventDragStart?: EventDragStart;
        onEventResize?: (ev: EventInstance, startTime: string, endTime: string) => void;
        onEventClick?: (ev: EventInstance) => void;
        onAddEvent?: (d: Date, start: number, end: number) => Promise<string | undefined>;
        variant?: 'plan' | 'sidebar';
        startHour?: number;
    } = $props();

    let startHour = $derived(resolveStartHour(propStartHour, store.settings?.earliest_wake_up_time));
    let startMinute = $derived(startHour * MINUTES_IN_HOUR);
    const isFixedDay = $derived(variant === 'sidebar');

    function isNumDaysValue(value: unknown): value is number {
        return typeof value === 'number' && NUM_DAYS_OPTIONS.includes(value);
    }

    let localDragState = $state<DragState | undefined>(undefined);
    const localReschedulePrompt = createReschedulePrompt();

    const localStartEventDrag = createEventDragController({
        setDragState: (ds) => { localDragState = ds; },
        onReschedule: (instance, payload) => {
            if (isEventReadOnlyById(instance.id)) return;
            localReschedulePrompt.request(
                instance,
                payload.startTime,
                payload.endTime,
                payload.isAllDay,
                'Failed to move event',
            );
        },
    });

    function localResizeEvent(instance: EventInstance, startTime: string, endTime: string) {
        if (isEventReadOnlyById(instance.id)) return;
        localReschedulePrompt.request(
            instance,
            startTime,
            endTime,
            false,
            'Failed to resize event',
        );
    }

    let effectiveDragState = $derived(dragState ?? localDragState);
    let effectiveEventDragStart = $derived(onEventDragStart ?? localStartEventDrag);
    let effectiveResizeEvent = $derived(onEventResize ?? localResizeEvent);

    function isEventReadOnlyById(id: string): boolean {
        return (eventsQuery.data ?? []).some(
            (ev) => ev.id === id && isEventReadOnly(ev, calendars),
        );
    }

    function handleToggleTask(taskId: string) {
        const currentStatus = (eventsQuery.data ?? []).find((ev) => ev.taskId === taskId)?.taskStatus;
        const nextStatus = currentStatus === 'done' ? 'todo' : 'done';
        void store.mutate('Failed to update task', () =>
            commands.updateTask(taskId, [{ field: 'status', value: nextStatus }]),
        );
    }

    let eventFilters = $state<FilterGroup<AppEventFilter>>(emptyFilterGroup());
    let numDays = $state(1);
    let filterOpen = $state(false);
    const now = useNow(60_000);
    let today = $derived(new Date(now.ms));

    const timelineKeys = untrack(() =>
        variant === 'sidebar'
            ? { filters: persistedKeys.sidebarTimelineFilters, numDays: undefined }
            : { filters: persistedKeys.dayTimelineFilters, numDays: persistedKeys.dayTimelineNumDays },
    );

    persistState(
        timelineKeys.filters,
        () => eventFilters,
        (stored) => { eventFilters = stored; },
        { isValid: isEventFilterGroup },
    );
    if (timelineKeys.numDays) {
        persistState(
            timelineKeys.numDays,
            () => numDays,
            (stored) => { numDays = stored; },
            { isValid: isNumDaysValue },
        );
    }

    const timeline = createInfiniteTimeline(() => numDays);
    let dates: Date[] = $derived(isFixedDay ? [startOfLocalDay(today)] : timeline.dates);

    const eventsQuery = useAutoQuery(commands.queryEventInstances, () =>
        eventInstances(timeline.dateRange, eventFilters, ''), { debounceMs: 150, scope: ['events', 'tasks'] });

    const ownCalendarsQuery = untrack(() => propCalendars === undefined)
        ? useActiveCalendars()
        : undefined;

    let calendars = $derived(calendarsForComponent(propCalendars ?? ownCalendarsQuery?.data ?? [], 'VEVENT'));

    let planLayout = $derived.by(() => {
        const layoutMap: Record<string, import('./types').LaidEvent[]> = {};
        for (const date of dates) {
            layoutMap[ymd(date)] = [];
        }

        const bucketed = bucketEventsByDay(eventsQuery.data ?? [], dates);

        for (const [dateStr, bucketEvents] of Object.entries(bucketed)) {
            layoutMap[dateStr] = layoutEvents(
                bucketEvents.filter((ev) => ev.endMins > startMinute),
            );
        }

        return layoutMap;
    });

    let scrollRef = $state<HTMLDivElement | null>(null);
    const AUTO_SCROLL_LEAD_MINUTES = 120;
    onMount(() => {
        if (!scrollRef) return;
        const scrollMins = Math.max(
            0,
            minutesSinceMidnight(new Date()) - AUTO_SCROLL_LEAD_MINUTES - startMinute,
        );
        scrollRef.scrollTop = scrollMins * PX_PER_MIN;
        if (isFixedDay) return;
        // Attach the infinite-scroll controller first so scrollend recenters
        // before day snapping starts its smooth alignment animation.
        const detachTimeline = timeline.attach(scrollRef);
        const detachSnap = attachDaySnap(scrollRef, {
            onBeforeSnap: timeline.settle,
            onSnapStart: timeline.beginSnap,
        });
        return () => {
            detachSnap();
            detachTimeline();
        };
    });

    const weekdayFormat = new Intl.DateTimeFormat('en-US', { weekday: 'short' });
    const monthFormat = new Intl.DateTimeFormat('en-US', { month: 'short' });
    const dayOfMonthFormat = new Intl.DateTimeFormat('en-US', { day: 'numeric' });

    function formatDayHeader(d: Date): string {
        const weekday = weekdayFormat.format(d).toLowerCase();
        const day = dayOfMonthFormat.format(d);
        if (d.getDate() === 1) {
            return `${weekday}, ${monthFormat.format(d).toLowerCase()} ${day}`;
        }
        return `${weekday}, ${day}`;
    }

    function isWeekend(d: Date): boolean {
        const day = d.getDay();
        return day === 0 || day === 6;
    }
</script>

<section class="day-pane" class:is-fixed-day={isFixedDay}>
    {#snippet filterMenu()}
        <EventFilterButton
            bind:filters={eventFilters}
            {calendars}
            align="left"
            onOpenChange={(isOpen) => { filterOpen = isOpen; }}
        />
    {/snippet}

    <div class="day-scroll" bind:this={scrollRef}>
        <div
            class="day-cols"
            style="--day-count: {dates.length};{!isFixedDay && timeline.colWidth > 0 ? ` --day-col-w: ${timeline.colWidth}px;` : ''}"
        >
            <div class="day-head">
                <div class="day-gutter">
                    <TimelineControls
                        viewDate={timeline.viewDate}
                        {today}
                        setTimelineDate={(d: Date) => { timeline.goToDate(d); }}
                        {filterMenu}
                        {numDays}
                        setNumDays={(n: number) => { numDays = n; }}
                        fixedDay={isFixedDay}
                        keepOpen={filterOpen}
                    />
                </div>
                {#each dates as d (ymd(d))}
                    <div
                        class="day-head-cell"
                        class:is-today={sameDay(d, today)}
                        class:is-weekend={isWeekend(d)}
                        data-day={ymd(d)}
                    >
                        <span class="day-head-label">{formatDayHeader(d)}</span>
                    </div>
                {/each}
            </div>
            <div class="day-row">
                <div class="day-gutter day-gutter-hours"><HourGutter {startHour} /></div>
                {#each dates as d (ymd(d))}
                    <DayColumn
                        date={d}
                        {today}
                        laid={planLayout[ymd(d)] ?? []}
                        {startHour}
                        dragState={effectiveDragState}
                        {selectedEventId}
                        onResizeEvent={effectiveResizeEvent}
                        onEventDragStart={effectiveEventDragStart}
                        {onEventClick}
                        {onAddEvent}
                        onToggleTask={handleToggleTask}
                        calendars={calendars}
                        nowMs={now.ms}
                        weekend={isWeekend(d)}
                    />
                {/each}
            </div>
        </div>
    </div>

    <RecurringActionModal
        isOpen={localReschedulePrompt.isOpen}
        actionType="move"
        modes={['this', 'all']}
        onConfirm={localReschedulePrompt.confirm}
        onCancel={localReschedulePrompt.cancel}
    />
</section>
