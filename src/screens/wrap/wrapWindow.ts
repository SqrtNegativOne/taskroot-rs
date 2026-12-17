import { addDays } from '../../lib/time';

export const POST_MIDNIGHT_WRAP_CUTOFF_HOUR = 3;

const wrapHeaderDateFormat = new Intl.DateTimeFormat('en-US', {
    weekday: 'short',
    month: 'short',
    day: 'numeric',
});

function localMidnight(date: Date): Date {
    return new Date(date.getFullYear(), date.getMonth(), date.getDate());
}

/**
 * Whether `date` falls in the post-midnight carryover period (00:00-02:59),
 * when late-night wrap-ups still review the day that just ended.
 */
export function isPostMidnightWrap(date: Date): boolean {
    return date.getHours() < POST_MIDNIGHT_WRAP_CUTOFF_HOUR;
}

/**
 * Local calendar day being wrapped at `date`: after midnight (before 3 AM)
 * resolves to yesterday so late-night wrap-ups still review the day ending.
 */
export function wrapTargetDate(date: Date): Date {
    const today = localMidnight(date);
    return isPostMidnightWrap(date) ? addDays(today, -1) : today;
}

/** Local midnight of the day following `wrapDate`. */
export function tomorrowOf(wrapDate: Date): Date {
    return addDays(localMidnight(wrapDate), 1);
}

/** Short local date header such as `"Thu, Nov 26"`. */
export function formatWrapDateLabel(date: Date): string {
    return wrapHeaderDateFormat.format(date);
}
