<script lang="ts">
	// Says it once, in plain words, when the server refuses a change because
	// the account is view only: a button a page still offered, a role an
	// admin changed while the page was open. The account is read again, so
	// the page then stops offering what it can't do.
	import { api, handleViewOnly } from '#lib/api/client.ts';
	import { session } from '#lib/state/session.svelte.ts';
	import { onMount } from 'svelte';

	/** How long the notice stays up by itself. */
	const SHOW_MS = 8_000;

	let shown = $state(false);
	let timer: ReturnType<typeof setTimeout> | undefined;

	function show() {
		shown = true;
		clearTimeout(timer);
		timer = setTimeout(() => (shown = false), SHOW_MS);
		api
			.authStatus()
			.then((s) => {
				if (s.user) session.user = s.user;
			})
			.catch(() => {});
	}

	onMount(() => {
		handleViewOnly(show);
		return () => {
			handleViewOnly(() => {});
			clearTimeout(timer);
		};
	});
</script>

{#if shown}
	<div
		class="fixed inset-x-0 top-0 z-[60] flex justify-center px-3 pt-[max(0.5rem,env(safe-area-inset-top))] print:hidden"
	>
		<div
			class="flex max-w-xl items-center gap-3 rounded-xl bg-slate-900 px-4 py-2.5 text-sm text-white shadow-lg ring-1 ring-slate-700 dark:bg-slate-100 dark:text-slate-900 dark:ring-slate-300"
			role="alert"
		>
			<span class="min-w-0 flex-1">
				<strong class="font-semibold">Your account is view only.</strong>
				<span class="opacity-80">
					You can look around, but not change anything. Ask an admin if you need to.
				</span>
			</span>
			<button
				type="button"
				class="rounded-lg bg-white px-3 py-1.5 text-sm font-semibold text-slate-900 ring-1 ring-slate-300 hover:bg-slate-100 dark:bg-slate-800 dark:text-slate-100 dark:ring-line-strong dark:hover:bg-slate-700"
				onclick={() => (shown = false)}
			>
				OK
			</button>
		</div>
	</div>
{/if}
