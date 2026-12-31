<script lang="ts">
	// The parts of one address, for a form that holds them: the address
	// pop-up, and a new customer's first address.
	import type { NewAddress } from '#lib/api/types.ts';
	import Combobox from '#lib/components/Combobox.svelte';
	import {
		addressParts,
		countries,
		countryName,
		searchCountries,
		type Country
	} from '#lib/util/countries.ts';

	let {
		form = $bindable(),
		recipient = ''
	}: {
		form: NewAddress;
		/** Who it goes to when Send to is left empty: the customer. */
		recipient?: string;
	} = $props();

	const uid = $props.id();
	const all = countries();
	// What the region and postal code are called where it is.
	const parts = $derived(addressParts(form.country_code));
	// One typed before codes keeps its text until a country is picked.
	const shown = $derived(
		form.country_code ? countryName(form.country_code) : form.country || 'No country'
	);
	function pick(code: string | null) {
		form.country_code = code ?? '';
		form.country = code ? countryName(code) : '';
	}
</script>

<label class="col-span-6 block sm:col-span-2">
	<span class="field-label">Name it *</span>
	<input
		bind:value={form.label}
		required
		placeholder="Home, Work…"
		list="{uid}-labels"
		class="field mt-1 w-full"
	/>
	<datalist id="{uid}-labels">
		<option value="Home"></option>
		<option value="Work"></option>
		<option value="Shop"></option>
	</datalist>
</label>
<label class="col-span-6 block sm:col-span-4">
	<span class="field-label">Send to</span>
	<input bind:value={form.recipient} placeholder={recipient} class="field mt-1 w-full" />
</label>
<label class="col-span-6 block">
	<span class="field-label">Street address *</span>
	<input bind:value={form.line1} required autocomplete="address-line1" class="field mt-1 w-full" />
</label>
<label class="col-span-6 block">
	<span class="field-label">Apartment, suite, unit</span>
	<input bind:value={form.line2} autocomplete="address-line2" class="field mt-1 w-full" />
</label>
<label class="col-span-6 block sm:col-span-3">
	<span class="field-label">City</span>
	<input bind:value={form.city} autocomplete="address-level2" class="field mt-1 w-full" />
</label>
<label class="col-span-2 block sm:col-span-1">
	<span class="field-label">{parts.region}</span>
	<input bind:value={form.region} autocomplete="address-level1" class="field mt-1 w-full" />
</label>
<label class="col-span-4 block sm:col-span-2">
	<span class="field-label">{parts.postal}</span>
	<input bind:value={form.postal_code} autocomplete="postal-code" class="field mt-1 w-full" />
</label>
<div class="col-span-6 sm:col-span-3">
	<span class="field-label">Country</span>
	<Combobox
		items={all}
		id={(c) => c.code}
		search={searchCountries}
		value={form.country_code || null}
		onpick={pick}
		label="Country"
		{shown}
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
</div>
