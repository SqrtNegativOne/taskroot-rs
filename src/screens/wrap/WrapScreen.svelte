<script lang="ts">
    import './wrap.css';
    import { useNow } from '../../lib/useNow.svelte';
    import { isPostMidnightWrap, tomorrowOf, wrapTargetDate } from './wrapWindow';
    import WrapDayView from './WrapDayView.svelte';

    const now = useNow(60_000);
    let nowDate = $derived(new Date(now.ms));
    let isYesterday = $derived(isPostMidnightWrap(nowDate));
    let wrapDate = $derived(wrapTargetDate(nowDate));
    let tomorrow = $derived(tomorrowOf(wrapDate));
</script>

<WrapDayView {wrapDate} {tomorrow} {isYesterday} />
