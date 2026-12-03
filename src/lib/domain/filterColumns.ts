import type { EventFilterColumn, TaskFilterColumn } from '../bindings/index.generated';

export type FilterColumnType =
    | 'Text'
    | 'Number'
    | 'Date'
    | { readonly Enum: readonly string[] }
    | { readonly Relation: string };

export interface ColumnDef<C extends string = string> {
    readonly id: C;
    readonly label: string;
    readonly filterType: FilterColumnType;
    readonly sortable: boolean;
}

export const TASK_COLUMN_DEFS = {
    id: { id: 'id', label: 'ID', filterType: 'Text', sortable: false },
    title: { id: 'title', label: 'Title', filterType: 'Text', sortable: true },
    status: {
        id: 'status',
        label: 'Status',
        filterType: { Enum: ['todo', 'next-up', 'done', 'cancelled'] },
        sortable: false,
    },
    priority: { id: 'priority', label: 'Priority', filterType: 'Number', sortable: true },
    tags: { id: 'tags', label: 'Tags', filterType: { Relation: 'task_tags' }, sortable: false },
    added: { id: 'added', label: 'Created', filterType: 'Date', sortable: true },
    remoteCollectionId: {
        id: 'remoteCollectionId',
        label: 'Collection',
        filterType: 'Text',
        sortable: false,
    },
    start: { id: 'start', label: 'Start', filterType: 'Date', sortable: false },
    due: { id: 'due', label: 'Due', filterType: 'Date', sortable: true },
} as const satisfies Record<TaskFilterColumn, ColumnDef<TaskFilterColumn>>;

export const EVENT_COLUMN_DEFS = {
    remoteCollectionId: {
        id: 'remoteCollectionId',
        label: 'Calendar',
        filterType: 'Text',
        sortable: false,
    },
    title: { id: 'title', label: 'Title', filterType: 'Text', sortable: true },
    status: {
        id: 'status',
        label: 'Status',
        filterType: { Enum: ['confirmed', 'tentative', 'cancelled'] },
        sortable: false,
    },
    priority: { id: 'priority', label: 'Priority', filterType: 'Number', sortable: true },
    tags: { id: 'tags', label: 'Tags', filterType: { Relation: 'task_tags' }, sortable: false },
} as const satisfies Record<EventFilterColumn, ColumnDef<EventFilterColumn>>;

export const TASK_FILTER_COLUMNS: readonly ColumnDef<TaskFilterColumn>[] =
    Object.values(TASK_COLUMN_DEFS);
export const TASK_SORT_COLUMNS: readonly ColumnDef<TaskFilterColumn>[] =
    TASK_FILTER_COLUMNS.filter((column) => column.sortable);
export const EVENT_FILTER_COLUMNS: readonly ColumnDef<EventFilterColumn>[] =
    Object.values(EVENT_COLUMN_DEFS);
