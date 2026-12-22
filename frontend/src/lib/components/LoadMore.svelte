<script lang="ts">
	// The end of a list that is loaded a page at a time: how much is showing,
	// and the next page, which loads by itself as this comes near the screen.
	// The button is there for when it doesn't.
	import Notice from '#lib/components/Notice.svelte';

	let {
		shown,
		total,
		noun,
		loading,
		error,
		onmore,
		class: cls = ''
	}: {
		/** How many are on the page. */
		shown: number;
		/** How many there are in all, when the server said. */
		total: number | null;
		/** What they are, in the plural: "spools". */
		noun: string;
		loading: boolean;
		/** Why the last page didn't load; loading by itself stops until the button is pressed. */
		error: string | null;
		onmore: () => void;
		class?: string;
	} = $props();

	/** Loads the next page when the end of the list comes near the screen. */
	function nearEnd(node: HTMLElement) {
		if (typeof IntersectionObserver === 'undefined') return;
		const io = new IntersectionObserver(
			(entries) => {
				if (entries.some((e) => e.isIntersecting) && !error) onmore();
			},
			{ rootMargin: '600px' }
		);
		io.observe(node);
		return { destroy: () => io.disconnect() };
	}
</script>

<div class="flex flex-col items-center gap-2 text-sm {cls}" aria-live="polite">
	{#if error}
		<Notice kind="error">{error}</Notice>
	{/if}
	<p class="text-slate-600 dark:text-slate-400">
		Showing {shown.toLocaleString()}{total !== null ? ` of ${total.toLocaleString()}` : ''}
		{noun}
	</p>
	<button
		type="button"
		onclick={onmore}
		disabled={loading}
		class="rounded-lg px-4 py-2 font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-line-strong dark:hover:bg-slate-800"
	>
		{loading ? 'Loading…' : 'Load more'}
	</button>
	<!-- Watched again after each page, in case the end is still in sight. -->
	{#key shown}
		<div use:nearEnd aria-hidden="true"></div>
	{/key}
</div>
