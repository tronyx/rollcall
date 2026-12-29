<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';
	import { prefs } from '#lib/state/prefs.svelte.ts';

	// The Shop's own menu, like the one in Settings: down the left from tablet
	// width up, and a picker above the page on a phone. Each item is its own
	// page; the setup stays in Settings, and the last item goes there.
	let { route }: { route: string } = $props();

	type Item = { href: string; label: string; icon: IconName; on: (id: string) => boolean };
	const items: Item[] = [
		{
			href: resolve('/shop/orders'),
			label: 'Orders',
			icon: 'bag',
			on: (id) => id.startsWith('/shop/orders')
		},
		{
			href: resolve('/shop/customers'),
			label: 'Customers',
			icon: 'user',
			on: (id) => id.startsWith('/shop/customers')
		},
		{
			href: resolve('/shop/products'),
			label: 'Products',
			icon: 'cube',
			on: (id) => id.startsWith('/shop/products')
		},
		{
			href: resolve('/shop/sales'),
			label: 'Sales report',
			icon: 'chart',
			on: (id) => id.startsWith('/shop/sales')
		},
		{
			href: resolve('/shop/pricing'),
			label: 'Price calculator',
			icon: 'calculator',
			on: (id) => id === '/shop/pricing'
		}
	];
	const settingsHref = `${resolve('/settings')}#orders`;
	const current = $derived(items.find((i) => i.on(route)));

	const itemClass = (on: boolean) =>
		`flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium ${
			on
				? 'bg-accent-50 text-accent-800 ring-1 ring-accent-200 dark:bg-accent-950 dark:text-accent-200 dark:ring-accent-900'
				: 'text-slate-700 hover:bg-slate-100 dark:text-slate-200 dark:hover:bg-slate-800'
		}`;
</script>

<label class="mb-4 block md:hidden print:hidden">
	<span class="field-label">Shop page</span>
	<select
		class="field mt-1 w-full"
		value={current?.href ?? items[0].href}
		onchange={(e) => goto((e.currentTarget as HTMLSelectElement).value)}
	>
		{#each items as i (i.href)}
			<option value={i.href}>{i.label}</option>
		{/each}
		<option value={settingsHref}>Shop settings</option>
	</select>
</label>

<nav aria-label="Shop" class="hidden md:block print:hidden">
	<div class="sticky top-[calc(var(--header-h)+1rem)]">
		<p class="eyebrow mb-2 px-3">Shop</p>
		{#if prefs.shop && prefs.shop.role !== 'owner'}
			<!-- Someone working in another login's shop. -->
			<p class="mb-2 px-3 text-sm">
				<span class="font-medium">{prefs.shop.owner_name}'s shop</span>
				<span class="block text-xs text-slate-500 dark:text-slate-400">
					{prefs.shop.role === 'staff' ? 'Staff' : 'Viewer'}
				</span>
			</p>
		{/if}
		<ul class="space-y-0.5">
			{#each items as i (i.href)}
				{@const on = current === i}
				<li>
					<a href={i.href} aria-current={on ? 'page' : undefined} class={itemClass(on)}>
						<MenuIcon
							name={i.icon}
							class="size-[1.125rem] shrink-0 {on ? '' : 'text-slate-500 dark:text-slate-400'}"
						/>
						{i.label}
					</a>
				</li>
			{/each}
		</ul>
		<div class="mt-3 border-t border-line pt-3 dark:border-line-soft">
			<a href={settingsHref} class={itemClass(false)}>
				<MenuIcon
					name="sliders"
					class="size-[1.125rem] shrink-0 text-slate-500 dark:text-slate-400"
				/>
				Shop settings
			</a>
		</div>
	</div>
</nav>
