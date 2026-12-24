<script lang="ts">
	// Settings › General: the low-stock threshold, currency, power rate,
	// humidity limit, the quick deduct amounts, sharing filaments and when
	// spools not checked are flagged.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { AppSettings } from '#lib/api/types.ts';
	import { applyPrefs } from '#lib/state/prefs.svelte.ts';
	import { AMAZONS, amazonDomain, setAmazonDomain } from '#lib/util/findIt.ts';
	import { untrack } from 'svelte';
	import Help from './Help.svelte';
	import { STOCKTAKE_MONTHS } from '#lib/util/stocktake.ts';
	const uid = $props.id();

	let { settings = $bindable() }: { settings: AppSettings } = $props();

	// Which Amazon "Find it" searches: kept in this browser.
	let amazon = $state(amazonDomain());

	// The fields this form saves, as last loaded or saved.
	const fields = (s: AppSettings) => ({
		low_stock_threshold_g: s.low_stock_threshold_g,
		default_currency: s.default_currency,
		electricity_rate: s.electricity_rate,
		humidity_alert_pct: s.humidity_alert_pct,
		quick_deduct_1_g: s.quick_deduct_1_g,
		quick_deduct_2_g: s.quick_deduct_2_g,
		share_filaments: s.share_filaments ?? true,
		stocktake_flag_months: s.stocktake_flag_months
	});
	let base: unknown = null;
	$effect.pre(() => {
		const s = settings;
		base = untrack(() => $state.snapshot(fields(s)));
	});
	unsaved(() => changed(fields(settings), base), 'the general settings');

	let saving = $state(false);
	let saved = $state(false);
	let error = $state<string | null>(null);

	async function saveGeneral(e: SubmitEvent) {
		e.preventDefault();
		saving = true;
		saved = false;
		error = null;
		try {
			settings = await api.updateSettings({
				low_stock_threshold_g: Number(settings.low_stock_threshold_g) || 0,
				default_currency: settings.default_currency,
				// An empty field leaves power out of print costs.
				electricity_rate:
					settings.electricity_rate === null || String(settings.electricity_rate).trim() === ''
						? null
						: Number(settings.electricity_rate),
				// An empty field tells about no humidity.
				humidity_alert_pct:
					settings.humidity_alert_pct === null || String(settings.humidity_alert_pct).trim() === ''
						? null
						: Number(settings.humidity_alert_pct),
				quick_deduct_1_g: Number(settings.quick_deduct_1_g) || null,
				quick_deduct_2_g: Number(settings.quick_deduct_2_g) || null,
				share_filaments: settings.share_filaments ?? true,
				stocktake_flag_months: settings.stocktake_flag_months
			});
			applyPrefs(settings);
			saved = true;
		} catch (err) {
			error =
				err instanceof ApiError && err.status === 422
					? 'Use a threshold of 0 or more, a three-letter currency code such as USD, an electricity rate of 0 or more, and a humidity limit from 0 to 100.'
					: err instanceof ApiError
						? err.message
						: 'Could not save.';
		} finally {
			saving = false;
		}
	}
</script>

