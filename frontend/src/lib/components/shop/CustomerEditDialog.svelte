<script lang="ts">
	// Adds a customer with their first address in one save, or changes one
	// and their addresses, in a pop-up. Used by the Customers list and a
	// customer's own page. It asks before closing over changes not saved.
	import { changed, question, unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import { blankTax, cleanTax, customerName, splitTags } from '#lib/util/customers.ts';
	import CustomerTaxFields from '#lib/components/shop/CustomerTaxFields.svelte';
	import type {
		Address,
		Customer,
		CustomerMatch,
		NewAddress,
		NewCustomer
	} from '#lib/api/types.ts';
	import { resolve } from '$app/paths';
	import AddressDialog from '#lib/components/AddressDialog.svelte';
	import AddressFields from '#lib/components/shop/AddressFields.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import { addressLines, blankAddress, typedNumber } from '#lib/util/orders.ts';
	import { tick, untrack } from 'svelte';

	let {
		open = $bindable(false),
		customer = null,
		name = '',
		onsaved,
		onuse = null
	}: {
		open: boolean;
		/** The one to change; null adds one. */
		customer?: Customer | null;
		/** A new customer's name to start from, such as what was typed. */
		name?: string;
		/** With the customer as saved: after each save, address included.
		 * `added` when this save made them. */
		onsaved?: (customer: Customer, added: boolean) => void;
		/** Takes someone already here instead, when the form says they may
		 * be who's being added; left out, they can only be opened. */
		onuse?: ((customer: Customer) => void) | null;
	} = $props();

	/** Customers who may be this one: the same email, phone or name. */
	let matches = $state<CustomerMatch[]>([]);
	let asked = '';
	async function lookFor() {
		const q = {
			name: (business ? form.company || form.name : form.name).trim(),
			email: form.email?.trim() ?? '',
			phone: form.phone?.trim() ?? '',
			except: current?.id ?? ''
		};
		const key = JSON.stringify(q);
		if (key === asked) return;
		asked = key;
		try {
			const found = await api.customerMatches(q);
			if (asked === key) matches = found;
		} catch {
			// Only a hint: without it the form still works.
		}
	}
	const SAME: Record<string, string> = { email: 'email', phone: 'phone', name: 'name' };
	function same(m: CustomerMatch) {
		const on = m.on.map((o) => SAME[o] ?? o);
		return on.length > 1 ? `${on.slice(0, -1).join(', ')} and ${on.at(-1)}` : on[0];
	}
	function use(c: Customer) {
		opened = $state.snapshot({ form, address, tagText });
		open = false;
		onuse?.(c);
	}

	/** The customer as last saved here; null until a new one is added. */
	let current = $state<Customer | null>(null);
	let form = $state<NewCustomer>({ name: '' });
	/** The tags as typed, with commas between. */
	let tagText = $state('');
	const business = $derived(form.kind === 'business');
	let error = $state<string | null>(null);
	let busy = $state(false);
	/** Whether the shop works tax out: then a customer's tax is asked. */
	let taxOn = $state(false);
	/** A new customer's first address, saved with them; null for none. */
	let address = $state<NewAddress | null>(null);
	let nameInput = $state<HTMLInputElement>();

	/** The address pop-up, over this one (null adds an address). */
	let addressEditing = $state<Address | null>(null);
	let addressOpen = $state(false);
	let deletingAddress = $state<string | null>(null);

	// The customer as the form opened or was last saved.
	let opened: unknown = null;
	const dirty = () => changed({ form, address, tagText }, opened);
	unsaved(() => open && dirty(), 'the customer');

	/** Whether to close: yes with nothing to lose, else what the person says. */
	function okToClose() {
		return !dirty() || confirm(question(['the customer'])!);
	}

	$effect(() => {
		if (!open) return;
		untrack(() => {
			const c = customer;
			current = c;
			error = null;
			deletingAddress = null;
			form = c
				? {
						name: c.name,
						kind: c.kind,
						company: c.company ?? '',
						email: c.email ?? '',
						phone: c.phone ?? '',
						notes: c.notes ?? '',
						tax: { ...c.tax },
						payment_days: c.payment_days ?? null
					}
				: {
						name,
						kind: 'person',
						company: '',
						email: '',
						phone: '',
						notes: '',
						tax: blankTax(),
						payment_days: null
					};
			tagText = (c?.tags ?? []).join(', ');
			address = null;
			matches = [];
			// A customer being changed is looked for only once something is.
			asked = c
				? JSON.stringify({
						name: form.name.trim(),
						email: form.email?.trim() ?? '',
						phone: form.phone?.trim() ?? '',
						except: c.id
					})
				: '';
			opened = $state.snapshot({ form, address, tagText });
		});
		tick().then(() => nameInput?.focus());
		api
			.taxSettings()
			.then((t) => (taxOn = !!t.enabled))
			.catch(() => {});
	});

	function addAddress() {
		address = { ...blankAddress(), label: 'Home' };
	}

	function saved(c: Customer, added = false) {
		current = c;
		onsaved?.(c, added);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!(business ? form.company?.trim() : form.name.trim())) return;
		busy = true;
		error = null;
		try {
			if (current) {
				saved(
					await api.updateCustomer(current.id, {
						...form,
						tags: splitTags(tagText),
						tax: form.tax && cleanTax(form.tax),
						payment_days: typedNumber(form.payment_days ?? null)
					})
				);
			} else {
				saved(
					await api.createCustomer({
						...form,
						tags: splitTags(tagText),
						tax: form.tax && cleanTax(form.tax),
						payment_days: typedNumber(form.payment_days ?? null),
						addresses: address ? [address] : []
					}),
					true
				);
			}
			opened = $state.snapshot({ form, address, tagText });
			open = false;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the customer.';
		} finally {
			busy = false;
		}
	}

	function openAddress(a: Address | null) {
		addressEditing = a;
		addressOpen = true;
	}

	async function removeAddress(c: Customer, a: Address) {
		busy = true;
		try {
			saved(await api.deleteAddress(c.id, a.id));
			deletingAddress = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the address.';
		} finally {
			busy = false;
		}
	}
