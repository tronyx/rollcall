<script lang="ts">
	// The shopping list on the home page: filaments with fewer spools left
	// than you keep, filaments that run out soon at the pace they're used, and
	// filaments the shop's open orders need more of than there is.
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { MaterialForecast, Reorder } from '#lib/api/types.ts';
	import { daysWords, onlyByPace } from '#lib/util/care.ts';
	import ColorSwatch from './ColorSwatch.svelte';
	import FindItMenu from './FindItMenu.svelte';
	import NoticeIcon, { NOTICE_TINT } from './NoticeIcon.svelte';

	let {
		reorders,
		busy = null,
		onbuy,
		onchanged
	}: {
		reorders: Reorder[];
		/** The filament whose "Add spool(s)" is opening. */
		busy?: string | null;
		onbuy: (r: Reorder) => void;
		/** After a filament was taken off the list. */
		onchanged: () => void;
	} = $props();

	let materials = $state<MaterialForecast[]>([]);
	let skipping = $state<string | null>(null);
	let error = $state('');

	// Materials running low as a whole, for when it's the material you buy
	// and the colour matters less. Read again whenever the list changes.
	$effect(() => {
		if (!reorders.length) {
			materials = [];
			return;
		}
		api
			.reorderOutlook()
			.then((o) => (materials = o.materials.filter((m) => m.due)))
			.catch(() => {});
	});

	async function skip(r: Reorder) {
		skipping = r.filament_id;
		error = '';
		try {
			await api.skipReorder(r.filament_id, true);
			onchanged();
		} catch (e) {
			error = e instanceof ApiError ? e.message : "Couldn't take it off the list.";
		} finally {
			skipping = null;
		}
	}

	const quiet = 'text-accent-800/80 dark:text-accent-200/80';
	const action =
		'tap-pad shrink-0 font-semibold underline-offset-2 hover:underline disabled:opacity-50';
</script>

{#if reorders.length}
	<details class="rounded-lg px-3 py-2 text-sm {NOTICE_TINT}">
		<summary class="cursor-pointer font-medium">
			<NoticeIcon kind="warning" class="mr-1 inline-block align-[-4px]" />
			{reorders.length === 1
				? 'Time to reorder 1 filament'
				: `Time to reorder ${reorders.length} filaments`}
		</summary>
		<ul class="mt-2 space-y-2">
			{#each reorders as r (r.filament_id)}
				<li class="flex flex-wrap items-center gap-x-2 gap-y-0.5">
					<ColorSwatch hex={r.color_hex} size="xs" />
					{#if r.spool_id}
						<a href={resolve('/spools/[id]', { id: r.spool_id })} class="hover:underline">
							{r.name}
						</a>
					{:else}
						<span>{r.name}</span>
					{/if}
					<span class="ml-auto flex shrink-0 items-center gap-3">
						<FindItMenu what={{ terms: r.name }} filamentId={r.filament_id} class={action} />
						{#if onlyByPace(r)}
							<button
								type="button"
								data-write
								class={action}
								disabled={skipping !== null}
								title="Stop suggesting this filament when it runs low"
								onclick={() => skip(r)}
							>
								{skipping === r.filament_id ? 'Removing…' : 'Not this one'}
							</button>
						{/if}
						<button
							type="button"
							data-write
							class={action}
							disabled={busy !== null}
							onclick={() => onbuy(r)}
						>
							{busy === r.filament_id ? 'Opening…' : 'Add spool(s)'}
						</button>
					</span>
					<span class="w-full pl-6 {quiet}">{r.reason}</span>
				</li>
			{/each}
		</ul>
		{#if materials.length}
			<p class="mt-3 {quiet}">
				All colors together:
				{#each materials as m, i (m.material_code)}
					{i ? ', ' : ''}{m.material_code}
					{m.grams_left <= 0 ? 'is used up' : `lasts ${daysWords(m.days_left)}`}
				{/each}.
			</p>
		{/if}
		{#if error}<p class="mt-2 font-medium" role="alert">{error}</p>{/if}
		<p class="mt-2 {quiet}">
			<a href={resolve('/settings') + '#general'} class="underline underline-offset-2">
				Change how far ahead you're warned
			</a>
		</p>
	</details>
{/if}
