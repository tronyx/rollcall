<script lang="ts">
	// The deposit an order asks for: a percent of it, or an amount.
	import type { NewOrder } from '#lib/api/types.ts';
	import Help from '#lib/components/Help.svelte';
	import { typedNumber } from '#lib/util/orders.ts';

	let {
		deposit = $bindable(),
		currency
	}: {
		deposit: NewOrder['deposit'];
		currency: string;
	} = $props();

	const uid = $props.id();
	type Kind = 'pct' | 'fixed';
	const same = (a: NewOrder['deposit'], b: NewOrder['deposit']) =>
		(a?.pct ?? null) === (b?.pct ?? null) && (a?.fixed ?? null) === (b?.fixed ?? null);

	// The field keeps its own text, so a half-typed "12." isn't wiped, and
	// follows the order's deposit when that changes from outside, as a save
	// or another order does.
	let kind = $state<Kind>('pct');
	let typed = $state<number | string | null>('');
	let sent: NewOrder['deposit'] = null;
	$effect.pre(() => {
		if (same(deposit, sent)) return;
		sent = deposit;
		if (deposit) kind = deposit.fixed != null ? 'fixed' : 'pct';
		typed = deposit?.pct ?? deposit?.fixed ?? '';
	});

	function send() {
		const n = typedNumber(typed);
		sent = n ? { [kind]: n } : null;
		deposit = sent;
	}
</script>

<div class="flex flex-wrap items-end gap-3">
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-deposit" class="field-label">Deposit</label>
			<Help id="order.deposit" label="Deposit" />
		</span>
		<input
			id="{uid}-deposit"
			type="number"
			min="0"
			max={kind === 'pct' ? 100 : undefined}
			step="0.01"
			placeholder="None"
			bind:value={typed}
			oninput={send}
			class="field mt-1 block w-28"
		/>
	</div>
	<select bind:value={kind} onchange={send} aria-label="Deposit is" class="field w-44">
		<option value="pct">% of the order</option>
		<option value="fixed">{currency.toUpperCase()}</option>
	</select>
</div>
