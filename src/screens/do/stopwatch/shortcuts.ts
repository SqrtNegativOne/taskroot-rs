export interface StopwatchKeyEventLike {
    readonly key: string;
    readonly code: string;
    readonly ctrlKey: boolean;
    readonly altKey: boolean;
    readonly metaKey: boolean;
}

export type StopwatchKeyCommand =
    | { readonly kind: 'togglePause' }
    | { readonly kind: 'adjustPause'; readonly delta: 1 | -1 }
    | { readonly kind: 'toggleTransport' };

export function isTypingTarget(target: EventTarget | null): boolean {
    return (
        typeof HTMLElement !== 'undefined' &&
        target instanceof HTMLElement &&
        target.matches('input, textarea, [contenteditable]')
    );
}

function isPauseToggleKey(e: StopwatchKeyEventLike): boolean {
    return e.code === 'KeyP' || e.key === 'p' || e.key === 'P';
}

function resolvePauseAdjustDelta(e: StopwatchKeyEventLike): 1 | -1 | null {
    if (
        e.key === 'ArrowUp' ||
        e.key === 'ArrowRight' ||
        e.code === 'ArrowUp' ||
        e.code === 'ArrowRight'
    ) {
        return 1;
    }
    if (
        e.key === 'ArrowDown' ||
        e.key === 'ArrowLeft' ||
        e.code === 'ArrowDown' ||
        e.code === 'ArrowLeft'
    ) {
        return -1;
    }
    return null;
}

export function resolveStopwatchKeyCommand(
    e: StopwatchKeyEventLike,
    isTimedPause: boolean,
): StopwatchKeyCommand | null {
    if (e.ctrlKey || e.altKey || e.metaKey) return null;

    if (isPauseToggleKey(e)) {
        return { kind: 'togglePause' };
    }
    if (isTimedPause) {
        const delta = resolvePauseAdjustDelta(e);
        if (delta !== null) return { kind: 'adjustPause', delta };
    }
    if (e.code === 'Space') {
        return { kind: 'toggleTransport' };
    }
    return null;
}
