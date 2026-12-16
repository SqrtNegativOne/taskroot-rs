<script lang="ts">
    const PLAY_FLASH_MS = 600;

    let {
        timeText,
        textColor,
        isPaused,
        isActive,
        hydrated = true,
        onpointerdown,
        onpointermove,
        onpointerup,
        onpointercancel,
    }: {
        timeText: string;
        textColor: string;
        isPaused: boolean;
        isActive: boolean;
        hydrated?: boolean;
        onpointerdown?: (event: PointerEvent) => void;
        onpointermove?: (event: PointerEvent) => void;
        onpointerup?: (event: PointerEvent) => void;
        onpointercancel?: (event: PointerEvent) => void;
    } = $props();

    let showPlayFlash = $state(false);
    let wasActive: boolean | undefined;
    let flashTimer: ReturnType<typeof setTimeout> | undefined;

    function clearFlash(): void {
        if (flashTimer !== undefined) {
            clearTimeout(flashTimer);
            flashTimer = undefined;
        }
        showPlayFlash = false;
    }

    $effect(() => {
        if (!hydrated) {
            wasActive = undefined;
            clearFlash();
            return;
        }
        if (wasActive === false && isActive) {
            clearFlash();
            showPlayFlash = true;
            flashTimer = setTimeout(() => {
                showPlayFlash = false;
                flashTimer = undefined;
            }, PLAY_FLASH_MS);
        } else if (!isActive) {
            clearFlash();
        }
        wasActive = isActive;
    });

    $effect(() => () => {
        clearFlash();
    });
</script>

<span
    class="minitracker-time"
    style="color: {textColor}"
    title="Drag to move"
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    {onpointercancel}
>
    <span
        class="minitracker-digits"
        class:is-paused={isPaused}
        class:is-flashing={showPlayFlash}
    >{timeText}</span>

    {#if isPaused}
        <span class="minitracker-status-icon is-pause" role="img" aria-label="Paused">
            <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <rect x="6" y="5" width="4" height="14" rx="1" />
                <rect x="14" y="5" width="4" height="14" rx="1" />
            </svg>
        </span>
    {:else if showPlayFlash}
        <span class="minitracker-status-icon is-play" role="img" aria-label="Playing">
            <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <path d="M8 5v14l11-7z" />
            </svg>
        </span>
    {/if}
</span>
