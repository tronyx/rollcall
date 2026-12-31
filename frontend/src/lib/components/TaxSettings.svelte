<script lang="ts">
	// Settings › Shop › Tax: whether the shop works tax out from saved rates,
	// its tax country and ID, and the rates it keeps. Off, an order has the
	// one Tax amount typed on it, as before.
	import { changed as differs, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewTaxRate, TaxRate, TaxSettings } from '#lib/api/types.ts';
	import Combobox from '#lib/components/Combobox.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { countries, countryName, searchCountries, type Country } from '#lib/util/countries.ts';
	import { dateOnly, localToday } from '#lib/util/format.ts';
	import { onMount } from 'svelte';

	const all = countries();
	const MOST_PARTS = 8;

	let saved = $state<TaxSettings | null>(null);
	let settings = $state<TaxSettings>({
		enabled: false,
		country: null,
		tax_id_label: null,
		tax_id: null
	});
	let rates = $state<TaxRate[]>([]);
	let savingSettings = $state(false);
	let error = $state<string | null>(null);
	let note = $state<string | null>(null);

	type PartForm = { name: string; rate: string };
	type RateForm = Omit<NewTaxRate, 'parts' | 'postal_prefixes' | 'checked_on'> & {
		parts: PartForm[];
		postal: string;
		checkedToday: boolean;
	};
	/** The rate being changed, or 'new'. */
	let editing = $state<string | null>(null);
	let form = $state<RateForm>(blank());
	let busy = $state(false);
	let deleting = $state<string | null>(null);

	function blank(): RateForm {
		return {
			name: '',
			label: '',
			country: settings.country ?? null,
			region: '',
			postal: '',
			is_home: false,
			prices_include: false,
			shipping_taxed: false,
			round_each: false,
			checkedToday: true,
			parts: [{ name: '', rate: '' }]
		};
	}

	onMount(async () => {
		try {
			const [s, r] = await Promise.all([api.taxSettings(), api.taxRates()]);
			saved = s;
			settings = { ...s };
			rates = r;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the tax settings.';
		}
	});

	unsaved(
		() =>
			(saved !== null && differs(settings, saved)) || (editing !== null && differs(form, opened)),
		'the tax settings'
	);

	async function saveSettings(e: SubmitEvent) {
		e.preventDefault();
		savingSettings = true;
		error = null;
		note = null;
		try {
			const body: TaxSettings = {
				enabled: settings.enabled,
				country: settings.country || null,
				tax_id_label: settings.tax_id_label?.trim() || null,
				tax_id: settings.tax_id?.trim() || null
			};
			saved = await api.setTaxSettings(body);
			settings = { ...saved };
			note = 'Saved.';
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the tax settings.';
		} finally {
			savingSettings = false;
		}
	}

	// The form as it opened, to tell whether anything's changed.
	let opened: unknown = null;

	function start(r: TaxRate | null) {
		editing = r?.id ?? 'new';
		error = null;
		form = r
			? {
					name: r.name,
					label: r.label,
					country: r.country ?? null,
					region: r.region ?? '',
					postal: r.postal_prefixes.join(', '),
					is_home: r.is_home,
					prices_include: r.prices_include,
					shipping_taxed: r.shipping_taxed,
					round_each: r.round_each,
					checkedToday: false,
					parts: r.parts.map((p) => ({ name: p.name, rate: String(p.rate) }))
				}
			: blank();
		opened = $state.snapshot(form);
	}

	/** A percent as it's shown: 9.975%, 1%. */
	function percent(v: number): string {
		return `${+v.toFixed(6)}%`;
	}

	const total = $derived(form.parts.reduce((sum, p) => sum + (Number(p.rate) || 0), 0));

	async function saveRate(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		const body: NewTaxRate = {
			name: form.name.trim(),
			label: form.label.trim(),
			country: form.country || null,
			region: form.region?.trim() || null,
			postal_prefixes: form.postal
				.split(',')
				.map((p) => p.trim())
				.filter(Boolean),
			is_home: form.is_home,
			prices_include: form.prices_include,
			shipping_taxed: form.shipping_taxed,
			round_each: form.round_each,
			checked_on: form.checkedToday ? localToday() : null,
			parts: form.parts.map((p) => ({ name: p.name.trim(), rate: Number(p.rate) || 0 }))
		};
		try {
			const isNew = editing === 'new';
			const kept = isNew ? await api.addTaxRate(body) : await api.updateTaxRate(editing!, body);
			// Only one rate is for pickup.
			const next = rates.map((r) =>
				r.id === kept.id ? kept : kept.is_home ? { ...r, is_home: false } : r
			);
			rates = isNew ? [...next, kept] : next;
			editing = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the tax rate.';
		} finally {
			busy = false;
		}
	}

	async function archive(r: TaxRate, on: boolean) {
		busy = true;
		error = null;
		try {
			const kept = on ? await api.archiveTaxRate(r.id) : await api.unarchiveTaxRate(r.id);
			rates = rates.map((x) => (x.id === kept.id ? kept : x));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not change the tax rate.';
		} finally {
			busy = false;
		}
	}

	async function remove(id: string) {
		busy = true;
		error = null;
		try {
			await api.deleteTaxRate(id);
			rates = rates.filter((r) => r.id !== id);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the tax rate.';
		} finally {
			deleting = null;
			busy = false;
		}
	}

	/** Where a rate is suggested: its region, country and postcodes. */
	function area(r: TaxRate): string {
		const place = [r.region, r.country ? countryName(r.country) : null].filter(Boolean).join(', ');
		const codes = r.postal_prefixes.length ? `postcodes ${r.postal_prefixes.join(', ')}` : '';
		return [place, codes].filter(Boolean).join(' · ') || 'Picked by hand';
	}

	function details(r: TaxRate): string {
		return [
			r.prices_include ? 'In the prices' : null,
			r.shipping_taxed ? 'Shipping taxed' : null,
			r.round_each ? 'Each part rounded alone' : null,
			r.checked_on ? `Checked ${dateOnly(r.checked_on)}` : 'Not checked yet'
		]
			.filter(Boolean)
			.join(' · ');
	}

	const current = $derived(rates.filter((r) => !r.archived_at));
	const archived = $derived(rates.filter((r) => r.archived_at));
