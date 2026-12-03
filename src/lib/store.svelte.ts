import { commands, events, safeInvoke, type AppError } from './safeInvoke.svelte';
import { err, ok, type Result } from 'neverthrow';
import { describeAppError, normalizeAppError, unknownAppError } from './errors';
import { notifyError } from './toast';
import type { AppSettings } from './domain';

export class AppStore {
    settings = $state<AppSettings | null>(null);
    loaded = $state(false);
    /** Fatal load/bootstrap failure; per-operation failures are surfaced as notifications. */
    error = $state<string | null>(null);

    private initPromise: Promise<Result<void, AppError>> | undefined;

    // Idempotent settings bootstrap, cached as a promise so overlapping callers
    // share one load. It deliberately does not use `hydrateOnce`: that wraps a
    // component `$effect`, and this store is a module-level singleton outside any
    // component. Transient `'not-ready'` responses during startup are retried in
    // `bootstrap()`.
    init(): Promise<Result<void, AppError>> {
        this.initPromise ??= this.bootstrap();
        return this.initPromise;
    }

    private async bootstrap(): Promise<Result<void, AppError>> {
        // A webview can issue commands before Rust's `setup` hook has managed the
        // store, which answers `not-ready` until then. Retry that one briefly
        // instead of caching the failure and rendering "Loading..." forever.
        for (let attempt = 0; attempt < 40; attempt += 1) {
            const result = await this.refresh();
            if (result.isOk()) {
                this.loaded = true;
                return result;
            }
            if (result.error.code !== 'not-ready') return result;
            await new Promise((resolve) => setTimeout(resolve, 150));
        }
        return err(unknownAppError('The backend did not finish starting.'));
    }

    async refresh(): Promise<Result<void, AppError>> {
        const result = await safeInvoke(commands.getSettings());

        if (result.isErr()) {
            console.error('Failed to refresh settings:', result.error);
            return err(normalizeAppError(result.error));
        }

        this.settings = result.value;
        this.error = null;
        return ok(undefined);
    }

    /**
     * Run a backend mutation command and report failure as a transient error
     * notification. `store.error` stays reserved for the fatal load/bootstrap path.
     */
    async mutate<T>(
        operation: string,
        action: () => Promise<T>,
    ): Promise<Result<T, AppError>> {
        const result = await safeInvoke(action());
        if (result.isErr()) {
            notifyError(`${operation}: ${describeAppError(result.error)}`);
        }
        return result;
    }
}

export const store = new AppStore();

if (typeof window !== 'undefined') {
    void events.settingsUpdated.listen(() => {
        void store.refresh();
    });
}
