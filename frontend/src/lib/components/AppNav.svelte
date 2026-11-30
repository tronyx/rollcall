<script lang="ts">
	import { asset, resolve } from '$app/paths';
	import { page } from '$app/state';

	// The same bar on every page, so each page is one tap from the others.
	const links = [
		{
			href: resolve('/'),
			icon: '🧵',
			label: 'Spools',
			match: (id: string) => id === '/' || id.startsWith('/spools')
		},
		{
			href: resolve('/equipment'),
			icon: '🧰',
			label: 'Printers',
			match: (id: string) => id === '/equipment'
		},
		{
			href: resolve('/prints'),
			icon: '🧾',
			label: 'Prints',
			match: (id: string) => id === '/prints'
		},
		{
			href: resolve('/stats'),
			icon: '📊',
			label: 'Stats',
			match: (id: string) => id === '/stats'
		},
		{
			href: resolve('/labels'),
			icon: '🏷️',
			label: 'Labels',
			match: (id: string) => id === '/labels'
		},
		{
			href: resolve('/settings'),
			icon: '⚙️',
			label: 'Settings',
			match: (id: string) => id === '/settings'
		}
	];
	const current = $derived(page.route.id ?? '');
</script>

<header class="mb-4 flex items-center justify-between gap-2 print:hidden">
	<a
		href={resolve('/')}
		class="flex items-center gap-2 rounded-lg text-xl font-bold tracking-tight"
		aria-label="Rollcall, your spools"
	>
		<img src={asset('logo-mark.svg')} alt="" class="h-8 w-auto" />
		<span class="hidden sm:inline">Rollcall</span>
	</a>
	<nav aria-label="Pages">
		<ul class="flex items-stretch gap-1 sm:gap-2">
			{#each links as l (l.href)}
				{@const active = l.match(current)}
				<li>
					<a
						href={l.href}
						aria-current={active ? 'page' : undefined}
						class="flex min-h-11 min-w-12 flex-col items-center justify-center rounded-lg px-2 py-1 text-[11px] font-semibold sm:flex-row sm:gap-1.5 sm:px-3 sm:text-sm {active
							? 'bg-orange-50 text-orange-800 ring-1 ring-orange-300 dark:bg-orange-950 dark:text-orange-200 dark:ring-orange-800'
							: 'text-slate-700 hover:bg-slate-100 dark:text-slate-200 dark:hover:bg-slate-800'}"
					>
						<span aria-hidden="true" class="text-base leading-none">{l.icon}</span>
						<span>{l.label}</span>
					</a>
				</li>
			{/each}
		</ul>
	</nav>
</header>