</script>

<Modal
	bind:open
	title={current ? `Edit ${customerName(current)}` : 'New customer'}
	width="xl"
	canClose={okToClose}
>
	{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}
	<form onsubmit={save} class="grid gap-3 sm:grid-cols-2">
		<fieldset class="flex gap-4 text-sm sm:col-span-2">
			<legend class="sr-only">A person or a business</legend>
			<label class="flex items-center gap-2">
				<input type="radio" bind:group={form.kind} value="person" /> Person
			</label>
			<label class="flex items-center gap-2">
				<input type="radio" bind:group={form.kind} value="business" /> Business
			</label>
		</fieldset>
		{#if business}
			<label class="block">
				<span class="field-label">Business name *</span>
				<input
					bind:this={nameInput}
					bind:value={form.company}
					onchange={lookFor}
					required
					class="field mt-1 w-full"
				/>
			</label>
			<label class="block">
				<span class="field-label">Contact</span>
				<input
					bind:value={form.name}
					placeholder="Who to deal with there"
					class="field mt-1 w-full"
				/>
			</label>
		{:else}
			<label class="block">
				<span class="field-label">Name *</span>
				<input
					bind:this={nameInput}
					bind:value={form.name}
					onchange={lookFor}
					required
					class="field mt-1 w-full"
				/>
			</label>
		{/if}
		<label class="block">
			<span class="field-label">Email</span>
			<input type="email" bind:value={form.email} onchange={lookFor} class="field mt-1 w-full" />
		</label>
		<label class="block">
			<span class="field-label">Phone</span>
			<input type="tel" bind:value={form.phone} onchange={lookFor} class="field mt-1 w-full" />
		</label>
		{#if matches.length}
			<div
				role="status"
				aria-label="Already a customer?"
				class="rounded-lg bg-amber-50 p-3 text-sm text-amber-900 ring-1 ring-amber-200 sm:col-span-2 dark:bg-amber-950/40 dark:text-amber-100 dark:ring-amber-900"
			>
				<p class="font-semibold">Already a customer?</p>
				<ul class="mt-1 grid gap-1">
					{#each matches.slice(0, 3) as m (m.customer.id)}
						<li class="flex flex-wrap items-center gap-x-2">
							<a
								class="link-action font-medium"
								href={resolve('/shop/customers/[id]', { id: m.customer.id })}
							>
								{m.customer.name}
							</a>
							<span>
								has the same {same(m)} · {m.customer.order_count === 1
									? '1 order'
									: `${m.customer.order_count} orders`}{m.customer.archived_at ? ' · archived' : ''}
							</span>
							{#if onuse && !current}
								<button type="button" class="link-action" onclick={() => use(m.customer)}>
									Use {m.customer.name}
								</button>
							{/if}
						</li>
					{/each}
				</ul>
			</div>
		{/if}
		<label class="block sm:col-span-2">
			<span class="field-label">Tags</span>
			<input
				bind:value={tagText}
				placeholder="wholesale, school"
				aria-describedby="customer-tags-hint"
				class="field mt-1 w-full"
			/>
			<span id="customer-tags-hint" class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
				Words of your own to find them by, with commas between.
			</span>
		</label>
		{#if form.tax && (taxOn || form.tax.status !== 'taxable' || form.tax.tax_id)}
			<CustomerTaxFields bind:tax={form.tax} />
		{/if}
		<label class="block">
			<span class="field-label">Days to pay an invoice</span>
			<input
				type="number"
				min="0"
				max="365"
				step="1"
				bind:value={form.payment_days}
				placeholder="Your usual"
				class="field mt-1 w-full"
			/>
		</label>
		<label class="block sm:col-span-2">
			<span class="field-label">Notes</span>
			<textarea bind:value={form.notes} rows="3" class="field mt-1 w-full"></textarea>
		</label>

		<section class="sm:col-span-2">
			<h3 class="field-label">Addresses</h3>
			{#if current}
				{@const c = current}
				<ul class="mt-1 grid gap-2 text-sm sm:grid-cols-2">
					{#each c.addresses as a (a.id)}
						<li class="rounded-lg px-3 py-2 ring-1 ring-slate-200 dark:ring-line-strong">
							<p class="font-semibold">{a.label}</p>
							{#each addressLines(a, c.name) as line, n (n)}
								<p class="whitespace-pre-line text-slate-600 dark:text-slate-300">{line}</p>
							{/each}
							<div class="mt-1 flex flex-wrap gap-3 text-xs">
								{#if deletingAddress === a.id}
									<ConfirmInline
										message="Delete {a.label}?"
										confirm="Delete"
										{busy}
										onconfirm={() => removeAddress(c, a)}
										oncancel={() => (deletingAddress = null)}
									/>
								{:else}
									<button type="button" class="link-action text-xs" onclick={() => openAddress(a)}>
										Edit
									</button>
									<button
										type="button"
										class="font-medium text-red-700 hover:underline dark:text-red-400"
										onclick={() => (deletingAddress = a.id)}
									>
										Delete
									</button>
								{/if}
							</div>
						</li>
					{/each}
					<li>
						<button
							type="button"
							class="btn-outline h-full min-h-12 w-full text-sm"
							onclick={() => openAddress(null)}
						>
							+ Add address
						</button>
					</li>
				</ul>
			{:else if address}
				<div class="mt-1 grid grid-cols-6 gap-3">
					<AddressFields bind:form={address} recipient={form.name} />
					<button
						type="button"
						class="col-span-6 justify-self-start link-action text-sm"
						onclick={() => (address = null)}
					>
						No address
					</button>
				</div>
			{:else}
				<button type="button" class="link-action mt-1 text-sm" onclick={addAddress}>
					+ Add an address
				</button>
			{/if}
		</section>

		<div class="mt-2 flex gap-2 sm:col-span-2">
			<button type="submit" class="btn-primary" disabled={busy}>
				{current ? 'Save' : 'Add customer'}
			</button>
			<button
				type="button"
				class="btn-outline"
				onclick={() => {
					if (okToClose()) open = false;
				}}
			>
				Cancel
			</button>
		</div>
	</form>
</Modal>

{#if current}
	<AddressDialog
		bind:open={addressOpen}
		customer={current}
		address={addressEditing}
		onsaved={(c) => saved(c)}
	/>
{/if}
