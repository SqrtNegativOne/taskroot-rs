export type UndoShortcutAction = 'undo' | 'redo' | null;

function isEditableTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    const tag = target.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
    return target.isContentEditable || target.closest('[contenteditable="true"]') !== null;
}

/**
 * Resolve global `Ctrl+Z` / `Ctrl+Shift+Z` / `Ctrl+Y` (and `Cmd` on macOS)
 * shortcuts, yielding to native text undo whenever an editable control has focus.
 */
export function resolveUndoShortcut(event: KeyboardEvent): UndoShortcutAction {
    if (event.defaultPrevented || event.altKey) return null;
    if (!(event.ctrlKey || event.metaKey)) return null;
    if (isEditableTarget(event.target)) return null;

    const key = event.key.toLowerCase();
    if (key === 'z') {
        return event.shiftKey ? 'redo' : 'undo';
    }
    if (key === 'y' && !event.shiftKey && event.ctrlKey) {
        return 'redo';
    }
    return null;
}
