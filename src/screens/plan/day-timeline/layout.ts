import type { LaidEvent, UnlaidEvent } from './types';

/**
 * Overlap layout: assign each event to the earliest free lane and give every
 * connected overlap cluster a uniform lane count.
 */
export function layoutEvents(events: UnlaidEvent[]): LaidEvent[] {
    const sorted = [...events].sort(
        (a, b) => a.startMins - b.startMins || b.endMins - a.endMins,
    );
    const result: LaidEvent[] = [];
    let cluster: Omit<LaidEvent, 'lanes'>[] = [];
    let laneEnds: number[] = [];
    let clusterEnd = -Infinity;

    const flush = () => {
        const lanes = laneEnds.length;
        for (const item of cluster) {
            result.push({ ...item, lanes });
        }
        cluster = [];
        laneEnds = [];
    };

    for (const ev of sorted) {
        if (cluster.length > 0 && ev.startMins >= clusterEnd) {
            flush();
        }
        let lane = laneEnds.findIndex((end) => end <= ev.startMins);
        if (lane === -1) {
            lane = laneEnds.length;
            laneEnds.push(ev.endMins);
        } else {
            laneEnds[lane] = ev.endMins;
        }
        cluster.push({ event: ev.event, startMins: ev.startMins, endMins: ev.endMins, lane });
        if (ev.endMins > clusterEnd) clusterEnd = ev.endMins;
    }

    if (cluster.length > 0) flush();
    return result;
}
