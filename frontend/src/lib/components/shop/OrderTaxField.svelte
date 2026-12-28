<script lang="ts">
	// How an order's tax is set, once tax is on in Shop settings: a saved
	// rate (the one its address suggests, to start with), the order's own
	// copy of the rate it used, a rate typed for it, no tax for a reason, or
	// the amount typed. The server works the sums out (see the preview).
	import type { NewOrder, Order, OrderTotals, TaxChoice, TaxRate } from '#lib/api/types.ts';
	import { rateText, UNTAXED_REASONS } from '#lib/util/orders.ts';

	let {
		draft = $bindable(),
		order,
		rates,
		preview
	}: {
		draft: NewOrder;
		/** The order as saved; null while a new one is being made. */
		order: Order | null;
		/** The shop's saved rates. */
		rates: TaxRate[];
		/** What the server last worked out for the form, with its suggestion. */
		preview: OrderTotals | null;
	} = $props();

	const uid = $props.id();
	const hint = 'text-xs text-slate-500 dark:text-slate-400';

	/** The order's own copy of the rate it used, to keep or go back to. */
	const copy = $derived(order?.tax_details?.source ? order.tax_details : null);
	/** The saved rate the copy came from, when it's changed since. */
	const newer = $derived.by(() => {
		if (!copy?.rate_id) return null;
		const r = rates.find((x) => x.id === copy.rate_id && !x.archived_at);
		if (!r) return null;
		const same =
			Number(r.total) === Number(copy.total_rate) &&
			r.prices_include === copy.prices_include &&
			r.shipping_taxed === copy.shipping_taxed &&
			r.round_each === copy.round_each;
		return same ? null : r;
	});
	// The saved rates to pick, less the copy's own unless it's changed since.
	const live = $derived(
		rates.filter((r) => !r.archived_at && !(copy?.rate_id && r.id === copy.rate_id && !newer))
	);

	/** The form's choice, as the list's value. */
	const choice = $derived.by(() => {
		const t = draft.tax_details;
		if (!t || t.mode === 'manual') return 'manual';
		if (t.mode === 'untaxed') return 'untaxed';
		if (t.rate_id) return copy?.rate_id === t.rate_id && !newer ? 'copy' : `rate:${t.rate_id}`;
		if (t.parts) return 'typed';
		return copy ? 'copy' : 'manual';
	});

	function choose(v: string) {
		const keep = (over: TaxChoice) => (draft.tax_details = over);
		if (v === 'copy') keep({ mode: 'rate' });
		else if (v.startsWith('rate:')) keep({ mode: 'rate', rate_id: v.slice(5) });
		else if (v === 'typed') keep({ mode: 'rate', label: 'Tax', parts: [{ name: 'Tax', rate: 0 }] });
		else if (v === 'untaxed') keep({ mode: 'untaxed', untaxed_reason: null, untaxed_note: null });
		else {
			// Typed over what was worked out: it starts from that amount.
			if (preview && draft.tax_details?.mode === 'rate') draft.tax = preview.tax;
			keep({ mode: 'manual' });
		}
	}

	/** The switches in effect: as overridden on the form, else as the rate has them. */
	const worked = $derived(preview?.tax_details ?? null);
	const shippingTaxed = $derived(
		draft.tax_details?.shipping_taxed ?? worked?.shipping_taxed ?? false
	);
	const pricesInclude = $derived(
		draft.tax_details?.prices_include ?? worked?.prices_include ?? false
	);

	const suggestion = $derived(preview?.suggestion ?? null);
	/** Whether the suggested rate is the one in use. */
	const usingSuggested = $derived.by(() => {
		const r = suggestion?.rate;
		return !!r && (choice === `rate:${r.id}` || (choice === 'copy' && copy?.rate_id === r.id));
	});
	/** The suggested rate, when it isn't the one in use. */
	const suggested = $derived(usingSuggested ? null : (suggestion?.rate ?? null));
	/** No tax suggested for an exempt customer, and whether it's in use. */
	const untaxedWhy = $derived(suggestion?.untaxed_reason ?? null);
	const usingUntaxed = $derived(
		!!untaxedWhy && choice === 'untaxed' && draft.tax_details?.untaxed_reason === untaxedWhy
	);
	function useUntaxed() {
		draft.tax_details = {
			mode: 'untaxed',
			untaxed_reason: untaxedWhy,
			untaxed_note: suggestion?.untaxed_note ?? null
		};
	}
</script>

