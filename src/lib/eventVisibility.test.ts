import { describe, expect, it } from 'vitest';
import { makeInstance } from '../test/factories';
import { isEventVisible, isEventVisibility, isFrequentRecurrence } from './eventVisibility';

const events = [
    makeInstance({ id: 'one-off-all-day', timing: { kind: 'allDay' } }),
    makeInstance({ id: 'one-off-timed' }),
    makeInstance({ id: 'daily-all-day', recurring: true, isFrequent: true, rrule: 'RRULE:FREQ=DAILY', timing: { kind: 'allDay' } }),
    makeInstance({ id: 'every-four-days', recurring: true, isFrequent: true, rrule: 'RRULE:FREQ=DAILY;INTERVAL=4' }),
    makeInstance({ id: 'weekly-timed', recurring: true, isFrequent: true, rrule: 'RRULE:FREQ=WEEKLY;BYDAY=MO' }),
    makeInstance({ id: 'monthly-timed', recurring: true, isFrequent: false, rrule: 'RRULE:FREQ=MONTHLY' }),
    makeInstance({ id: 'yearly-timed', recurring: true, isFrequent: false, rrule: 'RRULE:FREQ=YEARLY' }),
];

const doneTaskEvents = [
    makeInstance({ id: 'planned-done', taskId: 'task-1', taskStatus: 'done' }),
    makeInstance({ id: 'planned-todo', taskId: 'task-2', taskStatus: 'todo' }),
    makeInstance({ id: 'unlinked-done-status', taskStatus: 'done' }),
];

describe('event visibility', () => {
    it.each([
        { hideFrequentRecurring: false, hideTimed: false, hideDoneTasks: false, ids: ['one-off-all-day', 'one-off-timed', 'daily-all-day', 'every-four-days', 'weekly-timed', 'monthly-timed', 'yearly-timed'] },
        { hideFrequentRecurring: true, hideTimed: false, hideDoneTasks: false, ids: ['one-off-all-day', 'one-off-timed', 'monthly-timed', 'yearly-timed'] },
        { hideFrequentRecurring: false, hideTimed: true, hideDoneTasks: false, ids: ['one-off-all-day', 'daily-all-day'] },
        { hideFrequentRecurring: true, hideTimed: true, hideDoneTasks: false, ids: ['one-off-all-day'] },
    ])('applies independent visibility choices: frequent=$hideFrequentRecurring, timed=$hideTimed', ({ hideFrequentRecurring, hideTimed, hideDoneTasks, ids }) => {
        expect(events.filter(event => isEventVisible(event, { hideFrequentRecurring, hideTimed, hideDoneTasks })).map(event => event.id)).toEqual(ids);
    });

    it('hides only done planned events with a task link', () => {
        expect(doneTaskEvents.filter(event => isEventVisible(event, { hideFrequentRecurring: false, hideTimed: false, hideDoneTasks: true })).map(event => event.id))
            .toEqual(['planned-todo', 'unlinked-done-status']);
        expect(doneTaskEvents.filter(event => isEventVisible(event, { hideFrequentRecurring: false, hideTimed: false, hideDoneTasks: false })).map(event => event.id))
            .toEqual(['planned-done', 'planned-todo', 'unlinked-done-status']);
    });

    it('reads the backend-computed isFrequent flag directly', () => {
        expect(isFrequentRecurrence(makeInstance({ isFrequent: true }))).toBe(true);
        expect(isFrequentRecurrence(makeInstance({ isFrequent: false }))).toBe(false);
    });

    it('accepts only stored visibility choices with all boolean fields', () => {
        expect(isEventVisibility({ hideFrequentRecurring: true, hideTimed: false, hideDoneTasks: false })).toBe(true);
        for (const value of [null, [], false, {}, { hideFrequentRecurring: true, hideTimed: false }, { hideFrequentRecurring: 'false', hideTimed: false, hideDoneTasks: false }, { hideFrequentRecurring: true, hideTimed: false, hideDoneTasks: 'false' }, { hideRecurring: true, hideTimed: false, hideDoneTasks: false }, { hideFrequentRecurring: true, hideDoneTasks: false }]) {
            expect(isEventVisibility(value)).toBe(false);
        }
    });
});
