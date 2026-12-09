import type { EventInstance } from './domain';

export interface EventVisibility {
    hideFrequentRecurring: boolean;
    hideTimed: boolean;
    hideCompletedAndCancelled: boolean;
}

/** True when the instance repeats at least as often as once a week. */
export function isFrequentRecurrence(event: EventInstance): boolean {
    return event.isFrequent;
}

export function isEventVisibility(value: unknown): value is EventVisibility {
    return typeof value === 'object' && value !== null
        && 'hideFrequentRecurring' in value && typeof value.hideFrequentRecurring === 'boolean'
        && 'hideTimed' in value && typeof value.hideTimed === 'boolean'
        && 'hideCompletedAndCancelled' in value && typeof value.hideCompletedAndCancelled === 'boolean';
}

function isCompletedOrCancelled(event: EventInstance): boolean {
    if (event.status === 'cancelled') return true;
    if (event.taskId === undefined) return false;
    return event.taskStatus === 'done' || event.taskStatus === 'cancelled';
}

export function isEventVisible(event: EventInstance, visibility: EventVisibility): boolean {
    if (visibility.hideFrequentRecurring && isFrequentRecurrence(event)) return false;
    if (visibility.hideCompletedAndCancelled && isCompletedOrCancelled(event)) return false;
    return !(visibility.hideTimed && event.timing.kind === 'timed');
}
