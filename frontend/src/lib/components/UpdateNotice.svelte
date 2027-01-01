<script lang="ts">
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import { api } from '#lib/api/client.ts';
	import type { UpdateStatus } from '#lib/api/types.ts';
	import { dayOf } from '#lib/util/format.ts';
	import { howToUpdate } from '#lib/util/howInstalled.ts';
	import { onMount } from 'svelte';

	// Dismissing hides this newer build; the next one shows again.
	const KEY = 'rollcall.update-dismissed';
	let status = $state<UpdateStatus | null>(null);
	let install = $state<string | undefined>();
	let dismissed = $state<string | null>(null);

	onMount(() => {
		try {
			dismissed = localStorage.getItem(KEY);
		} catch {
			// Private windows may refuse; it just shows again next visit.
		}
		api
			.updateStatus()
			.then(async (s) => {
				if (s.newer || s.release_newer)
					install = await api.about().then(
						(a) => a.details?.install,
						() => undefined
					);
				status = s;
			})
			.catch(() => {});
	});

	function dismiss() {
		if (!shown) return;
		dismissed = shown.key;
		try {
			localStorage.setItem(KEY, dismissed);
		} catch {
			// See above.
		}
	}

	// A newer build of this channel, or else a release with a higher version.
	const shown = $derived.by(() => {
		if (status?.newer) {
			const n = status.newer;
			return {
				key: n.commit,
				what: `A newer Rollcall ${status.channel === 'develop' ? 'preview' : 'release'} is out`,
				detail: ` with ${n.changes} ${n.changes === 1 ? 'change' : 'changes'}`,
				day: n.published_at,
				url: n.url
			};
		}
		if (status?.release_newer && status.latest_release) {
			const r = status.latest_release;
			return {
				key: `v${r.version}`,
				what: `Rollcall ${r.version} is out`,
				detail: '',
				day: r.published_at,
				url: r.url
			};
		}
		return null;
	});
	const newer = $derived(shown && shown.key !== dismissed ? shown : null);
</script>

{#if newer}
	<div
		class="mb-4 flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg px-3 py-2 text-sm {NOTICE_TINT} print:hidden"
		role="status"
	>
		<NoticeIcon kind="info" />
		<p class="min-w-0 flex-1">
			<span class="font-semibold">{newer.what}</span>{newer.detail}{newer.day
				? ` (${dayOf(newer.day)})`
				: ''}. {howToUpdate(install)}
		</p>
		<a
			href={newer.url}
			target="_blank"
			rel="noopener noreferrer"
			class="font-semibold underline-offset-2 hover:underline"
		>
			What's new
		</a>
		<button
			type="button"
			onclick={dismiss}
			class="text-sky-800/80 hover:text-sky-950 dark:text-sky-200/80 dark:hover:text-white"
		>
			Dismiss
		</button>
	</div>
{/if}
