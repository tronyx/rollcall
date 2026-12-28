<script lang="ts">
	// Adds a customer, or changes one and their addresses, in a pop-up. Used
	// by the Customers list and a customer's own page.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Address, Customer, NewCustomer } from '#lib/api/types.ts';
	import AddressDialog from '#lib/components/AddressDialog.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import { addressLines } from '#lib/util/orders.ts';
	import { untrack } from 'svelte';

	let {
		open = $bindable(false),
		customer = null,
		onsaved
	}: {
		open: boolean;
		/** The one to change; null adds one. */
		customer?: Customer | null;
		/** With the customer as saved: after each save, address included. */
		onsaved?: (customer: Customer) => void;
	} = $props();

	/** The customer as last saved here; null until a new one is added. */
	let current = $state<Customer | null>(null);
	let form = $state<NewCustomer>({ name: '' });
	let error = $state<string | null>(null);
	let busy = $state(false);

	/** The address pop-up, over this one (null adds an address). */
	let addressEditing = $state<Address | null>(null);
	let addressOpen = $state(false);
	let deletingAddress = $state<string | null>(null);

	// The customer as the form opened or was last saved.
	let opened: unknown = null;
	unsaved(() => open && changed(form, opened), 'the customer');

	$effect(() => {
		if (!open) return;
		untrack(() => {
			const c = customer;
			current = c;
			error = null;
			deletingAddress = null;
			form = c
				? { name: c.name, email: c.email ?? '', phone: c.phone ?? '', notes: c.notes ?? '' }
				: { name: '', email: '', phone: '', notes: '' };
			opened = $state.snapshot(form);
		});
	});

	function saved(c: Customer) {
		current = c;
		onsaved?.(c);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.name.trim()) return;
		busy = true;
		error = null;
		try {
			if (current) {
				saved(await api.updateCustomer(current.id, form));
				opened = $state.snapshot(form);
				open = false;
			} else {
				// Stay here, so their addresses can go in next.
				saved(await api.createCustomer(form));
				opened = $state.snapshot(form);
			}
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
	title={current ? `Edit ${current.name}` : customer ? 'Edit customer' : 'New customer'}
	width="xl"
>
	{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}
	<form onsubmit={save} class="grid gap-3 sm:grid-cols-2">
		<label class="block">
			<span class="field-label">Name *</span>
			<input bind:value={form.name} required class="field mt-1 w-full" />
		</label>
		<label class="block">
			<span class="field-label">Email</span>
			<input type="email" bind:value={form.email} class="field mt-1 w-full" />
		</label>
		<label class="block">
			<span class="field-label">Phone</span>
			<input type="tel" bind:value={form.phone} class="field mt-1 w-full" />
		</label>
		<label class="block">
			<span class="field-label">Notes</span>
			<input bind:value={form.notes} class="field mt-1 w-full" />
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
			{:else}
				<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
					Add the customer first, then their addresses.
				</p>
			{/if}
		</section>

		<div class="mt-2 flex gap-2 sm:col-span-2">
			<button type="submit" class="btn-primary" disabled={busy}>
				{current ? 'Save' : 'Add customer'}
			</button>
			<button type="button" class="btn-outline" onclick={() => (open = false)}>
				{current && !customer ? 'Done' : 'Cancel'}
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
