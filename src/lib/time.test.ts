import { describe, expect, it } from 'vitest';
import {
    formatHhMm,
    formatLocalDateTime,
    isoWeeksInYear,
    localWallClockToZone,
    minutesSinceMidnight,
    parseLocalYmd,
    startOfWeek,
    toWallClockParts,
    ymd,
} from './time';

describe('parseLocalYmd', () => {
    it('parses a date string at local midnight', () => {
        const d = parseLocalYmd('2026-10-26');

        expect(ymd(d)).toBe('2026-10-26');
        expect(d.getHours()).toBe(0);
        expect(d.getMinutes()).toBe(0);
        expect(d.getSeconds()).toBe(0);
    });
});

describe('formatHhMm', () => {
    it('zero-pads hour and minute in 24-hour form', () => {
        expect(formatHhMm(0)).toBe('00:00');
        expect(formatHhMm(9 * 60 + 5)).toBe('09:05');
        expect(formatHhMm(14 * 60 + 30)).toBe('14:30');
        expect(formatHhMm(23 * 60 + 59)).toBe('23:59');
    });

    it('rounds a fractional minute before formatting', () => {
        expect(formatHhMm(149.6)).toBe('02:30');
    });
});

describe('startOfWeek', () => {
    it('returns Monday midnight of the containing week', () => {
        const start = startOfWeek(new Date(2026, 9, 28, 15, 30));

        expect(ymd(start)).toBe('2026-10-26');
        expect(start.getHours()).toBe(0);
        expect(start.getMinutes()).toBe(0);
    });

    it('keeps a Monday at its own midnight and crosses year boundaries', () => {
        expect(ymd(startOfWeek(new Date(2026, 9, 26, 23, 59)))).toBe('2026-10-26');
        expect(ymd(startOfWeek(new Date(2026, 0, 1)))).toBe('2025-12-29');
    });
});

describe('isoWeeksInYear', () => {
    it('distinguishes 52- and 53-week ISO years', () => {
        expect(isoWeeksInYear(2025)).toBe(52);
        expect(isoWeeksInYear(2026)).toBe(53);
        expect(isoWeeksInYear(2020)).toBe(53);
    });
});

describe('formatLocalDateTime and toWallClockParts', () => {
    it('formats local dates as canonical wall-clock YYYY-MM-DDTHH:MM:SS without a Z suffix', () => {
        expect(formatLocalDateTime(new Date(2026, 8, 7, 9, 5, 3))).toBe('2026-09-07T09:05:03');
        expect(formatLocalDateTime(new Date(2026, 10, 5, 0, 0, 0))).toBe('2026-11-05T00:00:00');
    });

    it('keeps date-only and floating timestamps literal without a timezone', () => {
        expect(toWallClockParts('2026-11-05')).toEqual({ date: '2026-11-05', time: '' });
        expect(toWallClockParts('2026-11-05', 'Asia/Kolkata')).toEqual({ date: '2026-11-05', time: '' });
        expect(toWallClockParts('2026-11-05T09:30:00')).toEqual({ date: '2026-11-05', time: '09:30' });
        expect(toWallClockParts('2026-11-05T09:30:00', null)).toEqual({
            date: '2026-11-05',
            time: '09:30',
        });
    });

    it('converts naive zoned and UTC timestamps into the display timezone across midnight and DST', () => {
        // UTC naive (the shape Rust reads from DTSTART:...Z + timezone: "UTC").
        expect(toWallClockParts('2026-12-08T04:30:00', 'UTC', 'Asia/Kolkata')).toEqual({
            date: '2026-12-08',
            time: '10:00',
        });
        expect(toWallClockParts('2026-11-05T23:30:00', 'UTC', 'Asia/Kolkata')).toEqual({
            date: '2026-11-06',
            time: '05:00',
        });
        // Foreign IANA zone (EST = UTC-5 in November -> IST = UTC+5:30 is +10:30 ahead).
        expect(toWallClockParts('2026-11-05T09:30:00', 'America/New_York', 'Asia/Kolkata')).toEqual({
            date: '2026-11-05',
            time: '20:00',
        });
        // DST transition in Europe/London (BST = UTC+1 on 2026-03-30).
        expect(toWallClockParts('2026-03-30T09:00:00', 'Europe/London', 'UTC')).toEqual({
            date: '2026-03-30',
            time: '08:00',
        });
    });

    it('converts explicit UTC/offset instants and naive UTC into host local time by default', () => {
        const instant = new Date('2026-11-05T14:30:00Z');
        const expected = {
            date: ymd(instant),
            time: formatHhMm(minutesSinceMidnight(instant)),
        };

        expect(toWallClockParts('2026-11-05T14:30:00Z')).toEqual(expected);
        expect(toWallClockParts('2026-11-05T14:30:00Z', 'UTC')).toEqual(expected);
        expect(toWallClockParts('2026-11-05T14:30:00', 'UTC')).toEqual(expected);
        expect(toWallClockParts('2026-11-05T23:30:00Z', 'UTC', 'Asia/Kolkata')).toEqual({
            date: '2026-11-06',
            time: '05:00',
        });
        expect(toWallClockParts('2026-11-05T14:30:00+02:00', null, 'America/New_York')).toEqual({
            date: '2026-11-05',
            time: '07:30',
        });
    });

    it('converts local wall-clock edits back into target timezone while leaving floating/date-only unchanged', () => {
        expect(localWallClockToZone('2026-11-05', 'UTC')).toBe('2026-11-05');
        expect(localWallClockToZone('2026-11-05T09:30:00', null)).toBe('2026-11-05T09:30:00');

        const local = new Date(2026, 11, 8, 10, 0, 0);
        const expectedUtc = local.toISOString().slice(0, 19);
        expect(localWallClockToZone('2026-12-08T10:00:00', 'UTC')).toBe(expectedUtc);

        // Round-trip: UTC -> host local via toWallClockParts -> back to UTC via localWallClockToZone.
        const displayed = toWallClockParts('2026-12-08T04:30:00', 'UTC')!;
        expect(localWallClockToZone(`${displayed.date}T${displayed.time}:00`, 'UTC')).toBe(
            '2026-12-08T04:30:00',
        );
    });
});
