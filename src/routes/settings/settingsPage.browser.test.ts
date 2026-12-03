import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { mockTauriInvoke } from '$lib/../test/tauriMock';
import type { AppSettings, SettingsSchema } from '$lib/domain';
import { store } from '$lib/store.svelte';
import SettingsPage from './+page.svelte';

vi.mock('@tauri-apps/api/core', async () => {
    const { mockTauriInvoke } = await import('../../test/tauriMock');
    return { invoke: mockTauriInvoke().invoke };
});

const tauri = mockTauriInvoke();

const defaultSettings: AppSettings = {
    colour_scheme: 'slate',
    default_task_list: '',
    default_event_list: '',
    earliest_wake_up_time: 0,
    default_task_duration: 0,
    clock_style: 'flowtime',
    flowtime_break_divisor: 5,
    pause_minutes: 10,
    mini_tracker_enabled: false,
    tracker_opacity: 85,
    focus_feed_enabled: false,
    focus_feed_port: 8765,
};

const schema: SettingsSchema = {
    tabs: [
        {
            id: 'do_screen',
            label: 'Do screen',
            sections: [
                {
                    name: 'Stopwatch',
                    settings: [
                        {
                            id: 'mini_tracker_enabled',
                            label: 'Enable Mini Tracker',
                            keywords: [],
                            type: 'checkbox',
                            defaultValue: false,
                        },
                        {
                            id: 'clock_style',
                            label: 'Clock Style',
                            keywords: [],
                            type: 'select',
                            defaultValue: 'flowtime',
                            options: [
                                { value: 'flowtime', label: 'Flowtime' },
                                { value: 'counter', label: 'Counter' },
                            ],
                        },
                    ],
                },
            ],
        },
    ],
};

describe('Settings page', () => {
    beforeEach(() => {
        tauri.reset();
        store.settings = { ...defaultSettings };
        tauri.stubCommandValue('get_settings_schema', schema);
        tauri.stubCommandValue('get_settings', { ...defaultSettings });
        tauri.stubCommandValue('get_active_calendars', []);
        tauri.stubCommandValue('get_accounts', { activeId: null, profiles: [] });
        tauri.stubCommandValue('update_setting', null);
    });

    it('sends typed SettingPatch without manual set_minitracker_visible side effect', async () => {
        render(SettingsPage);

        await fireEvent.click(await screen.findByRole('button', { name: 'Do screen' }));
        await fireEvent.click(screen.getByRole('switch', { name: 'Enable Mini Tracker' }));

        await waitFor(() => {
            expect(tauri.invoke).toHaveBeenCalledWith(
                'update_setting',
                { patch: { key: 'mini_tracker_enabled', value: true } },
                undefined,
            );
        });
        expect(tauri.invoke).not.toHaveBeenCalledWith(
            'set_minitracker_visible',
            expect.anything(),
            expect.anything(),
        );
    });

    it('displays a save error banner when the backend rejects a patch', async () => {
        tauri.stubCommand('update_setting', () =>
            Promise.reject({ code: 'invalid-input', message: 'out of range' }),
        );

        render(SettingsPage);

        await fireEvent.click(await screen.findByRole('button', { name: 'Do screen' }));
        await fireEvent.change(screen.getByLabelText('Clock Style'), {
            target: { value: 'counter' },
        });

        expect(await screen.findByRole('alert')).toBeTruthy();
    });
});
