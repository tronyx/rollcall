<script lang="ts">
	// Sales | Tax, above the Sales report and the tax report.
	import { resolve } from '$app/paths';

	let { on }: { on: 'sales' | 'tax' } = $props();
	const tabs = [
		{ key: 'sales', label: 'Sales', href: resolve('/shop/sales') },
		{ key: 'tax', label: 'Tax', href: resolve('/shop/sales/tax') }
	] as const;
</script>

<nav aria-label="Reports" class="mb-4 flex gap-1 print:hidden">
	{#each tabs as t (t.key)}
		<a
			href={t.href}
			aria-current={on === t.key ? 'page' : undefined}
			class="pill-tab {on === t.key ? 'pill-tab-on' : ''}"
		>
			{t.label}
		</a>
	{/each}
</nav>
