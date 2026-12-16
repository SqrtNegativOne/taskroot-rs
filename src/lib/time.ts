import {
    differenceInCalendarDays,
    getISOWeek,
    getISOWeeksInYear,
    getISOWeekYear,
    isSameDay,
    startOfWeek as startOfWeekFns,
} from 'date-fns';

export { addDays, addMonths, startOfMonth } from 'date-fns';

export const MS_PER_MINUTE = 60_000;

export function ymd(date: Date): string {
    const year = date.getFullYear().toString().padStart(4, '0');
    const month = (date.getMonth() + 1).toString().padStart(2, '0');
    const day = date.getDate().toString().padStart(2, '0');
    return `${year}-${month}-${day}`;
}

/** Local midnight of a `YYYY-MM-DD` date string. */
export function parseLocalYmd(value: string): Date {
    return new Date(`${value}T00:00:00`);
}

export function minutesSinceMidnight(date: Date): number {
    return date.getHours() * 60 + date.getMinutes();
}

/** Zero-padded 24-hour clock time (`HH:MM`) from minutes since local midnight. */
export function formatHhMm(mins: number): string {
    const minute = Math.round(mins);
    const h = Math.floor(minute / 60).toString().padStart(2, '0');
    const m = (minute % 60).toString().padStart(2, '0');
    return `${h}:${m}`;
}

const EXPLICIT_OFFSET_RE = /(?:[Zz]|[+-]\d{2}:?\d{2})$/;
const DATE_ONLY_RE = /^(\d{4}-\d{2}-\d{2})$/;
const NAIVE_DATE_TIME_RE = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?/;

export interface WallClockParts {
    date: string;
    time: string;
}

interface ZonedParts {
    year: number;
    month: number;
    day: number;
    hour: number;
    minute: number;
    second: number;
}

/** The host's current IANA timezone identifier (e.g. `Asia/Kolkata`). */
export function localTimeZone(): string {
    return Intl.DateTimeFormat().resolvedOptions().timeZone;
}

/** Formats a local `Date` as canonical wall-clock `YYYY-MM-DDTHH:MM:SS`. */
export function formatLocalDateTime(date: Date): string {
    return `${ymd(date)}T${pad2(date.getHours())}:${pad2(date.getMinutes())}:${pad2(date.getSeconds())}`;
}

function normalizeZone(timeZone: string): string {
    const upper = timeZone.trim().toUpperCase();
    return upper === 'UTC' || upper === 'ETC/UTC' || upper === 'GMT' || upper === 'Z'
        ? 'UTC'
        : timeZone;
}

function formatInstantParts(instant: Date, timeZone: string): ZonedParts | undefined {
    try {
        const parts = new Intl.DateTimeFormat('en-US', {
            timeZone: normalizeZone(timeZone),
            year: 'numeric',
            month: '2-digit',
            day: '2-digit',
            hour: '2-digit',
            minute: '2-digit',
            second: '2-digit',
            hourCycle: 'h23',
        }).formatToParts(instant);
        const get = (type: string) => Number(parts.find((part) => part.type === type)?.value);
        const year = get('year');
        const month = get('month');
        const day = get('day');
        const rawHour = get('hour');
        const minute = get('minute');
        const second = get('second');
        if ([year, month, day, rawHour, minute, second].some(Number.isNaN)) return undefined;
        return { year, month, day, hour: rawHour === 24 ? 0 : rawHour, minute, second };
    } catch {
        return undefined;
    }
}

function pad2(n: number): string {
    return n.toString().padStart(2, '0');
}

function formatInstantInZone(instant: Date, timeZone?: string | null): WallClockParts | undefined {
    if (timeZone) {
        const parts = formatInstantParts(instant, timeZone);
        if (!parts) return undefined;
        return {
            date: `${parts.year.toString().padStart(4, '0')}-${pad2(parts.month)}-${pad2(parts.day)}`,
            time: `${pad2(parts.hour)}:${pad2(parts.minute)}`,
        };
    }
    return { date: ymd(instant), time: `${pad2(instant.getHours())}:${pad2(instant.getMinutes())}` };
}

