<script lang="ts">
    import { commands, safeInvoke } from '$lib/safeInvoke.svelte';
    import { describeAppError } from '$lib/errors';
    import { store } from '$lib/store.svelte';
    import { notifyError } from '$lib/toast';

    let isRefreshing = $state(false);
    let busy = $derived(isRefreshing || store.isCalendarLoading);

    async function refresh(): Promise<void> {
        if (isRefreshing) return;
        isRefreshing = true;
        const result = await safeInvoke(commands.refreshData());
        isRefreshing = false;
        if (result.isErr()) {
            notifyError(`Refresh failed: ${describeAppError(result.error)}`);
        }
    }
</script>

<button
    onclick={refresh}
    disabled={busy}
    style="padding: 0 4px; display: flex; background: transparent; border: none; cursor: pointer; color: inherit; align-items: center;"
    aria-label="Reload from CalDAV"
    title={store.isCalendarLoading ? 'Loading from CalDAV...' : 'Reload from CalDAV'}
>
    <span class="material-symbols-outlined {busy ? 'spinning' : ''}" style="font-size: 18px;">
        refresh
    </span>
</button>