<h2 class="mb-2 font-semibold">General</h2>
<form onsubmit={saveGeneral} class="flex flex-wrap items-end gap-3">
	<div class="w-48">
		<span class="flex items-center gap-1">
			<label for="{uid}-general-lowStock" class="field-label">Low-stock alert below (g)</label>
			<Help id="general.lowStock" label="Low-stock alert" />
		</span>
		<input
			id="{uid}-general-lowStock"
			type="number"
			inputmode="numeric"
			min="0"
			step="1"
			bind:value={settings.low_stock_threshold_g}
			class="field mt-1 w-full"
		/>
	</div>
	<div class="w-32">
		<span class="flex items-center gap-1">
			<label for="{uid}-general-currency" class="field-label">Default currency</label>
			<Help id="general.currency" label="Default currency" />
		</span>
		<input
			id="{uid}-general-currency"
			type="text"
			maxlength="3"
			bind:value={settings.default_currency}
			class="field mt-1 w-full uppercase"
		/>
	</div>
	<div class="w-40">
		<span class="flex items-center gap-1">
			<label for="{uid}-general-electricity" class="field-label">Electricity per kWh</label>
			<Help id="general.electricity" label="Electricity per kWh" />
		</span>
		<input
			id="{uid}-general-electricity"
			type="number"
			inputmode="decimal"
			min="0"
			step="0.00001"
			placeholder="0.15"
			bind:value={settings.electricity_rate}
			class="field mt-1 w-full"
		/>
	</div>
	<div class="w-48">
		<span class="flex items-center gap-1">
			<label for="{uid}-general-humidity" class="field-label">Humidity alert above (%)</label>
			<Help id="general.humidity" label="Humidity alert" />
		</span>
		<input
			id="{uid}-general-humidity"
			type="number"
			inputmode="decimal"
			min="0"
			max="100"
			step="1"
			placeholder="Off"
			bind:value={settings.humidity_alert_pct}
			class="field mt-1 w-full"
		/>
	</div>
	<fieldset aria-labelledby="{uid}-general-quickDeduct" class="flex items-end gap-2">
		<legend class="field-label">
			<span class="inline-flex items-center gap-1">
				<span id="{uid}-general-quickDeduct">Quick deduct buttons (g)</span>
				<Help id="general.quickDeduct" label="Quick deduct buttons" />
			</span>
		</legend>
		<input
			type="number"
			inputmode="decimal"
			min="0.1"
			max="5000"
			step="0.1"
			required
			aria-label="First quick deduct amount, in grams"
			bind:value={settings.quick_deduct_1_g}
			class="field mt-1 w-full w-24"
		/>
		<input
			type="number"
			inputmode="decimal"
			min="0.1"
			max="5000"
			step="0.1"
			required
			aria-label="Second quick deduct amount, in grams"
			bind:value={settings.quick_deduct_2_g}
			class="field mt-1 w-full w-24"
		/>
	</fieldset>
	<label class="flex w-full items-start gap-2 text-sm">
		<input
			type="checkbox"
			class="mt-0.5 size-4 accent-accent-600"
			checked={settings.share_filaments ?? true}
			onchange={(e) => (settings.share_filaments = e.currentTarget.checked)}
		/>
		<span>
			Offer to share filaments
			<span class="block text-xs text-slate-500 dark:text-slate-400">
				A filament's page offers to send it, or a fix to it, to the Rollcall Filament Database on
				GitHub.
			</span>
		</span>
	</label>
	<label class="block w-full">
		<span class="field-label">Flag spools not checked</span>
		<select
			class="field mt-1 w-56"
			value={String(settings.stocktake_flag_months ?? 'never')}
			onchange={(e) => {
				const v = e.currentTarget.value;
				settings.stocktake_flag_months = v === 'never' ? null : Number(v);
			}}
		>
			{#each STOCKTAKE_MONTHS as m (m.label)}
				<option value={String(m.value ?? 'never')}>{m.label}</option>
			{/each}
		</select>
		<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
			A spool not seen in a stocktake or weighed for this long shows "Not checked since". The Spools
			page can list them.
		</span>
	</label>
	<button type="submit" disabled={saving} class="btn-primary">
		{saving ? 'Saving…' : 'Save'}
	</button>
	{#if saved}<span class="py-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
			Saved.
		</span>{/if}
</form>
<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
	The currency is used for new spools that don't name one, and for electricity. With a rate per kWh
	and each printer's watts (on the Printers page), prints show what they cost in power. With a
	humidity limit, a spool or place whose reading goes over it is told through your notifications;
	leave it empty for none. The quick deduct buttons are the two amounts on every spool, such as −10g
	and −50g: set them to what your prints usually take. They are yours alone.
</p>
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">
		{error}
	</p>{/if}

<label class="mt-4 block w-72">
	<span class="field-label">Amazon store for Find it</span>
	<select class="field mt-1 w-full" bind:value={amazon} onchange={() => setAmazonDomain(amazon)}>
		{#each AMAZONS as [domain, country] (domain)}
			<option value={domain}>{country} ({domain})</option>
		{/each}
	</select>
	<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
		Where <strong>Find it</strong> on a spool searches Amazon. Kept in this browser; saved as soon as
		you pick it.
	</span>
</label>
