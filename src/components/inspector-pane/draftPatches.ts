import type { AppTask, TaskPatch } from '../../lib/domain';

/**
 * Apply typed `TaskPatch` updates onto a local unsaved draft task so users can
 * edit fields in the inspector before the single `create_task` write fires.
 */
export function applyTaskPatchesLocally(task: AppTask, patches: readonly TaskPatch[]): AppTask {
    const next: AppTask = { ...task };
    for (const patch of patches) {
        switch (patch.field) {
            case 'title':
                next.title = patch.value;
                break;
            case 'status':
                next.status = patch.value;
                break;
            case 'priority':
                next.priority = patch.value;
                break;
            case 'tags':
                next.tags = patch.value;
                break;
            case 'parentTask':
                next.parentTask = patch.value;
                break;
            case 'dependencies':
                next.dependencies = patch.value;
                break;
            case 'est':
                next.est = patch.value;
                break;
            case 'timeSpent':
                next.timeSpent = patch.value;
                break;
            case 'remoteCollectionId':
                next.remoteCollectionId = patch.value;
                break;
            case 'notes':
                next.notes = patch.value;
                break;
            case 'start':
                next.start = patch.value;
                break;
            case 'due':
                next.due = patch.value;
                break;
            case 'completedAt':
                next.completedAt = patch.value;
                break;
            case 'rrule':
                next.rrule = patch.value;
                break;
            case 'geo':
                next.geo = patch.value;
                break;
            case 'alarms':
                next.alarms = patch.value;
                break;
            case 'timezone':
                next.timezone = patch.value;
                break;
        }
    }
    return next;
}