<div class="grid gap-3 sm:grid-cols-4">
	<div class="block sm:col-span-2">
		<label for="{uid}-tax" class="field-label">Tax</label>
		<select
			id="{uid}-tax"
			class="field mt-1 w-full"
			value={choice}
			onchange={(e) => choose(e.currentTarget.value)}
		>
			{#if copy}
				<option value="copy">
					This order's rate: {rateText({ name: copy.name, total: copy.total_rate })}
				</option>
			{/if}
			{#each live as r (r.id)}
				<option value="rate:{r.id}">{rateText(r)}</option>
			{/each}
			<option value="typed">A rate for this order only</option>
			<option value="untaxed">No tax</option>
			<option value="manual">Type the tax</option>
		</select>
	</div>

	{#if choice === 'manual'}
		<label class="block">
			<span class="field-label">Tax amount</span>
			<input type="number" min="0" step="0.01" bind:value={draft.tax} class="field mt-1 w-full" />
		</label>
		{#if copy}
			<div class="flex items-end">
				<button type="button" class="link-action text-sm" onclick={() => choose('copy')}>
					Go back to the calculated tax
				</button>
			</div>
		{/if}
	{:else if choice === 'untaxed' && draft.tax_details}
		<div class="block">
			<label for="{uid}-why" class="field-label">Why there is no tax</label>
			<select
				id="{uid}-why"
				bind:value={draft.tax_details.untaxed_reason}
				required
				class="field mt-1 w-full"
			>
				<option value={null} disabled>Choose…</option>
				{#each UNTAXED_REASONS as r (r.value)}
					<option value={r.value}>{r.label}</option>
				{/each}
			</select>
		</div>
		<label class="block">
			<span class="field-label">Reason note</span>
			<input
				bind:value={draft.tax_details.untaxed_note}
				required={draft.tax_details.untaxed_reason === 'other'}
				maxlength="500"
				placeholder="Certificate number…"
				class="field mt-1 w-full"
			/>
		</label>
	{:else if choice === 'typed' && draft.tax_details?.parts}
		<label class="block">
			<span class="field-label">Percent</span>
			<input
				type="number"
				min="0"
				max="100"
				step="0.000001"
				bind:value={draft.tax_details.parts[0].rate}
				class="field mt-1 w-full"
			/>
		</label>
		<label class="block">
			<span class="field-label">Called on the invoice</span>
			<input
				value={draft.tax_details.label ?? ''}
				oninput={(e) => {
					if (!draft.tax_details?.parts) return;
					const v = e.currentTarget.value;
					draft.tax_details.label = v;
					draft.tax_details.parts[0].name = v.trim() || 'Tax';
				}}
				maxlength="40"
				list="{uid}-tax-labels"
				class="field mt-1 w-full"
			/>
			<datalist id="{uid}-tax-labels">
				{#each ['Sales tax', 'VAT', 'GST', 'HST'] as n (n)}<option value={n}></option>{/each}
			</datalist>
		</label>
	{/if}

	{#if (choice === 'copy' || choice === 'typed' || choice.startsWith('rate:')) && draft.tax_details}
		<div class="flex flex-wrap gap-x-4 gap-y-1 sm:col-span-4">
			<label class="inline-flex items-center gap-2 text-sm">
				<input
					type="checkbox"
					class="size-4 rounded accent-accent-600"
					checked={shippingTaxed}
					onchange={(e) => {
						if (draft.tax_details) draft.tax_details.shipping_taxed = e.currentTarget.checked;
					}}
				/>
				Tax on shipping
			</label>
			<label class="inline-flex items-center gap-2 text-sm">
				<input
					type="checkbox"
					class="size-4 rounded accent-accent-600"
					checked={pricesInclude}
					onchange={(e) => {
						if (draft.tax_details) draft.tax_details.prices_include = e.currentTarget.checked;
					}}
				/>
				Prices include tax
			</label>
		</div>
	{/if}

	{#if newer && (choice === 'copy' || choice === 'manual')}
		<p class="text-sm sm:col-span-4" role="status">
			{newer.name} is now {+Number(newer.total).toFixed(6)}%. This order uses
			{+Number(copy?.total_rate ?? 0).toFixed(6)}%.
			<button type="button" class="link-action ml-1" onclick={() => choose(`rate:${newer.id}`)}>
				Use the new rate
			</button>
		</p>
	{/if}

	{#if suggestion?.warning}
		<p class="text-sm text-amber-800 sm:col-span-4 dark:text-amber-300" role="status">
			{suggestion.warning}
		</p>
	{/if}
	{#if usingUntaxed}
		<p class="{hint} sm:col-span-4">Suggested for this order: the customer is tax exempt.</p>
	{:else if untaxedWhy}
		<p class="text-sm sm:col-span-4">
			Suggested for this order: no tax, as the customer is tax exempt.
			<button type="button" class="link-action ml-1" onclick={useUntaxed}>Use it</button>
		</p>
	{:else if usingSuggested}
		<p class="{hint} sm:col-span-4">Suggested for this order.</p>
	{:else if suggested}
		<p class="text-sm sm:col-span-4">
			Suggested for this order: {rateText(suggested)}
			<button type="button" class="link-action ml-1" onclick={() => choose(`rate:${suggested.id}`)}>
				Use it
			</button>
		</p>
	{:else if suggestion?.ties.length}
		<p class="text-sm text-amber-800 sm:col-span-4 dark:text-amber-300">
			{suggestion.message}
			{#each suggestion.ties as r (r.id)}
				<button type="button" class="link-action ml-2" onclick={() => choose(`rate:${r.id}`)}>
					Use {r.name}
				</button>
			{/each}
		</p>
	{:else if suggestion?.message && !suggestion.rate && choice !== 'untaxed'}
		<p class="{hint} sm:col-span-4">{suggestion.message}</p>
	{/if}
</div>
