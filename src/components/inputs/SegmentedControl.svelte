<script lang="ts">
    interface Option {
        value: string;
        label: string;
        ariaLabel?: string;
        color?: string;
    }

    interface Props {
        value: string;
        options: Option[];
        onchange: (value: string) => void;
        disabled?: boolean;
        ariaLabel?: string;
        class?: string;
    }

    let {
        value,
        options,
        onchange,
        disabled = false,
        ariaLabel,
        class: className = '',
    }: Props = $props();
</script>

<div class={`segmented-control ${className}`.trim()} role="group" aria-label={ariaLabel}>
    {#each options as option (option.value)}
        <button
            type="button"
            class="segmented-option"
            class:is-selected={value === option.value}
            aria-pressed={value === option.value}
            aria-label={option.ariaLabel ?? option.label}
            style:--seg-color={option.color}
            {disabled}
            onclick={() => onchange(option.value)}
        >
            {option.label}
        </button>
    {/each}
</div>

<style>
    .segmented-control {
        display: inline-flex;
        flex-wrap: wrap;
        gap: 4px;
    }

    .segmented-option {
        --seg-color: var(--accent);
        display: inline-flex;
        align-items: center;
        justify-content: center;
        min-width: 28px;
        height: 24px;
        padding: 0 7px;
        border: 1px solid var(--border);
        border-radius: 4px;
        background: transparent;
        color: var(--fg-muted);
        font: inherit;
        font-size: 0.85em;
        font-variant-numeric: tabular-nums;
        cursor: pointer;
        transition: background-color 100ms, border-color 100ms, color 100ms;
    }

    .segmented-option:hover:not(:disabled) {
        background: var(--bg-surface-hover);
        color: var(--fg);
    }

    .segmented-option.is-selected {
        border-color: var(--seg-color);
        background: color-mix(in srgb, var(--seg-color) 16%, transparent);
        color: var(--seg-color);
        font-weight: 600;
    }

    .segmented-option:disabled {
        cursor: not-allowed;
        opacity: 0.5;
    }
</style>
