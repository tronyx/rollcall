<script lang="ts">
	// Adds an address to a customer, or changes one, in a pop-up with a field
	// for each part.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { untrack } from 'svelte';
	import Modal from '#lib/components/Modal.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import AddressFields from '#lib/components/shop/AddressFields.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Address, Customer, NewAddress } from '#lib/api/types.ts';
	import { blankAddress } from '#lib/util/orders.ts';

	let {
		open = $bindable(false),
		customer,
		address = null,
		onsaved
	}: {
		open: boolean;
		customer: Pick<Customer, 'id' | 'name' | 'addresses'>;
		/** The one to change; null adds one. */
		address?: Address | null;
		/** With the customer as it is now, and the address saved. */
		onsaved?: (customer: Customer, addressId: string) => void;
	} = $props();

	let form = $state<NewAddress>(blankAddress());
	let error = $state<string | null>(null);
	let busy = $state(false);
	// The address as the form opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => open && changed(form, opened), 'the address');

	$effect(() => {
		if (!open) return;
		error = null;
		form = address
			? {
					label: address.label,
					recipient: address.recipient ?? '',
					line1: address.line1,
					line2: address.line2 ?? '',
					city: address.city ?? '',
					region: address.region ?? '',
					postal_code: address.postal_code ?? '',
					country: address.country ?? ''
				}
			: { ...blankAddress(), label: customer.addresses.length ? '' : 'Home' };
		opened = untrack(() => $state.snapshot(form));
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const before = new Set(customer.addresses.map((a) => a.id));
			const c = address
				? await api.updateAddress(customer.id, address.id, form)
				: await api.addAddress(customer.id, form);
			const id = address?.id ?? c.addresses.find((a) => !before.has(a.id))?.id ?? '';
			open = false;
			onsaved?.(c, id);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the address.';
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title={address ? `Change ${address.label}` : `New address for ${customer.name}`}>
	<form onsubmit={save} class="grid grid-cols-6 gap-3">
		{#if error}<div class="col-span-6"><Notice kind="error">{error}</Notice></div>{/if}
		<AddressFields bind:form recipient={customer.name} />
		<div class="col-span-6 flex gap-2">
			<button type="submit" class="btn-primary" disabled={busy}>
				{address ? 'Save' : 'Add address'}
			</button>
			<button type="button" class="btn-outline" onclick={() => (open = false)}>Cancel</button>
		</div>
	</form>
</Modal>