</script>

{#snippet countryPicker(value: string | null | undefined, pick: (code: string | null) => void)}
	<Combobox
		items={all}
		id={(c) => c.code}
		search={searchCountries}
		{value}
		onpick={pick}
		label="Country"
		shown={value ? countryName(value) : 'No country'}
		searching="Type a country…"
		none="No country"
		nothing={(q) => `No country matches "${q}".`}
		class="mt-1"
	>
		{#snippet option(c: Country)}
			<span class="flex-1">{c.name}</span>
			<span class="text-xs text-slate-500 dark:text-slate-400">{c.code}</span>
		{/snippet}
	</Combobox>
{/snippet}

{#snippet editor()}
	<form onsubmit={saveRate} aria-label="Tax rate" class="grid gap-3 sm:grid-cols-2">
		<label class="block">
			<span class="field-label">Name *</span>
			<input
				bind:value={form.name}
				required
				placeholder="Austin, TX · UK VAT · Craft fair"
				class="field mt-1 w-full"
			/>
		</label>
		<label class="block">
			<span class="field-label">Shown on invoices as *</span>
			<input
				bind:value={form.label}
				required
				list="tax-labels"
				placeholder="Sales tax, VAT, GST…"
				class="field mt-1 w-full"
			/>
			<datalist id="tax-labels">
				{#each ['Sales tax', 'VAT', 'GST', 'HST', 'PST', 'QST'] as n (n)}
					<option value={n}></option>
				{/each}
			</datalist>
		</label>

		<fieldset class="sm:col-span-2">
			<legend class="field-label">Parts</legend>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				One for a single rate; one each for a state, county, city or district that add up.
			</p>
			{#each form.parts as part, i (i)}
				<div class="mt-2 flex items-center gap-2">
					<input
						bind:value={part.name}
						required
						aria-label="Part {i + 1} name"
						placeholder={i === 0 ? 'State, VAT, GST…' : 'City, county, district…'}
						class="field min-w-0 flex-1"
					/>
					<input
						bind:value={part.rate}
						required
						type="number"
						min="0"
						max="100"
						step="0.000001"
						aria-label="Part {i + 1} percent"
						class="field w-28"
					/>
					<span class="text-sm">%</span>
					{#if form.parts.length > 1}
						<button
							type="button"
							class="text-sm font-medium text-red-700 hover:underline dark:text-red-400"
							onclick={() => (form.parts = form.parts.filter((_, j) => j !== i))}
						>
							Remove
						</button>
					{/if}
				</div>
			{/each}
			<div class="mt-2 flex items-center gap-4">
				{#if form.parts.length < MOST_PARTS}
					<button
						type="button"
						class="link-action text-sm"
						onclick={() => (form.parts = [...form.parts, { name: '', rate: '' }])}
					>
						+ Add part
					</button>
				{/if}
				<span class="ml-auto text-sm font-semibold tabular-nums">Total {percent(total)}</span>
			</div>
		</fieldset>

		<div class="sm:col-span-2">
			<p class="field-label">Where it applies</p>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Suggests this rate for orders shipped there. Leave it all empty for a rate you pick by hand,
				such as a craft fair's.
			</p>
		</div>
		<div class="block">
			<span class="field-label">Country</span>
			{@render countryPicker(form.country, (code) => (form.country = code))}
		</div>
		<label class="block">
			<span class="field-label">Region</span>
			<input
				bind:value={form.region}
				placeholder="State or province, such as TX"
				class="field mt-1 w-full"
			/>
		</label>
		<label class="block sm:col-span-2">
			<span class="field-label">Postcode beginnings</span>
			<input
				bind:value={form.postal}
				placeholder="787, 78701, BS1 (with commas between)"
				class="field mt-1 w-full"
			/>
		</label>

		<div class="grid gap-2 sm:col-span-2">
			<label class="inline-flex items-center gap-2 text-sm font-medium">
				<input
					type="checkbox"
					bind:checked={form.prices_include}
					class="size-4 rounded accent-accent-600"
				/>
				Prices include this tax
			</label>
			<label class="inline-flex items-center gap-2 text-sm font-medium">
				<input
					type="checkbox"
					bind:checked={form.shipping_taxed}
					class="size-4 rounded accent-accent-600"
				/>
				Tax on shipping
			</label>
			<label class="inline-flex items-center gap-2 text-sm font-medium">
				<input
					type="checkbox"
					bind:checked={form.round_each}
					class="size-4 rounded accent-accent-600"
				/>
				Each part rounded on its own (as GST and QST are)
			</label>
			<label class="inline-flex items-center gap-2 text-sm font-medium">
				<input
					type="checkbox"
					bind:checked={form.is_home}
					class="size-4 rounded accent-accent-600"
				/>
				The rate for orders picked up from you
			</label>
			{#if editing !== 'new'}
				<label class="inline-flex items-center gap-2 text-sm font-medium">
					<input
						type="checkbox"
						bind:checked={form.checkedToday}
						class="size-4 rounded accent-accent-600"
					/>
					I checked this rate today
				</label>
			{/if}
		</div>
		<div class="flex gap-2 sm:col-span-2">
			<button type="submit" class="btn-primary" disabled={busy}>
				{editing === 'new' ? 'Add rate' : 'Save'}
			</button>
			<button type="button" class="btn-outline" onclick={() => (editing = null)}>Cancel</button>
		</div>
	</form>
{/snippet}

{#snippet row(r: TaxRate)}
	<div class="flex flex-wrap items-center gap-x-3 gap-y-1">
		<span class="font-medium">{r.name}</span>
		<span class="font-mono text-sm tabular-nums">{percent(r.total)}</span>
		<span class="text-xs text-slate-500 dark:text-slate-400">{r.label}</span>
		{#if r.is_home}
			<span
				class="rounded-full bg-emerald-100 px-2 py-0.5 text-xs font-semibold text-emerald-800 dark:bg-emerald-950 dark:text-emerald-200"
			>
				Pickup
			</span>
		{/if}
		<span class="ml-auto flex gap-3">
			{#if r.archived_at}
				<button type="button" class="link-action text-sm" onclick={() => archive(r, false)}>
					Unarchive
				</button>
			{:else}
				<button type="button" class="link-action text-sm" onclick={() => start(r)}>Edit</button>
				<button type="button" class="link-action text-sm" onclick={() => archive(r, true)}>
					Archive
				</button>
				{#if deleting === r.id}
					<ConfirmInline
						message="Delete {r.name}?"
						confirm="Delete"
						{busy}
						onconfirm={() => remove(r.id)}
						oncancel={() => (deleting = null)}
					/>
				{:else}
					<button
						type="button"
						class="text-sm font-medium text-red-700 hover:underline dark:text-red-400"
						onclick={() => (deleting = r.id)}
					>
						Delete
					</button>
				{/if}
			{/if}
		</span>
	</div>
	{#if r.parts.length > 1}
		<p class="text-xs text-slate-600 dark:text-slate-300">
			{r.parts.map((p) => `${p.name} ${percent(p.rate)}`).join(' + ')}
		</p>
	{/if}
	<p class="text-xs text-slate-600 dark:text-slate-300">{area(r)}</p>
	<p class="text-xs text-slate-500 dark:text-slate-400">{details(r)}</p>
{/snippet}

<h2 class="mb-1 font-semibold">Tax</h2>
<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
	Rollcall adds up tax with the rates and choices you enter. It doesn't know if they're right for
	you, and it isn't tax advice. Check them with your tax authority or an accountant before you
	charge or file.
</p>

{#if saved === null}
	{#if !error}<p class="text-sm text-slate-500 dark:text-slate-400">Loading…</p>{/if}
{:else}
	<form onsubmit={saveSettings} class="grid gap-3 sm:grid-cols-2">
		<label class="inline-flex items-center gap-2 text-sm font-medium sm:col-span-2">
			<input
				type="checkbox"
				bind:checked={settings.enabled}
				disabled={saved === null}
				class="size-4 rounded accent-accent-600"
			/>
			Work out tax from saved rates
		</label>
		{#if !settings.enabled}
			<p class="text-xs text-slate-500 dark:text-slate-400 sm:col-span-2">
				Off, each order has the one Tax amount you type on it. Leave it off if you aren't registered
				to collect tax.
			</p>
		{:else}
			<div class="block">
				<span class="field-label">Where you're registered to collect tax</span>
				{@render countryPicker(settings.country, (code) => (settings.country = code))}
			</div>
			<span class="hidden sm:block"></span>
			<label class="block">
				<span class="field-label">Tax ID is called</span>
				<input
					bind:value={settings.tax_id_label}
					list="tax-id-labels"
					placeholder="VAT number, GST number, seller's permit…"
					class="field mt-1 w-full"
				/>
				<datalist id="tax-id-labels">
					{#each ['VAT number', 'GST number', 'HST number', 'ABN', "Seller's permit", 'Tax ID'] as n (n)}
						<option value={n}></option>
					{/each}
				</datalist>
			</label>
			<label class="block">
				<span class="field-label">Tax ID</span>
				<input bind:value={settings.tax_id} class="field mt-1 w-full" />
			</label>
		{/if}
		<div class="flex items-center gap-3 sm:col-span-2">
			<button type="submit" class="btn-primary" disabled={savingSettings || saved === null}>
				Save tax settings
			</button>
			{#if note}<span class="text-sm text-slate-500 dark:text-slate-400" role="status">
					{note}
				</span>{/if}
		</div>
	</form>
{/if}

{#if saved?.enabled}
	<h3 class="mt-6 mb-1 font-semibold">Tax rates</h3>
	<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
		The rates you charge, as your tax authority gives them. An order keeps its own copy of the rate
		it used, so changing one here changes no order. One an order has used is archived, not deleted.
	</p>
	{#if current.length}
		<ul
			aria-label="Tax rates"
			class="mb-3 divide-y divide-slate-100 rounded-lg ring-1 ring-slate-200 dark:divide-line-soft dark:ring-line-strong"
		>
			{#each current as r (r.id)}
				<li class="px-3 py-2 text-sm">
					{#if editing === r.id}
						{@render editor()}
					{:else}
						{@render row(r)}
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
	{#if editing === 'new'}
		<div class="mb-3 rounded-lg p-3 ring-1 ring-slate-200 dark:ring-line-strong">
			{@render editor()}
		</div>
	{:else}
		<button type="button" class="btn-add" onclick={() => start(null)}>+ Add tax rate</button>
	{/if}
	{#if archived.length}
		<details class="mt-4">
			<summary class="cursor-pointer text-sm font-medium">Archived ({archived.length})</summary>
			<ul
				aria-label="Archived tax rates"
				class="mt-2 divide-y divide-slate-100 rounded-lg ring-1 ring-slate-200 dark:divide-line-soft dark:ring-line-strong"
			>
				{#each archived as r (r.id)}
					<li class="px-3 py-2 text-sm">{@render row(r)}</li>
				{/each}
			</ul>
		</details>
	{/if}
{/if}
{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
