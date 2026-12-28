<script lang="ts">
	// Whether a customer pays tax: an exemption with its certificate, or a
	// business elsewhere that accounts for the VAT itself; and their tax ID.
	import type { CustomerTax } from '#lib/api/types.ts';
	import { EXEMPT_REASONS } from '#lib/util/customers.ts';

	let { tax = $bindable() }: { tax: CustomerTax } = $props();
	const uid = $props.id();
	const hint = 'mt-1 block text-xs text-slate-500 dark:text-slate-400';
</script>

<fieldset class="grid gap-3 sm:col-span-2 sm:grid-cols-2">
	<legend class="field-label mb-1">Tax</legend>
	<div class="block">
		<label for="{uid}-status" class="field-label">Pays tax</label>
		<select id="{uid}-status" bind:value={tax.status} class="field mt-1 w-full">
			<option value="taxable">Yes</option>
			<option value="exempt">No, tax exempt</option>
			<option value="reverse_charge">No, reverse charge (a business that pays the VAT)</option>
		</select>
	</div>
	<label class="block">
		<span class="field-label">Tax ID{tax.status === 'reverse_charge' ? ' *' : ''}</span>
		<input
			bind:value={tax.tax_id}
			required={tax.status === 'reverse_charge'}
			aria-describedby="{uid}-id-hint"
			class="field mt-1 w-full"
		/>
		<span id="{uid}-id-hint" class={hint}>Their EIN, VAT or GST number.</span>
	</label>
	{#if tax.status === 'exempt'}
		<div class="block">
			<label for="{uid}-why" class="field-label">Why they're exempt *</label>
			<select id="{uid}-why" bind:value={tax.exempt_reason} required class="field mt-1 w-full">
				<option value={null} disabled>Choose…</option>
				{#each EXEMPT_REASONS as r (r.value)}
					<option value={r.value}>{r.label}</option>
				{/each}
			</select>
		</div>
		<label class="block">
			<span class="field-label">Certificate number</span>
			<input bind:value={tax.exempt_certificate} class="field mt-1 w-full" />
		</label>
		<label class="block">
			<span class="field-label">State or region</span>
			<input
				bind:value={tax.exempt_region}
				placeholder="TX"
				aria-describedby="{uid}-region-hint"
				class="field mt-1 w-full"
			/>
			<span id="{uid}-region-hint" class={hint}>Where it counts. Left empty, anywhere.</span>
		</label>
		<label class="block">
			<span class="field-label">Last day it counts</span>
			<input type="date" bind:value={tax.exempt_until} class="field mt-1 w-full" />
		</label>
	{/if}
</fieldset>
