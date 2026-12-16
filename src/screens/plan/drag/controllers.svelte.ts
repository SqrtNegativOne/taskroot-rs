import type { AppTask, EventInstance, TaskDateInstance, TaskDateKind } from '../../../lib/domain';
import { MS_PER_MINUTE } from '../../../lib/time';
import { DRAG_THRESHOLD_PX, EVENT_INSET_PX } from '../day-timeline/constants';
import { resizeAllDayRange, type AllDayRange, type SpanEdge } from '../date-grid/spanResize';
import { clampDuration } from '../snapping';
import {
    DEFAULT_DROP_DURATION_MINUTES,
    eventDropPayload,
    taskDropFor,
    taskMarkerDropFor,
    type ReschedulePayload,
    type TaskDrop,
    type TaskMarkerDrop,
    type TaskScheduleSlot,
} from './payloads';
import {
    createDropDragController,
    createPointerGestureRecognizer,
    suppressUpcomingClick,
    type DragState,
} from './pointer.svelte';

const DEFAULT_TASK_BLOCK_MINUTES = 30;

export interface EventDragControllerOptions {
    setDragState: (state: DragState | undefined) => void;
    onReschedule: (event: EventInstance, payload: ReschedulePayload) => void;
}

export type EventDragStart = (event: PointerEvent, instance: EventInstance) => void;

export interface TaskDragControllerOptions {
    setDragState: (state: DragState | undefined) => void;
    onSetStart: (task: AppTask, date: string) => void;
    onSchedule: (task: AppTask, slot: TaskScheduleSlot) => void;
    defaultDuration?: () => number;
}

export interface TaskMarkerDragControllerOptions {
    setDragState: (state: DragState | undefined) => void;
    onMoveDate: (marker: TaskDateInstance, field: TaskDateKind, value: string) => void;
    onSchedule: (marker: TaskDateInstance, slot: TaskScheduleSlot) => void;
    defaultDuration?: () => number;
}

export type TaskDragStart = (event: PointerEvent | MouseEvent, task: AppTask) => void;
export type TaskMarkerDragStart = (
    event: PointerEvent | MouseEvent,
    marker: TaskDateInstance,
) => void;

export interface SpanResizePreview extends AllDayRange {
    occurrenceKey: string;
    edge: SpanEdge;
}

export interface SpanResizeOptions {
    onPreview: (preview: SpanResizePreview | undefined) => void;
    onCommit: (instance: EventInstance, range: AllDayRange) => void;
}

export type SpanResizeStart = (
    downEvent: PointerEvent,
    instance: EventInstance,
    edge: SpanEdge,
    dateAt: (clientX: number) => string | undefined,
) => void;

function eventDurationMinutes(instance: EventInstance): number {
    if (instance.timing.kind === 'allDay') return DEFAULT_DROP_DURATION_MINUTES;
    const span =
        new Date(instance.timing.end).getTime() - new Date(instance.timing.start).getTime();
    return clampDuration(Math.round(span / MS_PER_MINUTE));
}

function timelineBlockGrabOffsetY(downEvent: PointerEvent | MouseEvent): number {
    const block =
        downEvent.target instanceof Element ? downEvent.target.closest('.day-event') : null;
    if (!block) return 0;
    const rect = block.getBoundingClientRect();
    if (rect.height <= 0 || downEvent.clientY < rect.top || downEvent.clientY > rect.bottom) {
        return 0;
    }
    return downEvent.clientY - rect.top + EVENT_INSET_PX;
}

/** Pointer-driven drag of an event from either the date grid or day timeline. */
export function createEventDragController(
    options: EventDragControllerOptions,
): EventDragStart {
    return createDropDragController<EventInstance, ReschedulePayload>({
        setDragState: options.setDragState,
        dragState: (instance) => ({
            event: { id: instance.id, occurrenceKey: instance.occurrenceKey },
        }),
        duration: eventDurationMinutes,
        grabOffsetY: (downEvent) => timelineBlockGrabOffsetY(downEvent),
        payloadFor: eventDropPayload,
        onDrop: options.onReschedule,
    });
}

function taskBlockMinutes(task: AppTask, fallback: number): number {
    const minutes = task.est != null && task.est > 0 ? task.est : fallback;
    return clampDuration(minutes);
}

/** Pointer-driven drag of a task row onto the grid or timeline. */
export function createTaskDragController(options: TaskDragControllerOptions): TaskDragStart {
    const durationFor = (task: AppTask) =>
        taskBlockMinutes(task, options.defaultDuration?.() ?? DEFAULT_TASK_BLOCK_MINUTES);

    return createDropDragController<AppTask, TaskDrop>({
        setDragState: options.setDragState,
        dragState: (task) => ({ task: { id: task.id } }),
        duration: durationFor,
        payloadFor: (task, target) => taskDropFor(target, durationFor(task)),
        onDrop: (task, drop) => {
            if (drop.kind === 'start') {
                options.onSetStart(task, drop.date);
                return;
            }
            options.onSchedule(task, drop.slot);
        },
    });
}

/** Pointer-driven drag of a date-grid task marker onto another day or timeline column. */
export function createTaskMarkerDragController(
    options: TaskMarkerDragControllerOptions,
): TaskMarkerDragStart {
    const durationFor = () =>
        clampDuration(options.defaultDuration?.() ?? DEFAULT_TASK_BLOCK_MINUTES);

    return createDropDragController<TaskDateInstance, TaskMarkerDrop>({
        setDragState: options.setDragState,
        dragState: (marker) => ({
            task: {
                id: marker.taskId,
                markerKind: marker.kind,
                occurrenceKey: marker.occurrenceKey,
            },
        }),
        duration: durationFor,
        payloadFor: (marker, target) => taskMarkerDropFor(marker, target, durationFor()),
        onDrop: (marker, drop) => {
            if (drop.kind === 'move') {
                options.onMoveDate(marker, drop.field, drop.value);
                return;
            }
            options.onSchedule(marker, drop.slot);
        },
    });
}

/** Pointer gesture that stretches a multi-day all-day bar from one end. */
export function createSpanResizeController(options: SpanResizeOptions): SpanResizeStart {
    const track = createPointerGestureRecognizer();

    return (downEvent, instance, edge, dateAt) => {
        if (downEvent.button !== 0) return;
        downEvent.preventDefault();
        downEvent.stopPropagation();

        const startX = downEvent.clientX;
        const startY = downEvent.clientY;
        let dragging = false;
        let range: AllDayRange | undefined;

        const update = (clientX: number) => {
            const candidate = dateAt(clientX);
            if (!candidate) return;
            range = resizeAllDayRange(instance, edge, candidate);
            if (range) options.onPreview({ occurrenceKey: instance.occurrenceKey, edge, ...range });
        };

        track({
            onMove: (move) => {
                if (!dragging) {
                    const moved = Math.hypot(move.clientX - startX, move.clientY - startY);
                    if (moved < DRAG_THRESHOLD_PX) return;
                    dragging = true;
                }
                update(move.clientX);
            },
            onEnd: () => {
                options.onPreview(undefined);
                if (!dragging) return;
                suppressUpcomingClick();
                if (range) options.onCommit(instance, range);
            },
            onCancel: () => {
                options.onPreview(undefined);
            },
        });
    };
}
