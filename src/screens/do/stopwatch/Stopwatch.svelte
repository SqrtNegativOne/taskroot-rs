<script lang="ts">
    import { stopwatchState } from './engine.svelte';
    import { isTypingTarget, resolveStopwatchKeyCommand } from './shortcuts';
    import StopwatchDisplay from './StopwatchDisplay.svelte';
    import ActiveTaskDisplay from './ActiveTaskDisplay.svelte';
    import './stopwatch.css';

    let activeTask = $derived(
        stopwatchState.activeTaskTitle !== undefined
            ? { title: stopwatchState.activeTaskTitle }
            : undefined,
    );

    function handleKeydown(e: KeyboardEvent) {
        if (isTypingTarget(e.target)) return;

        const cmd = resolveStopwatchKeyCommand(e, stopwatchState.isTimedPause);
        if (cmd !== null) {
            e.preventDefault();
            if (cmd.kind === 'togglePause') void stopwatchState.togglePause();
            else if (cmd.kind === 'adjustPause') void stopwatchState.adjustPause(cmd.delta);
            else void stopwatchState.toggle();
            return;
        }

        if (e.code === 'KeyR' && (e.metaKey || e.ctrlKey)) {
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
