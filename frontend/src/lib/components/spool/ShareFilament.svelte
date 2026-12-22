<script lang="ts">
	// "Share this filament" when the catalog lacks it, "Suggest a correction"
	// when the catalog has it with other values, and nothing when it has it
	// the same. Each opens a GitHub issue form, filled in, in a new tab;
	// Rollcall itself sends nothing.
	import { api } from '#lib/api/client.ts';
	import type { Filament } from '#lib/api/types.ts';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import {
		additionUrl,
		correctionChanges,
		correctionUrl,
		findMatch,
		searchQuery
	} from '#lib/util/shareFilament.ts';

	let { filament }: { filament: Filament } = $props();

	let link = $state<{ href: string; label: string } | null>(null);

	$effect(() => {
		const f = filament;
		link = null;
		if (!prefs.shareFilaments) return;
		let stale = false;
		api
			.catalog(searchQuery(f), 50)
			.then((r) => {
				// No catalog to look in, or sharing turned off on the server.
				if (stale || !r.enabled || !r.share_url) return;
				const hit = findMatch(f, r.results);
				if (!hit) {
					link = { href: additionUrl(f, r.share_url), label: 'Share this filament' };
				} else if (correctionChanges(f, hit).length > 0) {
					link = { href: correctionUrl(f, hit, r.share_url), label: 'Suggest a correction' };
				}
			})
			.catch(() => {
				// Without the catalog it can't tell which to offer: offer neither.
			});
		return () => {
			stale = true;
		};
	});
</script>

{#if link}
	<div class="mt-3 border-t border-slate-100 pt-3 text-sm dark:border-line-soft">
		<a
			href={link.href}
			target="_blank"
			rel="noopener noreferrer"
			class="font-semibold text-orange-700 hover:underline dark:text-orange-400"
		>
			{link.label}
		</a>
		<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
			Opens a form on GitHub, filled in from this filament. Nothing is sent until you submit it.
		</p>
	</div>
{/if}
