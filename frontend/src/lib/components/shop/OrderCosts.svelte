<script lang="ts">
	// What an order cost besides its prints and payment fees: postage,
	// packaging and the like, and the seller's time. Saved on its own, apart
	// from the order's form, and never on an invoice.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order } from '#lib/api/types.ts';
	import { money } from '#lib/util/format.ts';
	import { typedNumber } from '#lib/util/orders.ts';

	let { order, write, onchanged }: { order: Order; write: boolean; onchanged: (o: Order) => void } =
		$props();

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
	const MOST = 20;
	type Typed = number | string | null;
	let editing = $state(false);
	let lines = $state<{ label: string; amount: Typed }[]>([]);
	let postage = $state<Typed>('');
	let minutes = $state<Typed>('');
	let rate = $state<Typed>('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	const costs = $derived(order.costs ?? []);
	const any = $derived(costs.length > 0 || order.postage != null || order.labor_minutes != null);

	const form = () => ({ lines: $state.snapshot(lines), postage, minutes, rate });
	let opened: unknown = null;
	unsaved(() => editing && changed(form(), opened), "the order's costs");

	function start() {
		lines = costs.map((c) => ({ ...c }));
		postage = order.postage ?? '';
		minutes = order.labor_minutes ?? '';
		rate = order.labor_rate ?? '';
		error = null;
		opened = form();
		editing = true;
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			onchanged(
				await api.setOrderCosts(order.id, {
					costs: lines
						.filter((l) => l.label.trim() || typedNumber(l.amount) !== null)
						.map((l) => ({ label: l.label.trim(), amount: typedNumber(l.amount) ?? 0 })),
					postage: typedNumber(postage),
					labor_minutes: typedNumber(minutes),
					labor_rate: typedNumber(rate)
				})
			);
			editing = false;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the costs.';
		} finally {
			busy = false;
		}
	}
</script>

{#if write || any}
	<section class="card" aria-label="Costs">
		<h2 class="mb-1 font-semibold">Costs</h2>
		<p class="mb-2 {hint}">Only for you: never on an invoice.</p>
		{#if editing}
			<form onsubmit={save} class="grid gap-2">
				<label class="block">
					<span class="field-label">Postage you paid</span>
					<input type="number" min="0" step="0.01" bind:value={postage} class="field mt-1 w-full" />
				</label>
				{#each lines as l, i (l)}
					<div class="flex items-end gap-2">
						<label class="block min-w-0 flex-1">
							<span class="field-label">Cost {i + 1}</span>
							<input
								bind:value={l.label}
								required={typedNumber(l.amount) !== null}
								maxlength="100"
								placeholder="Box, ribbon…"
								class="field mt-1 w-full"
							/>
						</label>
						<label class="block w-24">
							<span class="field-label">Amount</span>
							<input
								type="number"
								min="0"
								step="0.01"
								bind:value={l.amount}
								aria-label="Amount of cost {i + 1}"
								class="field mt-1 w-full"
							/>
						</label>
						<button
							type="button"
							class="pb-2 text-xs font-medium text-red-700 hover:underline dark:text-red-400"
							aria-label="Remove cost {i + 1}"
							onclick={() => lines.splice(i, 1)}
						>
							Remove
						</button>
					</div>
				{/each}
				{#if lines.length < MOST}
					<div>
						<button
							type="button"
							class="btn-add"
							onclick={() => lines.push({ label: '', amount: '' })}
						>
							+ Add cost
						</button>
					</div>
				{/if}
				<div class="grid grid-cols-2 gap-2">
					<label class="block">
						<span class="field-label">Your time (minutes)</span>
						<input type="number" min="0" step="1" bind:value={minutes} class="field mt-1 w-full" />
					</label>
					<label class="block">
						<span class="field-label">Per hour</span>
						<input
							type="number"
							min="0"
							step="0.01"
							bind:value={rate}
							placeholder="Your usual"
							class="field mt-1 w-full"
						/>
					</label>
				</div>
				<div class="flex gap-2">
					<button type="submit" class="btn-primary" disabled={busy}>Save costs</button>
					<button type="button" class="btn-outline" onclick={() => (editing = false)}>
						Cancel
					</button>
				</div>
			</form>
		{:else}
			{#if any}
				<dl class="space-y-1 text-sm">
					{#if order.postage != null}
						<div class="flex justify-between gap-2">
							<dt>Postage</dt>
							<dd class="tabular-nums">{money(order.postage, order.currency)}</dd>
						</div>
					{/if}
					{#each costs as c, i (i)}
						<div class="flex justify-between gap-2">
							<dt class="min-w-0 break-words">{c.label}</dt>
							<dd class="tabular-nums">{money(c.amount, order.currency)}</dd>
						</div>
					{/each}
					{#if order.labor_minutes != null}
						<div class="flex justify-between gap-2">
							<dt>
								Your time
								<span class={hint}>
									({order.labor_minutes} min{order.labor_rate != null
										? ` at ${money(order.labor_rate, order.currency)} an hour`
										: ''})
								</span>
							</dt>
							<dd class="tabular-nums">
								{order.labor_rate != null ? money(order.labor_cost, order.currency) : 'No rate set'}
							</dd>
						</div>
					{/if}
				</dl>
				{#if order.costs_from_products && (costs.length || order.labor_minutes != null)}
					<p class="mt-2 {hint}">
						Packaging and time come from the products, and follow the items until you change them
						here.
					</p>
				{/if}
			{/if}
			{#if write}
				<button type="button" class="btn-add {any ? 'mt-3' : ''}" onclick={start}>
					{any ? 'Change costs' : '+ Add costs'}
				</button>
			{/if}
		{/if}
		{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
	</section>
{/if}
