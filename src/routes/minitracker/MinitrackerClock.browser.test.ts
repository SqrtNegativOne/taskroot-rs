import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/svelte';
import MinitrackerClock from './MinitrackerClock.svelte';

describe('MinitrackerClock', () => {
    beforeEach(() => {
        vi.useFakeTimers();
    });

    afterEach(() => {
        cleanup();
        vi.useRealTimers();
    });

    it('overlays the pause icon while paused and keeps the digits visible underneath', () => {
        render(MinitrackerClock, {
            props: {
                timeText: '14',
                textColor: 'var(--fg-muted)',
                isPaused: true,
                isActive: false,
                hydrated: true,
            },
        });

        expect(screen.getByText('14')).toBeTruthy();
        expect(screen.getByRole('img', { name: 'Paused' })).toBeTruthy();
        expect(screen.queryByRole('img', { name: 'Playing' })).toBeNull();
    });

    it('does not flash the play icon when already active on hydration', async () => {
        const { rerender } = render(MinitrackerClock, {
            props: {
                timeText: '05',
                textColor: 'var(--fg)',
                isPaused: false,
                isActive: false,
                hydrated: false,
            },
        });

        await rerender({
            timeText: '05',
            textColor: 'var(--fg)',
            isPaused: false,
            isActive: true,
            hydrated: true,
        });

        expect(screen.queryByRole('img', { name: 'Playing' })).toBeNull();
        expect(screen.queryByRole('img', { name: 'Paused' })).toBeNull();
    });

    it('briefly flashes the play icon when activated from paused, then hides it', async () => {
        const { rerender } = render(MinitrackerClock, {
            props: {
                timeText: '09',
                textColor: 'var(--fg-muted)',
                isPaused: true,
                isActive: false,
                hydrated: true,
            },
        });

        expect(screen.getByRole('img', { name: 'Paused' })).toBeTruthy();

        await rerender({
            timeText: '09',
            textColor: 'var(--fg)',
            isPaused: false,
            isActive: true,
            hydrated: true,
        });

        expect(screen.queryByRole('img', { name: 'Paused' })).toBeNull();
        expect(screen.getByRole('img', { name: 'Playing' })).toBeTruthy();

        vi.advanceTimersByTime(600);
        await vi.waitFor(() => {
            expect(screen.queryByRole('img', { name: 'Playing' })).toBeNull();
        });
    });

    it('cancels the play flash immediately if paused again before it ends', async () => {
        const { rerender } = render(MinitrackerClock, {
            props: {
                timeText: '12',
                textColor: 'var(--fg-muted)',
                isPaused: true,
                isActive: false,
                hydrated: true,
            },
        });

        await rerender({
            timeText: '12',
            textColor: 'var(--fg)',
            isPaused: false,
            isActive: true,
            hydrated: true,
        });
        expect(screen.getByRole('img', { name: 'Playing' })).toBeTruthy();

        vi.advanceTimersByTime(200);
        await rerender({
            timeText: '12',
            textColor: 'var(--fg-muted)',
            isPaused: true,
            isActive: false,
            hydrated: true,
        });

        expect(screen.queryByRole('img', { name: 'Playing' })).toBeNull();
        expect(screen.getByRole('img', { name: 'Paused' })).toBeTruthy();
    });
});
