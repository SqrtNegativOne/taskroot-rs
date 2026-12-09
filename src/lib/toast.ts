import { toast } from 'svelte-sonner';
import CopyableToast from '../components/CopyableToast.svelte';

export function notifyError(message: string): void {
    toast.custom(CopyableToast, {
        componentProps: { message },
        duration: Infinity,
    });
}

export function notifyInfo(message: string): void {
    toast.info(message, { duration: 2500 });
}
