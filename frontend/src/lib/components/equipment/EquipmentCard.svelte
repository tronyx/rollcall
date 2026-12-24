<script lang="ts">
	// One piece of equipment in the list.
	import { api, ApiError, serverUrl } from '#lib/api/client.ts';
	import type { Equipment, Wear } from '#lib/api/types.ts';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import WearBadge from '#lib/components/WearBadge.svelte';
	import { kindLabel, lowLine, makerLine, printerLine, specLine } from '#lib/util/equipment.ts';
	import { acquiredLine } from '#lib/util/format.ts';

	let {
		item: e,
		wear,
		onedit,
		onchanged
	}: {
		item: Equipment;
		/** What it has been through on its printer, when that is counted. */
		wear?: Wear;
		onedit: (id: string) => void;
		/** After Used one, with the item as it is now. */
		onchanged?: (e: Equipment) => void;
	} = $props();

	let using = $state(false);
	let error = $state<string | null>(null);

	// One was used, for a swap: one fewer, never below 0.
	async function useOne() {
		using = true;
		error = null;
		try {
			onchanged?.(await api.useEquipment(e.id));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not take one off.';
		} finally {
			using = false;
		}
	}
</script>

<li
	class="card flex flex-col transition motion-safe:hover:-translate-y-0.5 hover:shadow-md {e.retired
		? 'opacity-60'
		: ''}"
>
	<div class="flex items-start gap-3">
		{#if e.photo_url}
			<img
				src={serverUrl(e.photo_url)}
				alt=""
				loading="lazy"
				width="56"
				height="56"
				class="size-14 shrink-0 rounded-xl object-cover ring-1 ring-slate-200 dark:ring-line-strong"
			/>
		{/if}
		<div class="min-w-0 flex-1">
			<p class="flex flex-wrap items-center gap-1.5 text-xs font-semibold">
				<span
					class="rounded-full px-2 py-0.5 {e.category === 'equipment'
						? 'bg-sky-100 text-sky-800 dark:bg-sky-900/60 dark:text-sky-200'
						: 'bg-violet-100 text-violet-800 dark:bg-violet-900/60 dark:text-violet-200'}"
				>
					{kindLabel(e.kind) ?? (e.category === 'equipment' ? 'Equipment' : 'Accessory')}
				</span>
				{#if e.retired}<span
						class="rounded-full px-2 py-0.5 text-slate-600 ring-1 ring-line-strong dark:text-slate-300"
					>
						retired
					</span>{/if}
				{#if e.running_low}<span
						class="rounded-full bg-red-100 px-2 py-0.5 text-red-800 dark:bg-red-950 dark:text-red-200"
						title={lowLine(e) ?? undefined}
					>
						Running low
					</span>{/if}
			</p>
			<h2 class="mt-1.5 text-base leading-snug font-semibold">
				{e.name}{#if e.quantity !== 1}<span
						class="ml-1 font-mono text-slate-500 tabular-nums dark:text-slate-400"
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
	<p
		class="mt-3 flex flex-wrap gap-x-3 gap-y-1 border-t border-slate-100 pt-3 text-xs text-slate-500 dark:border-line-soft dark:text-slate-400"
	>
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
		{#if e.price != null}<span class="font-mono text-slate-700 tabular-nums dark:text-slate-200">
				{e.price.toFixed(2)}
				{e.currency}
			</span>{/if}
		{#if e.discounted}<span class="inline-flex items-center gap-1">
				<MenuIcon name="tag" class="size-3.5 shrink-0" />{e.discount_note ?? 'Discounted'}
			</span>{/if}
	</p>
	{#if e.keep_at_least != null && !e.retired}
		<p class="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
			<span
				class="tabular-nums {e.running_low
					? 'font-semibold text-red-700 dark:text-red-300'
					: 'text-slate-600 dark:text-slate-300'}"
			>
				{lowLine(e)}
			</span>
			<button
				type="button"
				data-write
				class="link-action pointer-coarse:min-h-11"
				disabled={using || e.quantity === 0}
				aria-label="Used one {e.name}"
				onclick={useOne}
			>
				Used one
			</button>
			{#if error}<span class="text-red-700 dark:text-red-300" role="alert">{error}</span>{/if}
		</p>
	{/if}
	{#if wear && !e.retired}<WearBadge {wear} />{/if}
	{#if e.notes}
		<p class="mt-2 text-sm whitespace-pre-line text-slate-700 dark:text-slate-300">
			{e.notes}
		</p>
	{/if}
</li>