/** Resolve wall-clock digits in `timeZone` to a UTC `Date` instant (DST-aware). */
function resolveWallClockInZone(parts: ZonedParts, timeZone: string): Date | undefined {
    const asUtcMs = Date.UTC(
        parts.year, parts.month - 1, parts.day, parts.hour, parts.minute, parts.second,
    );
    const offsetAt = (ms: number): number | undefined => {
        const z = formatInstantParts(new Date(ms), timeZone);
        if (!z) return undefined;
        return Date.UTC(z.year, z.month - 1, z.day, z.hour, z.minute, z.second) - ms;
    };
    const firstOffset = offsetAt(asUtcMs);
    if (firstOffset === undefined) return undefined;
    const secondOffset = offsetAt(asUtcMs - firstOffset);
    return secondOffset === undefined ? undefined : new Date(asUtcMs - secondOffset);
}

/**
 * Extracts display wall-clock `{ date: 'YYYY-MM-DD', time: 'HH:MM' | '' }` from
 * a canonical `CalendarDateTime` string in `displayTimezone` (defaulting to the
 * host's local timezone), matching Thunderbird / RFC 5545 semantics:
 *
 * - Date-only `YYYY-MM-DD` stays floating with `time: ''`.
 * - Floating naive `YYYY-MM-DDTHH:MM...` (`sourceTimezone` absent) stays literal.
 * - Zoned/UTC naive `YYYY-MM-DDTHH:MM...` (`sourceTimezone` set, e.g. `"UTC"` or
 *   `"America/New_York"`) resolves in `sourceTimezone` and converts to local time.
 * - Explicit `...Z` or `±HH:MM` instants convert to local time.
 */
export function toWallClockParts(
    iso?: string | null,
    sourceTimezone?: string | null,
    displayTimezone?: string | null,
): WallClockParts | undefined {
    if (!iso) return undefined;
    const dateOnly = DATE_ONLY_RE.exec(iso);
    if (dateOnly) return { date: dateOnly[1]!, time: '' };

    if (EXPLICIT_OFFSET_RE.test(iso)) {
        const instant = new Date(iso);
        if (Number.isNaN(instant.getTime())) return undefined;
        return formatInstantInZone(instant, displayTimezone) ?? formatInstantInZone(instant);
    }

    const naive = NAIVE_DATE_TIME_RE.exec(iso);
    if (!naive) return undefined;
    const literal: WallClockParts = {
        date: `${naive[1]!}-${naive[2]!}-${naive[3]!}`,
        time: `${naive[4]!}:${naive[5]!}`,
    };
    if (!sourceTimezone) return literal;

    const instant = resolveWallClockInZone(
        {
            year: Number(naive[1]),
            month: Number(naive[2]),
            day: Number(naive[3]),
            hour: Number(naive[4]),
            minute: Number(naive[5]),
            second: Number(naive[6] ?? 0),
        },
        sourceTimezone,
    );
    if (!instant) return literal;
    return formatInstantInZone(instant, displayTimezone) ?? formatInstantInZone(instant) ?? literal;
}

/**
 * Converts a host-local wall-clock `YYYY-MM-DDTHH:MM:SS` string into wall-clock
 * digits in `targetTimezone` so saving edits preserves an item's stored zone
 * (`UTC` or a foreign IANA `TZID`). Floating (`targetTimezone` absent) and
 * date-only strings pass through unchanged.
 */
export function localWallClockToZone(
    localIso: string,
    targetTimezone?: string | null,
): string {
    if (!targetTimezone || !localIso.includes('T') || EXPLICIT_OFFSET_RE.test(localIso)) {
        return localIso;
    }
    const instant = new Date(localIso);
    if (Number.isNaN(instant.getTime())) return localIso;
    const parts = formatInstantParts(instant, targetTimezone);
    if (!parts) return localIso;
    const year = parts.year.toString().padStart(4, '0');
    return `${year}-${pad2(parts.month)}-${pad2(parts.day)}T${pad2(parts.hour)}:${pad2(parts.minute)}:${pad2(parts.second)}`;
}

export function dayDiff(a: Date, b: Date): number {
    return differenceInCalendarDays(a, b);
}

export function sameDay(a: Date, b: Date): boolean {
    return isSameDay(a, b);
}

/** Monday 00:00 of the week containing `date`, in local time. */
export function startOfWeek(date: Date): Date {
    return startOfWeekFns(date, { weekStartsOn: 1 });
}

/** ISO-8601 week number (weeks start on Monday, week 1 contains the first Thursday). */
export function getWeekNumber(date: Date): number {
    return getISOWeek(date);
}

/** Number of ISO-8601 weeks in `year` (52 or 53). */
export function isoWeeksInYear(year: number): number {
    return getISOWeeksInYear(new Date(year, 11, 28));
}

/** The ISO week-year containing `date` (can differ from its calendar year around New Year). */
export function isoWeekYear(date: Date): number {
    return getISOWeekYear(date);
}
