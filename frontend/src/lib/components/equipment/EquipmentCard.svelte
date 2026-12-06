<script lang="ts">
	// One piece of equipment in the list.
	import { serverUrl } from '#lib/api/client.ts';
	import type { Equipment, Wear } from '#lib/api/types.ts';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import WearBadge from '#lib/components/WearBadge.svelte';
	import { kindLabel, makerLine, printerLine, specLine } from '#lib/util/equipment.ts';
	import { acquiredLine } from '#lib/util/format.ts';

	let {
		item: e,
		wear,
		onedit
	}: {
		item: Equipment;
		/** What it has been through on its printer, when that is counted. */
		wear?: Wear;
		onedit: (id: string) => void;
	} = $props();
</script>

<li class="card {e.retired ? 'opacity-60' : ''}">
	<div class="flex items-start gap-3">
		{#if e.photo_url}
			<img
				src={serverUrl(e.photo_url)}
				alt=""
				loading="lazy"
				width="56"
				height="56"
				class="size-14 shrink-0 rounded-lg object-cover ring-1 ring-slate-200 dark:ring-slate-700"
			/>
		{/if}
		<div class="min-w-0 flex-1">
			<p class="text-xs font-medium text-slate-500 dark:text-slate-400">
				{kindLabel(e.kind) ?? (e.category === 'equipment' ? 'Equipment' : 'Accessory')}
				{#if e.retired}· retired{/if}
			</p>
			<h2 class="font-semibold">
				{e.name}{#if e.quantity !== 1}<span
						class="ml-1 text-slate-500 dark:text-slate-400 tabular-nums"
					>
						×{e.quantity}
					</span>{/if}
			</h2>
			{#if makerLine(e)}
				<p class="text-sm text-slate-600 dark:text-slate-400">{makerLine(e)}</p>
			{/if}
		</div>
		<button
			type="button"
			data-write
			class="-m-2 shrink-0 rounded p-2 link-action"
			aria-label="Edit {e.name}"
			onclick={() => onedit(e.id)}
		>
			Edit
		</button>
	</div>
	<p class="mt-2 flex flex-wrap gap-x-3 gap-y-1 text-xs text-slate-500 dark:text-slate-400">
		<span
			class="inline-flex items-center gap-1 {e.installed
				? 'font-medium text-slate-700 dark:text-slate-200'
				: ''}"
		>
			<MenuIcon name="printer" class="size-3.5 shrink-0" />{printerLine(e)}
		</span>
		{#if specLine(e)}<span>{specLine(e)}</span>{/if}
		{#if acquiredLine( { acquisition: e.acquisition, purchase_date: e.acquired_on, vendor: e.acquired_from } )}
			<span>
				{acquiredLine({
					acquisition: e.acquisition,
					purchase_date: e.acquired_on,
					vendor: e.acquired_from
				})}
			</span>
		{/if}
		{#if e.price != null}<span>{e.price.toFixed(2)} {e.currency}</span>{/if}
		{#if e.discounted}<span class="inline-flex items-center gap-1">
				<MenuIcon name="tag" class="size-3.5 shrink-0" />{e.discount_note ?? 'Discounted'}
			</span>{/if}
	</p>
	{#if wear && !e.retired}<WearBadge {wear} />{/if}
	{#if e.notes}
		<p class="mt-2 text-sm whitespace-pre-line text-slate-700 dark:text-slate-300">
			{e.notes}
		</p>
	{/if}
</li>
