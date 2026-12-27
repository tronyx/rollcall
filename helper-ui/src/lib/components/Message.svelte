<script lang="ts">
	import type { Snippet } from 'svelte';

	let {
		kind = 'info',
		class: extra = '',
		children
	}: {
		/** An error is read out at once; anything else when the reader is free. */
		kind?: 'info' | 'success' | 'error';
		class?: string;
		children: Snippet;
	} = $props();

	const tint = {
		info: 'bg-slate-100 text-slate-700 dark:bg-raised dark:text-slate-200',
		success: 'bg-emerald-50 text-emerald-900 dark:bg-emerald-950 dark:text-emerald-200',
		error: 'bg-red-50 text-red-900 dark:bg-red-950 dark:text-red-200'
	};
</script>

<div
	class="rounded-lg px-3 py-2 text-sm {tint[kind]} {extra}"
	role={kind === 'error' ? 'alert' : 'status'}
>
	{@render children()}
</div>
