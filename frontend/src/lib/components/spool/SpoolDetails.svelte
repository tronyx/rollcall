<script lang="ts">
	// "This spool": what is known about this one spool, and its edit form.
	import { api } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import SpoolEditForm from '#lib/components/SpoolEditForm.svelte';
	import SpoolNfcTags from '#lib/components/spool/SpoolNfcTags.svelte';
	import NfcToast from '#lib/components/NfcToast.svelte';
	import type { SpoolView } from '#lib/state/spoolView.svelte.ts';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import { checkOverdue, notCheckedSince } from '#lib/util/stocktake.ts';
	import {
		acquiredLine,
		dateTime,
		dayOf,
		grams,
		money,
		netWeight,
		valueLeft
	} from '#lib/util/format.ts';

	let { view, spool }: { view: SpoolView; spool: Spool } = $props();

	// What linking an NFC tag has to say, shown below the list it's a row of.
	let tags = $state<SpoolNfcTags | null>(null);
	let tagStatus = $state<string | null>(null);

	/** "Take one out": one spool of this entry gets an entry of its own. */
	const takeOneOut = () =>
		view.run('Could not take the spool out.', async () => {
			await view.landed(await api.splitSpool(spool.id));
		});

	const unlinkTag = () =>
		view.run('Could not forget the tag.', async () => {
			view.spool = await api.unlinkPrinterTag(spool.id);
		});
</script>

<section class="card max-lg:order-1">
	<div class="mb-2 flex items-center justify-between">
		<h2 class="font-semibold">This spool</h2>
		{#if view.editing !== 'spool' && view.canEdit}
			<button
				type="button"
				class="-my-1 rounded px-2 py-1 link-action"
				aria-label="Edit this spool"
				onclick={() => (view.editing = 'spool')}
			>
				Edit
			</button>
		{/if}
	</div>
	{#if view.editing === 'spool'}
		<SpoolEditForm
			{spool}
			locations={view.locations}
			onSaved={async (s) => {
				view.editing = null;
				await view.landed(s);
			}}
			onCancel={() => (view.editing = null)}
		/>
	{:else}
		<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
			<dt class="text-slate-500 dark:text-slate-400">Net weight</dt>
			<dd>{netWeight(spool)}</dd>
			<dt class="text-slate-500 dark:text-slate-400">Comes as</dt>
			<dd>{spool.is_refill ? 'Refill' : 'Spool'}</dd>
			<dt class="text-slate-500 dark:text-slate-400">
				{spool.is_refill ? 'Reusable spool' : 'Empty spool'}
			</dt>
			<dd>{spool.tare_weight_g != null ? grams(spool.tare_weight_g) : '—'}</dd>
			<dt class="text-slate-500 dark:text-slate-400">Acquired</dt>
			<dd>{acquiredLine(spool) ?? '—'}</dd>
			<!-- What its owner paid isn't shared with someone who may only look. -->
			<dt class="text-slate-500 dark:text-slate-400" class:hidden={!view.canEdit}>Price</dt>
			<dd class:hidden={!view.canEdit}>
				{spool.purchase_price != null
					? `${spool.purchase_price.toFixed(2)} ${spool.currency}`
					: '—'}
				{#if valueLeft(spool) != null}
					<span class="text-slate-500 dark:text-slate-400">
						· {money(valueLeft(spool)!, spool.currency)} left
					</span>
				{/if}
				{#if spool.discounted}
					<span
						class="ml-1 rounded-full bg-emerald-100 px-2 py-0.5 text-xs font-medium text-emerald-800 dark:bg-emerald-950 dark:text-emerald-200"
					>
						<MenuIcon name="tag" class="mr-0.5 inline size-3 align-[-1px]" />{spool.discount_note ??
							'Discounted'}
					</span>
				{/if}
			</dd>
			<dt class="text-slate-500 dark:text-slate-400">Lot</dt>
			<dd>{spool.lot_number ?? '—'}</dd>
			{#if spool.printer_tag}
				<dt class="text-slate-500 dark:text-slate-400">RFID tag</dt>
				<dd class="flex flex-wrap items-center gap-x-3">
					<span title={spool.printer_tag}>Linked: goes into its AMS slot by itself</span>
					{#if view.canEdit}
						<button
							type="button"
							class="text-sm font-semibold text-accent-700 disabled:opacity-50 dark:text-accent-400"
							disabled={view.busy}
							onclick={unlinkTag}
						>
							Forget tag
						</button>
					{/if}
				</dd>
			{/if}
			<SpoolNfcTags
				bind:this={tags}
				{spool}
				canEdit={view.canEdit}
				onchanged={(s) => (view.spool = s)}
				onstatus={(t) => (tagStatus = t)}
			/>
			<dt class="text-slate-500 dark:text-slate-400">Opened</dt>
			<dd>{spool.opened_at ? dateTime(spool.opened_at) : '—'}</dd>
			<dt class="text-slate-500 dark:text-slate-400">Last dried</dt>
			<dd>{spool.last_dried_at ? dateTime(spool.last_dried_at) : '—'}</dd>
			{#if spool.dry_by}
				<dt class="text-slate-500 dark:text-slate-400">Dry by</dt>
				<dd class="flex flex-wrap items-center gap-x-3">
					<span class={spool.needs_drying ? 'font-medium text-amber-800 dark:text-amber-300' : ''}>
						{spool.needs_drying ? `Due since ${dayOf(spool.dry_by)}` : dayOf(spool.dry_by)}
					</span>
					{#if view.canEdit}
						<button
							type="button"
							class="link-action"
							onclick={() => view.quickSave({ last_dried_at: new Date().toISOString() })}
						>
							Dried it today
						</button>
					{/if}
				</dd>
			{/if}
			{#if spool.emptied_at}
				<dt class="text-slate-500 dark:text-slate-400">Emptied</dt>
				<dd>{dateTime(spool.emptied_at)}</dd>
			{/if}
			<dt class="text-slate-500 dark:text-slate-400">Last checked</dt>
			<dd>
				{#if checkOverdue(spool, prefs.stocktakeMonths)}
					<span class="font-medium text-amber-800 dark:text-amber-300">
						{notCheckedSince(spool)}
					</span>
				{:else}
					{spool.last_checked_at ? dateTime(spool.last_checked_at) : 'Never'}
				{/if}
			</dd>
			<dt class="text-slate-500 dark:text-slate-400">Added</dt>
			<dd>{dateTime(spool.created_at)}</dd>
		</dl>
		<NfcToast
			text={tagStatus}
			onclose={() => {
				tags?.stop();
				tagStatus = null;
			}}
		/>
		{#if spool.notes}
			<p class="mt-3 text-sm whitespace-pre-line text-slate-700 dark:text-slate-300">
				{spool.notes}
			</p>
		{/if}
		{#if view.canEdit && spool.spool_count > 1 && spool.spools_left > 1}
			<div class="mt-3 border-t border-slate-100 pt-3 dark:border-line-soft">
				<button type="button" class="btn-press" disabled={view.busy} onclick={takeOneOut}>
					Take one out
				</button>
				<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
					Gives one of these {spool.spool_count} spools an entry of its own{spool.status ===
						'active' || spool.status === 'drying'
						? ', the one in use'
						: ''}, to open, dry, move or weigh by itself. Opening one or putting it in a printer
					does this too.
				</p>
			</div>
		{/if}
	{/if}
</section>
