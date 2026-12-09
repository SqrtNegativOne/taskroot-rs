import { commands, events, safeInvoke, type AppError } from './safeInvoke.svelte';
import { err, ok, type Result } from 'neverthrow';
import { describeAppError, normalizeAppError, unknownAppError } from './errors';
import { notifyError, notifyInfo } from './toast';
import type { AppSettings } from './domain';
import type { StoreLoadStatus, UndoState } from './bindings/index.generated';

const EMPTY_UNDO_STATE: UndoState = {
    canUndo: false,
    canRedo: false,
    undoLabel: null,
    redoLabel: null,
};

export class AppStore {
    settings = $state<AppSettings | null>(null);
    loaded = $state(false);
    /** Fatal load/bootstrap failure; per-operation failures are surfaced as notifications. */
    error = $state<string | null>(null);
    loadStatus = $state<StoreLoadStatus>({ kind: 'idle' });
    undoState = $state<UndoState>({ ...EMPTY_UNDO_STATE });
    private undoInFlight = false;

    private initPromise: Promise<Result<void, AppError>> | undefined;

    get isCalendarLoading(): boolean {
        return this.loadStatus.kind === 'loading';
    }

    init(): Promise<Result<void, AppError>> {
        this.initPromise ??= this.bootstrap();
        return this.initPromise;
    }

    private async bootstrap(): Promise<Result<void, AppError>> {
        for (let attempt = 0; attempt < 40; attempt += 1) {
            const result = await this.refresh();
            if (result.isOk()) {
                this.loaded = true;
                void this.syncRuntimeStatus();
                return result;
            }
            if (result.error.code !== 'not-ready') return result;
            await new Promise((resolve) => setTimeout(resolve, 150));
        }
        return err(unknownAppError('The backend did not finish starting.'));
    }

    private async syncRuntimeStatus(): Promise<void> {
        const [statusResult, undoResult] = await Promise.all([
            safeInvoke(commands.getStoreStatus()),
            safeInvoke(commands.getUndoState()),
        ]);
        if (statusResult.isOk() && statusResult.value) {
            this.loadStatus = statusResult.value;
        }
        if (undoResult.isOk() && undoResult.value) {
            this.undoState = undoResult.value;
        }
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

    async undo(): Promise<void> {
        if (this.undoInFlight || !this.undoState.canUndo) return;
        this.undoInFlight = true;
        try {
            const result = await this.mutate('Failed to undo', () => commands.undo());
            if (result.isOk() && result.value) {
                notifyInfo(`Undid: ${result.value.label}`);
            }
        } finally {
            this.undoInFlight = false;
        }
    }

    async redo(): Promise<void> {
        if (this.undoInFlight || !this.undoState.canRedo) return;
        this.undoInFlight = true;
        try {
            const result = await this.mutate('Failed to redo', () => commands.redo());
            if (result.isOk() && result.value) {
                notifyInfo(`Redid: ${result.value.label}`);
            }
        } finally {
            this.undoInFlight = false;
        }
    }
}

export const store = new AppStore();

if (typeof window !== 'undefined') {
    void events.settingsUpdated.listen(() => {
        void store.refresh();
    });
    void events.storeStatusChanged.listen((event) => {
        store.loadStatus = event.payload;
    });
    void events.undoStateChanged.listen((event) => {
        store.undoState = event.payload;
    });
}
