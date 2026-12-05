<script lang="ts">
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import { canEdit } from '#lib/state/session.svelte.ts';

	let {
		spool,
		onChanged,
		class: cls = ''
	}: { spool: Spool; onChanged: (s: Spool) => void; class?: string } = $props();

	let busy = $state(false);
	let error = $state<string | null>(null);
	const label = $derived(
		spool.favorite ? `Take the star off ${spool.color_name}` : `Star ${spool.color_name}`
	);

	async function toggle() {
		busy = true;
		error = null;
		try {
			onChanged(await api.setFavorite(spool.id, !spool.favorite));
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not change the star.';
		} finally {
			busy = false;
		}
	}
</script>

<!-- A star: on to find this spool quickly with the Favorites filter. -->
<button
	type="button"
	onclick={toggle}
	disabled={busy || !canEdit(spool)}
	aria-pressed={spool.favorite}
	aria-label={label}
	title={error ?? label}
	class="relative z-10 rounded-full p-1 text-lg leading-none transition hover:bg-slate-100 disabled:opacity-50 dark:hover:bg-slate-800 {spool.favorite
		? 'text-amber-600 dark:text-amber-400'
		: 'text-slate-500 dark:text-slate-400'} {cls}"
>
	<svg viewBox="0 0 24 24" class="size-5" aria-hidden="true">
		<path
			d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.8l-5.2 2.8 1-5.8-4.3-4.1 5.9-.9z"
			fill={spool.favorite ? 'currentColor' : 'none'}
			stroke="currentColor"
			stroke-width="1.6"
			stroke-linejoin="round"
		/>
	</svg>
</button>
