import type { TaskDateKind } from '../../../lib/domain';
import { DRAG_THRESHOLD_PX } from '../day-timeline/constants';
import { MINUTES_PER_DAY, snappedDropMinuteFrom } from '../snapping';

export interface PointerGestureHandlers {
    onMove?: (e: PointerEvent) => void;
    onEnd?: (e: PointerEvent) => void;
    onCancel?: () => void;
}

export type PointerGestureTeardown = () => void;

export type PointerGestureRecognizer = (
    handlers: PointerGestureHandlers,
) => PointerGestureTeardown;

export interface DragStateTarget {
    kind: string;
    minute?: number;
    duration?: number;
    date?: string;
}

export interface DragState {
    target?: DragStateTarget;
    event?: { id: string; occurrenceKey?: string };
    task?: { id: string; markerKind?: TaskDateKind; occurrenceKey?: string };
}

export function createPointerGestureRecognizer(): PointerGestureRecognizer {
    const activeTeardowns = new Set<PointerGestureTeardown>();

    $effect(() => {
        return () => {
            for (const teardown of activeTeardowns) teardown();
        };
    });

    return (handlers) => {
        const onMove = (e: PointerEvent) => handlers.onMove?.(e);

        const detach = () => {
            window.removeEventListener('pointermove', onMove);
            window.removeEventListener('pointerup', finish);
            window.removeEventListener('pointercancel', cancel);
            activeTeardowns.delete(cancel);
        };

        const finish = (e: PointerEvent) => {
            detach();
            handlers.onEnd?.(e);
        };

        const cancel = () => {
            detach();
            handlers.onCancel?.();
        };

        window.addEventListener('pointermove', onMove);
        window.addEventListener('pointerup', finish);
        window.addEventListener('pointercancel', cancel);
        activeTeardowns.add(cancel);
        return detach;
    };
}

/** Translate the element under the pointer into a drop target. */
export function targetFromElement(
    element: Element,
    clientY: number,
    duration: number,
    grabOffsetY = 0,
): DragStateTarget | undefined {
    const kind = element.getAttribute('data-drop-kind');
    const date = element.getAttribute('data-drop-date');
    if (!date) return undefined;
    if (kind === 'grid-day') return { kind, date };
    if (kind !== 'day-time') return undefined;

    const rawStart = Number(element.getAttribute('data-start-minute') ?? 0);
    const startMinute = Number.isFinite(rawStart)
        ? Math.min(MINUTES_PER_DAY, Math.max(0, rawStart))
        : 0;
    const rect = element.getBoundingClientRect();
    const minute = snappedDropMinuteFrom(
        clientY - grabOffsetY - rect.top,
        duration,
        startMinute,
    );
    return { kind, date, minute, duration };
}

/** The drop target under a client point, if any. */
export function dropTargetAt(
    clientX: number,
    clientY: number,
    duration: number,
    grabOffsetY = 0,
): DragStateTarget | undefined {
    const element = document.elementFromPoint(clientX, clientY)?.closest('[data-drop-kind]');
    return element ? targetFromElement(element, clientY, duration, grabOffsetY) : undefined;
}

/** Swallow the click that follows a completed drag, so it does not open the inspector. */
export function suppressUpcomingClick(): void {
    const suppress = (click: Event) => {
        click.stopPropagation();
        click.preventDefault();
    };
    window.addEventListener('click', suppress, true);
    setTimeout(() => {
        window.removeEventListener('click', suppress, true);
    }, 0);
}

export interface DropDragOptions<TItem, TPayload> {
    setDragState: (state: DragState | undefined) => void;
    dragState: (item: TItem) => DragState;
    duration: (item: TItem) => number;
    grabOffsetY?: (downEvent: PointerEvent | MouseEvent, item: TItem) => number;
    payloadFor: (item: TItem, target: DragStateTarget) => TPayload | undefined;
    onDrop: (item: TItem, payload: TPayload) => void;
}

/**
 * Shared pointer-drag pipeline: threshold, target tracking, shared drag state,
 * click suppression, and drop commit.
 */
export function createDropDragController<TItem, TPayload>(
    options: DropDragOptions<TItem, TPayload>,
): (downEvent: PointerEvent | MouseEvent, item: TItem) => void {
    const track = createPointerGestureRecognizer();

    return (downEvent, item) => {
        if (downEvent.button !== 0) return;
        downEvent.preventDefault();

        const startX = downEvent.clientX;
        const startY = downEvent.clientY;
        const duration = options.duration(item);
        const grabOffsetY = options.grabOffsetY?.(downEvent, item) ?? 0;
        const state = options.dragState(item);
        let dragging = false;
        let target: DragStateTarget | undefined;

        track({
            onMove: (move) => {
                if (!dragging) {
                    const moved = Math.hypot(move.clientX - startX, move.clientY - startY);
                    if (moved < DRAG_THRESHOLD_PX) return;
                    dragging = true;
                }
                target = dropTargetAt(move.clientX, move.clientY, duration, grabOffsetY);
                options.setDragState({ ...state, target });
            },
            onEnd: () => {
                options.setDragState(undefined);
                if (!dragging) return;
                suppressUpcomingClick();
                if (!target) return;
                const payload = options.payloadFor(item, target);
                if (payload) options.onDrop(item, payload);
            },
            onCancel: () => {
                options.setDragState(undefined);
            },
        });
    };
}
