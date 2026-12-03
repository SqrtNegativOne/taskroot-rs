import type { EventInstance } from './domain';

export interface EventVisibility {
    hideFrequentRecurring: boolean;
    hideTimed: boolean;
    hideDoneTasks: boolean;
}

/** True when the instance repeats at least as often as once a week. */
export function isFrequentRecurrence(event: EventInstance): boolean {
    return event.isFrequent;
}

export function isEventVisibility(value: unknown): value is EventVisibility {
    return typeof value === 'object' && value !== null
        && 'hideFrequentRecurring' in value && typeof value.hideFrequentRecurring === 'boolean'
        && 'hideTimed' in value && typeof value.hideTimed === 'boolean'
        && 'hideDoneTasks' in value && typeof value.hideDoneTasks === 'boolean';
}

function isDoneTask(event: EventInstance): boolean {
    return event.taskId !== undefined && event.taskStatus === 'done';
}

export function isEventVisible(event: EventInstance, visibility: EventVisibility): boolean {
    if (visibility.hideFrequentRecurring && isFrequentRecurrence(event)) return false;
    if (visibility.hideDoneTasks && isDoneTask(event)) return false;
    return !(visibility.hideTimed && event.timing.kind === 'timed');
}
