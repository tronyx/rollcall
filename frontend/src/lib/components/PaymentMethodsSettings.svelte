<script lang="ts">
	// The ways this account takes payment, listed on its invoices and
	// quotes, with any surcharge for paying that way.
	import { changed as differs, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewPaymentMethod, PaymentMethod } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { payLink } from '#lib/util/invoicePdf.ts';
	import { feeText, surchargeText } from '#lib/util/orders.ts';
	import { money } from '#lib/util/format.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let { currency = 'USD' }: { currency?: string } = $props();

	let methods = $state<PaymentMethod[] | null>(null);
	/** The one being changed, or 'new'. */
	let editing = $state<string | null>(null);
	let form = $state<NewPaymentMethod>(blank());
	let busy = $state(false);
	let error = $state<string | null>(null);
	let deleting = $state<string | null>(null);

	/** The link as an invoice for 25 has it, while it has an amount in it. */
	const example = $derived(
		/\{(amount|currency)\}/.test(form.link ?? '')
			? payLink(
					{
						link: form.link?.trim() ?? null,
						surcharge_pct: Number(form.surcharge_pct) || 0,
						surcharge_flat: Number(form.surcharge_flat) || 0
					},
					25,
					currency
				)
			: null
	);

	function blank(): NewPaymentMethod {
		return {
			name: '',
			details: '',
			link: '',
			surcharge_pct: 0,
			surcharge_flat: 0,
			fee_pct: 0,
			fee_flat: 0,
			recommended: false,
			on_invoices: true
		};
	}

	onMount(async () => {
		try {
			methods = await api.paymentMethods();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the payment methods.';
			methods = [];
		}
	});

	// The form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => editing !== null && differs(form, opened), 'the payment method');

	function start(m: PaymentMethod | null) {
		editing = m?.id ?? 'new';
		error = null;
		form = m
			? {
					name: m.name,
					details: m.details ?? '',
					link: m.link ?? '',
					surcharge_pct: m.surcharge_pct,
					surcharge_flat: m.surcharge_flat,
					fee_pct: m.fee_pct,
					fee_flat: m.fee_flat,
					recommended: m.recommended,
					on_invoices: m.on_invoices
				}
			: blank();
		opened = $state.snapshot(form);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		const body: NewPaymentMethod = {
			...form,
			details: form.details?.trim() || null,
			// Empty takes a saved link off.
			link: form.link?.trim() ?? '',
			surcharge_pct: Number(form.surcharge_pct) || 0,
			surcharge_flat: Number(form.surcharge_flat) || 0,
			fee_pct: Number(form.fee_pct) || 0,
			fee_flat: Number(form.fee_flat) || 0
		};
		try {
			if (editing === 'new') {
				const added = await api.addPaymentMethod(body);
				methods = [...(methods ?? []), added];
			} else if (editing) {
				const changed = await api.updatePaymentMethod(editing, body);
				methods = (methods ?? []).map((m) => (m.id === changed.id ? changed : m));
			}
			editing = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the payment method.';
		} finally {
			busy = false;
		}
	}

	async function remove(id: string) {
		busy = true;
		try {
			await api.deletePaymentMethod(id);
			methods = (methods ?? []).filter((m) => m.id !== id);
			deleting = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the payment method.';
		} finally {
			busy = false;
		}
	}
</script>

