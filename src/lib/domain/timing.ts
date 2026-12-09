import type { EventInstance, TaskDateInstance } from '../bindings/index.generated';
import { addDays, ymd } from '../time';

/**
 * Whether an instance is visible on the given local calendar day.
 *
 * All-day events compare floating `YYYY-MM-DD` strings (never an instant);
 * timed events compare their UTC instants against the wall-clock day
 * boundaries (`d` through `d+1`), so an event lands on the day the user
 * actually sees — exact even on 23/25-hour DST days.
 */
export function instanceOccursOnDay(event: EventInstance, date: Date): boolean {
    const timing = event.timing;
    if (timing.kind === 'allDay') {
        const day = ymd(date);
        return timing.startDate <= day && timing.endDateExclusive > day;
    }
    const dayStart = new Date(date.getFullYear(), date.getMonth(), date.getDate());
    const dayEnd = addDays(dayStart, 1);
    return new Date(timing.start) < dayEnd && new Date(timing.end) > dayStart;
}

/**
 * Whether an instance has already ended before the instant `nowMs`.
 *
 * Timed instances compare their end instant; all-day instances are past once
 * their exclusive end date is on or before today's floating date.
 */
export function isEventInstancePast(event: EventInstance, nowMs: number): boolean {
    const timing = event.timing;
    if (timing.kind === 'timed') {
        return new Date(timing.end).getTime() <= nowMs;
    }
    return timing.endDateExclusive <= ymd(new Date(nowMs));
}

/**
 * Whether a task's `start`/`due` marker falls on the given local calendar day.
 *
 * Date-only markers are floating dates; timed markers compare their UTC instant
 * against the local day boundaries, exactly like timed events.
 */
export function taskDateOccursOnDay(marker: TaskDateInstance, date: Date): boolean {
    const timing = marker.timing;
    if (timing.kind === 'allDay') return timing.date === ymd(date);

    const dayStart = new Date(date.getFullYear(), date.getMonth(), date.getDate());
    const dayEnd = addDays(dayStart, 1);
    const start = new Date(timing.start);
    return start >= dayStart && start < dayEnd;
}
