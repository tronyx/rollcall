<script lang="ts">
	// The parts of one address, for a form that holds them: the address
	// pop-up, and a new customer's first address.
	import type { NewAddress } from '#lib/api/types.ts';

	let {
		form = $bindable(),
		recipient = ''
	}: {
		form: NewAddress;
		/** Who it goes to when Send to is left empty: the customer. */
		recipient?: string;
	} = $props();

	const uid = $props.id();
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
	<span class="field-label">State</span>
	<input bind:value={form.region} autocomplete="address-level1" class="field mt-1 w-full" />
</label>
<label class="col-span-4 block sm:col-span-2">
	<span class="field-label">ZIP or postal code</span>
	<input bind:value={form.postal_code} autocomplete="postal-code" class="field mt-1 w-full" />
</label>
<label class="col-span-6 block sm:col-span-3">
	<span class="field-label">Country</span>
	<input bind:value={form.country} autocomplete="country-name" class="field mt-1 w-full" />
</label>