{#snippet editor()}
	<form onsubmit={save} class="grid gap-3 sm:grid-cols-2">
		<label class="block">
			<span class="field-label">Name *</span>
			<input
				bind:value={form.name}
				required
				list="payment-method-names"
				placeholder="Cash, Venmo, Card…"
				class="field mt-1 w-full"
			/>
			<datalist id="payment-method-names">
				{#each ['Cash', 'Check', 'Venmo', 'PayPal', 'Zelle', 'Cash App', 'Card', 'Bank transfer'] as n (n)}
					<option value={n}></option>
				{/each}
			</datalist>
		</label>
		<label class="block">
			<span class="field-label">Details</span>
			<input
				bind:value={form.details}
				placeholder="@yourname, an email, who to make checks out to…"
				class="field mt-1 w-full"
			/>
		</label>
		<div class="block sm:col-span-2">
			<span class="flex items-center gap-1">
				<label for="{uid}-payments-link" class="field-label">Payment link</label>
				<Help id="payments.link" label="Payment link" />
			</span>
			<input
				id="{uid}-payments-link"
				type="text"
				inputmode="url"
				autocomplete="off"
				spellcheck="false"
				maxlength="500"
				bind:value={form.link}
				placeholder={'https://paypal.me/yourname/{amount}{currency}'}
				aria-describedby={example ? `${uid}-payments-example` : undefined}
				class="field mt-1 w-full"
			/>
			{#if example}
				<p
					id="{uid}-payments-example"
					class="mt-1 text-xs break-all text-slate-600 dark:text-slate-300"
				>
					For {money(25, currency)}: {example}
				</p>
			{/if}
		</div>
		<div class="block">
			<span class="flex items-center gap-1">
				<label for="{uid}-payments-surcharge" class="field-label">Surcharge (%)</label>
				<Help id="payments.surcharge" label="Surcharge" />
			</span>
			<input
				id="{uid}-payments-surcharge"
				type="number"
				min="0"
				max="100"
				step="0.01"
				bind:value={form.surcharge_pct}
				class="field mt-1 w-full"
			/>
		</div>
		<label class="block">
			<span class="field-label">Plus a fixed surcharge ({currency})</span>
			<input
				type="number"
				min="0"
				step="0.01"
				bind:value={form.surcharge_flat}
				class="field mt-1 w-full"
			/>
		</label>
		<div class="block">
			<span class="flex items-center gap-1">
				<label for="{uid}-payments-fee" class="field-label">Fee you pay (%)</label>
				<Help id="payments.fee" label="Fee you pay" />
			</span>
			<input
				id="{uid}-payments-fee"
				type="number"
				min="0"
				max="100"
				step="0.01"
				bind:value={form.fee_pct}
				class="field mt-1 w-full"
			/>
		</div>
		<label class="block">
			<span class="field-label">Plus a fixed fee ({currency})</span>
			<input
				type="number"
				min="0"
				step="0.01"
				bind:value={form.fee_flat}
				class="field mt-1 w-full"
			/>
		</label>
		<div class="flex flex-wrap gap-x-6 gap-y-2 sm:col-span-2">
			<label class="inline-flex items-center gap-2 text-sm font-medium">
				<input
					type="checkbox"
					bind:checked={form.recommended}
					class="size-4 rounded accent-accent-600"
				/>
				Recommended
			</label>
			<label class="inline-flex items-center gap-2 text-sm font-medium">
				<input
					type="checkbox"
					bind:checked={form.on_invoices}
					class="size-4 rounded accent-accent-600"
				/>
				Show on invoices and quotes
			</label>
		</div>
		<div class="flex gap-2 sm:col-span-2">
			<button type="submit" class="btn-primary" disabled={busy}>
				{editing === 'new' ? 'Add method' : 'Save'}
			</button>
			<button type="button" class="btn-outline" onclick={() => (editing = null)}>Cancel</button>
		</div>
	</form>
{/snippet}

<h2 class="mb-1 font-semibold">Payment methods</h2>
<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
	How customers can pay you. The ones shown on invoices are listed at the bottom of each invoice and
	quote, recommended ones first, with what any surcharge adds to the balance.
</p>
{#if methods?.length}
	<ul
		class="mb-3 divide-y divide-slate-100 rounded-lg ring-1 ring-slate-200 dark:divide-line-soft dark:ring-line-strong"
	>
		{#each methods as m (m.id)}
			<li class="px-3 py-2 text-sm">
				{#if editing === m.id}
					{@render editor()}
				{:else}
					<div class="flex flex-wrap items-center gap-x-3 gap-y-1">
						<span class="font-medium">{m.name}</span>
						{#if m.recommended}
							<span
								class="rounded-full bg-emerald-100 px-2 py-0.5 text-xs font-semibold text-emerald-800 dark:bg-emerald-950 dark:text-emerald-200"
							>
								Recommended
							</span>
						{/if}
						{#if !m.on_invoices}
							<span class="text-xs text-slate-500 dark:text-slate-400">Not on invoices</span>
						{/if}
						<span class="ml-auto flex gap-3">
							<button type="button" class="link-action text-sm" onclick={() => start(m)}>
								Edit
							</button>
							{#if deleting === m.id}
								<ConfirmInline
									message="Delete {m.name}?"
									confirm="Delete"
									{busy}
									onconfirm={() => remove(m.id)}
									oncancel={() => (deleting = null)}
								/>
							{:else}
								<button
									type="button"
									class="text-sm font-medium text-red-700 hover:underline dark:text-red-400"
									onclick={() => (deleting = m.id)}
								>
									Delete
								</button>
							{/if}
						</span>
					</div>
					{#if m.link}
						<p class="text-xs break-all text-slate-600 dark:text-slate-300">{m.link}</p>
					{/if}
					{#if m.details || surchargeText(m, currency) || feeText(m, currency)}
						<p class="text-xs text-slate-600 dark:text-slate-300">
							{[
								m.details,
								surchargeText(m, currency),
								feeText(m, currency) && `${feeText(m, currency)} you pay`
							]
								.filter(Boolean)
								.join(' · ')}
						</p>
					{/if}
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
	<button type="button" class="btn-add" onclick={() => start(null)}>+ Add payment method</button>
{/if}
{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
