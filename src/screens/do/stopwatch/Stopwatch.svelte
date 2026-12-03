<script lang="ts">
    import { stopwatchState } from './engine.svelte';
    import StopwatchDisplay from './StopwatchDisplay.svelte';
    import ActiveTaskDisplay from './ActiveTaskDisplay.svelte';
    import './stopwatch.css';

    let activeTask = $derived.by(() => {
        if (stopwatchState.labelSource !== 'task') return undefined;
        const title = stopwatchState.taskTitle ?? stopwatchState.label;
        return title !== undefined ? { title } : undefined;
    });

    // P toggles the timed pause; arrow keys resize an active pause by a minute.
    function handlePauseKey(e: KeyboardEvent): boolean {
        if (e.code === "KeyP") {
            e.preventDefault();
            void stopwatchState.togglePause();
            return true;
        }
        if (!stopwatchState.isPaused) return false;
        if (e.code === "ArrowUp" || e.code === "ArrowRight") {
            e.preventDefault();
            void stopwatchState.adjustPause(1);
            return true;
        }
        if (e.code === "ArrowDown" || e.code === "ArrowLeft") {
            e.preventDefault();
            void stopwatchState.adjustPause(-1);
            return true;
        }
        return false;
    }

    // Keyboard shortcuts
    function handleKeydown(e: KeyboardEvent) {
        if (e.target instanceof HTMLElement && e.target.matches('input, textarea, [contenteditable]')) {
            return;
        }

        if (handlePauseKey(e)) return;

        if (e.code === "Space") {
            e.preventDefault();
            void stopwatchState.toggle();
            return;
        }

        if (e.code === "KeyR" && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            void stopwatchState.reset();
        }
    }
</script>

<svelte:window onkeydown={handleKeydown} />

<section class="stopwatch-hero">
    <div class="stopwatch-stage" style="position: relative;">
        <StopwatchDisplay
            engine={stopwatchState}
            onToggle={() => { void stopwatchState.toggle(); }}
        />

        <ActiveTaskDisplay activeTask={activeTask} label={stopwatchState.label} />
    </div>
</section>
