<script lang="ts">
	// The list didn't load: why, what is still on the page, and a way to try again.
	import Notice from '#lib/components/Notice.svelte';

	let {
		message,
		stale,
		onretry
	}: {
		message: string;
		/** What was loaded before is still shown. */
		stale: boolean;
		onretry: () => Promise<void>;
	} = $props();

	let retrying = $state(false);

	async function retry() {
		retrying = true;
		try {
			await onretry();
		} finally {
			retrying = false;
		}
	}
</script>

<Notice kind="error">
	<div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
		<p>
			{message}
			{stale ? 'Showing what was loaded last.' : "Your spools aren't shown until it loads."}
		</p>
		<button
			type="button"
			onclick={retry}
			disabled={retrying}
			class="rounded-lg bg-white px-3 py-1.5 text-sm font-semibold text-slate-900 ring-1 ring-orange-300 hover:bg-orange-100 disabled:opacity-50 dark:bg-slate-900 dark:text-slate-100 dark:ring-orange-800 dark:hover:bg-slate-800"
		>
			{retrying ? 'Trying…' : 'Retry'}
		</button>
	</div>
</Notice>
