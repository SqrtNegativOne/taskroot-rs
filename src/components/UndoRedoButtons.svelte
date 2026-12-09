<script lang="ts">
    import { store } from '$lib/store.svelte';

    let undoTitle = $derived(
        store.undoState.undoLabel
            ? `Undo: ${store.undoState.undoLabel} (Ctrl+Z)`
            : 'Nothing to undo (Ctrl+Z)',
    );
    let redoTitle = $derived(
        store.undoState.redoLabel
            ? `Redo: ${store.undoState.redoLabel} (Ctrl+Y)`
            : 'Nothing to redo (Ctrl+Y)',
    );
</script>

<button
    type="button"
    onclick={() => { void store.undo(); }}
    disabled={!store.undoState.canUndo}
    class="undo-btn"
    aria-label="Undo"
    title={undoTitle}
>
    <span class="material-symbols-outlined" style="font-size: 18px;">undo</span>
</button>
<button
    type="button"
    onclick={() => { void store.redo(); }}
    disabled={!store.undoState.canRedo}
    class="undo-btn"
    aria-label="Redo"
    title={redoTitle}
>
    <span class="material-symbols-outlined" style="font-size: 18px;">redo</span>
</button>

<style>
    .undo-btn {
        padding: 0 4px;
        display: flex;
        background: transparent;
        border: none;
        cursor: pointer;
        color: inherit;
        align-items: center;
    }

    .undo-btn:disabled {
        opacity: 0.35;
        cursor: default;
    }
</style>
