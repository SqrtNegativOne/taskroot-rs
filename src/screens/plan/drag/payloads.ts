import type { EventInstance, TaskDateInstance, TaskDateKind, TaskDateTiming } from '../../../lib/domain';
import {
    addDays,
    dayDiff,
    formatHhMm,
    localWallClockToZone,
    minutesSinceMidnight,
    MS_PER_MINUTE,
    parseLocalYmd,
    ymd,
} from '../../../lib/time';
import { clampDuration } from '../snapping';
import type { DragStateTarget } from './pointer.svelte';

export const DEFAULT_DROP_DURATION_MINUTES = 60;

export interface ReschedulePayload {
    startTime: string;
    endTime: string;
    isAllDay: boolean;
}

export interface TaskScheduleSlot {
    date: string;
    minute: number;
    duration: number;
}

export type TaskDrop =
    | { kind: 'start'; date: string }
    | { kind: 'schedule'; slot: TaskScheduleSlot };

export type TaskMarkerDrop =
    | { kind: 'move'; field: TaskDateKind; value: string }
    | { kind: 'schedule'; slot: TaskScheduleSlot };

/**
 * Payload for dropping an instance onto a date-grid cell.
 *
 * All-day instances keep their floating date range and are shifted by whole
 * days; timed instances keep their local time-of-day and duration, only the
 * date changes.
 */
export function gridDayDropPayload(event: EventInstance, date: string): ReschedulePayload {
    if (event.timing.kind === 'allDay') {
        const shift = dayDiff(parseLocalYmd(date), parseLocalYmd(event.timing.startDate));
        return {
            startTime: date,
            endTime: ymd(addDays(parseLocalYmd(event.timing.endDateExclusive), shift)),
            isAllDay: true,
        };
    }

    const start = new Date(event.timing.start);
    const duration = new Date(event.timing.end).getTime() - start.getTime();
    const newStart = parseLocalYmd(date);
    newStart.setHours(start.getHours(), start.getMinutes(), 0, 0);
    return {
        startTime: newStart.toISOString(),
        endTime: new Date(newStart.getTime() + duration).toISOString(),
        isAllDay: false,
    };
}

/**
 * Payload for dropping an instance onto a timeline column at `minute`.
 *
 * A timed instance keeps its duration; an all-day instance becomes a timed
 * block with the default one-hour duration.
 */
export function timelineDropPayload(
    event: EventInstance,
    date: string,
    minute: number,
): ReschedulePayload {
    const rawDuration =
        event.timing.kind === 'allDay'
            ? DEFAULT_DROP_DURATION_MINUTES
            : Math.round(
                  (new Date(event.timing.end).getTime() - new Date(event.timing.start).getTime()) /
                      MS_PER_MINUTE,
              );
    // A single-day timeline cannot hold a longer-than-day block; clamp it so the
    // drop and its preview stay inside the column instead of overflowing.
    const duration = clampDuration(rawDuration);

    const start = parseLocalYmd(date);
    start.setMinutes(minute);
    return {
        startTime: start.toISOString(),
        endTime: new Date(start.getTime() + duration * MS_PER_MINUTE).toISOString(),
        isAllDay: false,
    };
}

function isUnchangedReschedule(event: EventInstance, payload: ReschedulePayload): boolean {
    if (payload.isAllDay && event.timing.kind === 'allDay') {
        return (
            payload.startTime === event.timing.startDate &&
            payload.endTime === event.timing.endDateExclusive
        );
    }
    if (!payload.isAllDay && event.timing.kind === 'timed') {
        return (
            new Date(payload.startTime).getTime() === new Date(event.timing.start).getTime() &&
            new Date(payload.endTime).getTime() === new Date(event.timing.end).getTime()
        );
    }
    return false;
}

/** Resolve an event drop onto a grid day or timeline slot, skipping no-op drops. */
export function eventDropPayload(
    instance: EventInstance,
    target: DragStateTarget,
): ReschedulePayload | undefined {
    if (!target.date) return undefined;
    let payload: ReschedulePayload | undefined;
    if (target.kind === 'day-time' && target.minute !== undefined) {
        payload = timelineDropPayload(instance, target.date, target.minute);
    } else if (target.kind === 'grid-day') {
        payload = gridDayDropPayload(instance, target.date);
    }
    if (!payload || isUnchangedReschedule(instance, payload)) return undefined;
    return payload;
}

/**
 * Compute the updated `start` or `due` patch value when dropping a task date
 * marker onto `targetDate`. Returns `undefined` when the marker already sits
 * on that local day so the drop is a no-op.
 */
export function movedTaskDateValue(
    timing: TaskDateTiming,
    targetDate: string,
): string | undefined {
    if (!targetDate) return undefined;
    if (timing.kind === 'allDay') {
        return timing.date === targetDate ? undefined : targetDate;
    }
    const start = new Date(timing.start);
    if (Number.isNaN(start.getTime())) return undefined;
    if (ymd(start) === targetDate) return undefined;
    const localIso = `${targetDate}T${formatHhMm(minutesSinceMidnight(start))}:00`;
    return localWallClockToZone(localIso, timing.timezone);
}

function scheduleSlotFor(
    target: DragStateTarget,
    duration: number,
): TaskScheduleSlot | undefined {
    if (!target.date || target.kind !== 'day-time' || target.minute === undefined) {
        return undefined;
    }
    return { date: target.date, minute: target.minute, duration };
}

/**
 * A grid day sets the task's start date; a timeline column schedules a linked
 * event at the dropped minute.
 */
export function taskDropFor(target: DragStateTarget, duration: number): TaskDrop | undefined {
    if (!target.date) return undefined;
    if (target.kind === 'grid-day') return { kind: 'start', date: target.date };
    const slot = scheduleSlotFor(target, duration);
    return slot ? { kind: 'schedule', slot } : undefined;
}

/**
 * A grid day moves a task marker's `start` or `due` date (preserving any time
 * of day); a timeline column schedules a linked event at the dropped minute.
 */
export function taskMarkerDropFor(
    marker: TaskDateInstance,
    target: DragStateTarget,
    duration: number,
): TaskMarkerDrop | undefined {
    if (!target.date) return undefined;
    if (target.kind === 'grid-day') {
        const value = movedTaskDateValue(marker.timing, target.date);
        return value ? { kind: 'move', field: marker.kind, value } : undefined;
    }
    const slot = scheduleSlotFor(target, duration);
    return slot ? { kind: 'schedule', slot } : undefined;
}
