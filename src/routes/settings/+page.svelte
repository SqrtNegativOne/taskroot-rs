<script lang="ts">
    import { onMount } from 'svelte';

    import { commands, safeInvoke } from '$lib/safeInvoke.svelte';
    import { useActiveCalendars } from '$lib/sharedQueries.svelte';
    import { store } from '$lib/store.svelte';

    import SettingRow from './SettingRow.svelte';
    import AccountPanel from './AccountPanel.svelte';
    import type {
        AppSettings,
        ClockStyle,
        ColourScheme,
        SettingPatch,
        SettingsSchema,
        SettingValue,
    } from '$lib/domain';

    const ACCOUNT_TAB_ID = 'account';
    type SettingKey = keyof AppSettings;

    let schema = $state<SettingsSchema | null>(null);
    let settings = $derived(store.settings);
    const calendarsQuery = useActiveCalendars();
    let calendars = $derived(calendarsQuery.data ?? []);
    let activeTabId = $state(ACCOUNT_TAB_ID);
    let saveError = $state<string | null>(null);

    function isSettingKey(id: string, current: AppSettings): id is SettingKey {
        return Object.hasOwn(current, id);
    }

    function isColourScheme(value: SettingValue): value is ColourScheme {
        return value === 'slate' || value === 'ember';
    }

    function isClockStyle(value: SettingValue): value is ClockStyle {
        return value === 'flowtime' || value === 'counter';
    }

    function buildSettingPatch(id: string, value: SettingValue): SettingPatch | null {
        switch (id) {
            case 'colour_scheme':
                return isColourScheme(value) ? { key: id, value } : null;
            case 'default_task_list':
            case 'default_event_list':
                return typeof value === 'string' ? { key: id, value } : null;
            case 'earliest_wake_up_time':
            case 'default_task_duration':
            case 'flowtime_break_divisor':
            case 'pause_minutes':
            case 'tracker_opacity':
            case 'focus_feed_port':
                return typeof value === 'number' && Number.isFinite(value)
                    ? { key: id, value: Math.round(value) }
                    : null;
            case 'clock_style':
                return isClockStyle(value) ? { key: id, value } : null;
            case 'mini_tracker_enabled':
            case 'focus_feed_enabled':
                return typeof value === 'boolean' ? { key: id, value } : null;
            default:
                return null;
        }
    }

    function settingValue(id: string): SettingValue | undefined {
        if (!settings || !isSettingKey(id, settings)) return undefined;
        return settings[id];
    }

    onMount(() => {
        void Promise.all([loadSchema(), store.init()]);
    });

    async function loadSchema(): Promise<void> {
        const result = await safeInvoke(commands.getSettingsSchema());
        result.match(
            (loaded) => {
                schema = loaded;
            },
            (error) => console.error('Failed to load schema:', error)
        );
    }

    async function handleSettingChange(id: string, value: SettingValue): Promise<void> {
        saveError = null;
        const patch = buildSettingPatch(id, value);
        if (!patch) {
            saveError = `Could not save "${id}". The value is invalid.`;
            return;
        }
        const result = await safeInvoke(commands.updateSetting(patch));
        if (result.isErr()) {
            console.error(`Failed to update setting ${id}:`, result.error);
            saveError = `Could not save "${id}". The change was discarded.`;
            return;
        }
        await store.refresh();
    }
</script>

<div class="settings-container">
    {#if schema}
        <div class="sidebar">
            <nav>
                <button
                    class:active={activeTabId === ACCOUNT_TAB_ID}
                    onclick={() => (activeTabId = ACCOUNT_TAB_ID)}
                >
                    Account
                </button>
                {#each schema.tabs as tab (tab.id)}
                    <button
                        class:active={activeTabId === tab.id}
                        onclick={() => (activeTabId = tab.id)}
                    >
                        {tab.label}
                    </button>
                {/each}
            </nav>
        </div>

        <div class="content">
            {#if saveError}
                <div class="save-error" role="alert">{saveError}</div>
            {/if}

            {#if activeTabId === ACCOUNT_TAB_ID}
                <div class="tab-content">
                    <h1>Account</h1>
                    <AccountPanel />
                </div>
            {:else}
                {#each schema.tabs as tab (tab.id)}
                    {#if activeTabId === tab.id}
                        <div class="tab-content">
                            <h1>{tab.label}</h1>
                            {#each tab.sections as section (section.name)}
                                <section class="settings-section">
                                    <h2>{section.name}</h2>
                                    <div class="settings-list">
                                        {#each section.settings as item (item.id)}
                                            <SettingRow
                                                {item}
                                                {calendars}
                                                value={settingValue(item.id)}
                                                onchange={(value: SettingValue) => handleSettingChange(item.id, value)}
                                            />
                                        {/each}
                                    </div>
                                </section>
                            {/each}
                        </div>
                    {/if}
                {/each}
            {/if}
        </div>
    {:else}
        <div class="loading">Loading settings...</div>
    {/if}
</div>

<style>
    .settings-container {
        display: flex;
        height: 100%;
        background-color: var(--bg);
        color: var(--fg);
        overflow: hidden;
    }

    .save-error {
        margin-bottom: 20px;
        padding: 10px 14px;
        border: 1px solid var(--tag-red);
        border-radius: 4px;
        color: var(--tag-red);
        font-size: 13px;
    }

    .sidebar {
        width: 200px;
        border-right: 1px solid var(--border);
        padding: 20px 0;
        background-color: var(--bg-highlight);
    }

    nav {
        display: flex;
        flex-direction: column;
        gap: 4px;
    }

    nav button {
        text-align: left;
        padding: 10px 20px;
        background: none;
        border: none;
        cursor: pointer;
        font-size: 14px;
        color: var(--fg-muted);
        border-radius: 0;
    }

    nav button:hover {
        background-color: var(--bg-surface-hover);
    }

    nav button.active {
        background-color: var(--bg-active);
        font-weight: bold;
        color: var(--fg);
    }

    .content {
        flex: 1;
        padding: 30px 40px;
        overflow-y: auto;
    }

    .tab-content h1 {
        margin-top: 0;
        margin-bottom: 30px;
        font-size: 24px;
    }

    .settings-section {
        margin-bottom: 40px;
    }

    .settings-section h2 {
        font-size: 16px;
        color: var(--fg-dim);
        text-transform: uppercase;
        letter-spacing: 0.05em;
        margin-bottom: 15px;
        border-bottom: 1px solid var(--border);
        padding-bottom: 5px;
    }

    .settings-list {
        display: flex;
        flex-direction: column;
        gap: 20px;
    }

    .loading {
        display: flex;
        align-items: center;
        justify-content: center;
        height: 100%;
        width: 100%;
        color: var(--fg-dim);
    }
</style>
