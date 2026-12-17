import { describe, expect, it } from 'vitest';
import { ymd } from '../../lib/time';
import {
    formatWrapDateLabel,
    isPostMidnightWrap,
    tomorrowOf,
    wrapTargetDate,
} from './wrapWindow';

describe('wrapTargetDate & tomorrowOf', () => {
    it.each([
        ['03:00:00 starts wrapping today', new Date(2026, 10, 26, 3, 0, 0), '2026-11-26', '2026-11-27', false],
        ['12:00:00 noon wraps today', new Date(2026, 10, 26, 12, 0, 0), '2026-11-26', '2026-11-27', false],
        ['15:30:00 afternoon wraps today', new Date(2026, 10, 26, 15, 30, 0), '2026-11-26', '2026-11-27', false],
        ['23:30:00 late evening wraps today', new Date(2026, 10, 26, 23, 30, 0), '2026-11-26', '2026-11-27', false],
        ['00:00:00 wraps yesterday across midnight', new Date(2026, 10, 27, 0, 0, 0), '2026-11-26', '2026-11-27', true],
        ['02:59:59 still wraps yesterday', new Date(2026, 10, 27, 2, 59, 59), '2026-11-26', '2026-11-27', true],
    ])('%s', (_label, now, expectedWrapYmd, expectedTomorrowYmd, expectedPostMidnight) => {
        const target = wrapTargetDate(now);

        expect(ymd(target)).toBe(expectedWrapYmd);
        expect(target.getHours()).toBe(0);
        expect(target.getMinutes()).toBe(0);
        expect(isPostMidnightWrap(now)).toBe(expectedPostMidnight);
        expect(ymd(tomorrowOf(target))).toBe(expectedTomorrowYmd);
    });

    it('rolls across month boundaries when opened after midnight on the 1st', () => {
        const decFirst = new Date(2026, 11, 1, 1, 15, 0);
        const target = wrapTargetDate(decFirst);

        expect(ymd(target)).toBe('2026-11-30');
        expect(ymd(tomorrowOf(target))).toBe('2026-12-01');
    });

    it('formats a readable header date', () => {
        expect(formatWrapDateLabel(new Date(2026, 10, 26, 0, 0, 0))).toBe('Thu, Nov 26');
    });
});
