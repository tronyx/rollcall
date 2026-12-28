<script lang="ts">
	// Others who may be the same person as this customer: the same email,
	// phone or name. Each can be merged into this one, after saying what
	// moves and that it can't be undone, or said not to be the same.
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Customer, CustomerMatch } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';

	let {
		customer,
		write,
		onmerged,
		class: cls = ''
	}: {
		customer: Customer;
		/** Whether this account can change the shop. */
		write: boolean;
		/** With this customer as they are after a merge. */
		onmerged: (c: Customer) => void;
		class?: string;
	} = $props();

	let matches = $state<CustomerMatch[]>([]);
	let merging = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);

	$effect(() => {
		const { id, name, email, phone } = customer;
		api
			.customerMatches({ name, email: email ?? '', phone: phone ?? '', except: id })
			.then((m) => (matches = m))
			.catch(() => (matches = []));
	});

	const SAME: Record<string, string> = { email: 'email', phone: 'phone', name: 'name' };
	function same(m: CustomerMatch) {
		const on = m.on.map((o) => SAME[o] ?? o);
		return on.length > 1 ? `${on.slice(0, -1).join(', ')} and ${on.at(-1)}` : on[0];
	}
	function what(o: Customer) {
		const orders = o.order_count === 1 ? '1 order' : `${o.order_count} orders`;
		const n = o.addresses.length;
		const addresses = n === 1 ? '1 address' : `${n} addresses`;
		return `${orders} and ${addresses} move to ${customer.name}, and ${o.name} is removed. This can't be undone.`;
	}

	async function merge(o: Customer) {
		busy = true;
		error = null;
		try {
			const c = await api.mergeCustomer(customer.id, o.id);
			merging = null;
			matches = matches.filter((m) => m.customer.id !== o.id);
			onmerged(c);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not merge the customers.';
		} finally {
			busy = false;
		}
	}

	async function notSame(o: Customer) {
		busy = true;
		error = null;
		try {
			await api.notSameCustomer(customer.id, o.id);
			matches = matches.filter((m) => m.customer.id !== o.id);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save that.';
		} finally {
			busy = false;
		}
	}
</script>

{#if matches.length}
	<section class="rounded-2xl p-4 {NOTICE_TINT} {cls}" aria-label="May be the same person">
		<h2 class="flex items-center gap-2 font-semibold">
			<NoticeIcon kind="warning" />
			May be the same person
		</h2>
		{#if error}<p class="mt-1 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
		<ul class="mt-2 grid gap-3 text-sm">
			{#each matches as m (m.customer.id)}
				{@const o = m.customer}
				<li>
					<p>
						<a
							class="link-action font-semibold"
							href={resolve('/shop/customers/[id]', { id: o.id })}
						>
							{o.name}
						</a>
						has the same {same(m)}{o.email ? ` · ${o.email}` : ''} · {o.order_count === 1
							? '1 order'
							: `${o.order_count} orders`}{o.archived_at ? ' · archived' : ''}
					</p>
					{#if write}
						<div class="mt-1">
							{#if merging === o.id}
								<ConfirmInline
									message={what(o)}
									confirm="Merge"
									cancel="Don't merge"
									{busy}
									onconfirm={() => merge(o)}
									oncancel={() => (merging = null)}
								/>
							{:else}
								<span class="flex flex-wrap gap-x-3">
									<button type="button" class="link-action" onclick={() => (merging = o.id)}>
										Merge into {customer.name}
									</button>
									<button
										type="button"
										class="link-action"
										disabled={busy}
										onclick={() => notSame(o)}
									>
										Not the same
									</button>
								</span>
							{/if}
						</div>
					{/if}
				</li>
			{/each}
		</ul>
	</section>
{/if}
