import { describe, expect, it } from 'vitest';
import { resolveUndoShortcut } from './undoShortcuts';

function makeEvent(overrides: Partial<KeyboardEvent> & { target?: EventTarget | null } = {}): KeyboardEvent {
    const { target = null, ...init } = overrides;
    const event = new KeyboardEvent('keydown', init);
    Object.defineProperty(event, 'target', { value: target });
    return event;
}

describe('resolveUndoShortcut', () => {
    it('maps Ctrl/Cmd+Z to undo and Ctrl+Shift+Z / Ctrl+Y to redo', () => {
        expect(resolveUndoShortcut(makeEvent({ key: 'z', ctrlKey: true }))).toBe('undo');
        expect(resolveUndoShortcut(makeEvent({ key: 'Z', metaKey: true }))).toBe('undo');
        expect(resolveUndoShortcut(makeEvent({ key: 'z', ctrlKey: true, shiftKey: true }))).toBe('redo');
        expect(resolveUndoShortcut(makeEvent({ key: 'z', metaKey: true, shiftKey: true }))).toBe('redo');
        expect(resolveUndoShortcut(makeEvent({ key: 'y', ctrlKey: true }))).toBe('redo');
    });

    it('yields to native text editing when focus is inside an editable element', () => {
        const input = document.createElement('input');
        const textarea = document.createElement('textarea');
        const editable = document.createElement('div');
        editable.setAttribute('contenteditable', 'true');

        expect(resolveUndoShortcut(makeEvent({ key: 'z', ctrlKey: true, target: input }))).toBeNull();
        expect(resolveUndoShortcut(makeEvent({ key: 'z', ctrlKey: true, target: textarea }))).toBeNull();
        expect(resolveUndoShortcut(makeEvent({ key: 'y', ctrlKey: true, target: editable }))).toBeNull();
    });

    it('ignores unmodified keys and Alt combinations', () => {
        expect(resolveUndoShortcut(makeEvent({ key: 'z' }))).toBeNull();
        expect(resolveUndoShortcut(makeEvent({ key: 'z', ctrlKey: true, altKey: true }))).toBeNull();
    });
});
