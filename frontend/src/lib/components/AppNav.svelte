<script lang="ts">
	import { asset, resolve } from '$app/paths';
	import { page } from '$app/state';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';

	// The same bar on every page, so each page is one tap from the others.
	// `wide`: only with room for it; on a phone, Stats links to Activity and
	// Prints to Models.
	const links: {
		href: string;
		icon: IconName;
		label: string;
		match: (id: string) => boolean;
		wide?: boolean;
	}[] = [
		{
			href: resolve('/'),
			icon: 'spool',
			label: 'Spools',
			match: (id: string) => id === '/' || id.startsWith('/spools')
		},
		{
			href: resolve('/equipment'),
			icon: 'printer',
			label: 'Printers',
			match: (id: string) => id === '/equipment'
		},
		{
			href: resolve('/prints'),
			icon: 'list',
			label: 'Prints',
			match: (id: string) => id === '/prints'
		},
		{
			href: resolve('/models'),
			icon: 'cube',
			label: 'Models',
			match: (id: string) => id.startsWith('/models'),
			wide: true
		},
		{
			href: resolve('/stats'),
			icon: 'chart',
			label: 'Stats',
			match: (id: string) => id === '/stats'
		},
		{
			href: resolve('/activity'),
			icon: 'clock',
			label: 'Activity',
			match: (id: string) => id === '/activity',
			wide: true
		},
		{
			href: resolve('/labels'),
			icon: 'tag',
			label: 'Labels',
			match: (id: string) => id === '/labels'
		},
		{
			href: resolve('/settings'),
			icon: 'sliders',
			label: 'Settings',
			match: (id: string) => id === '/settings'
		}
	];
	const current = $derived(page.route.id ?? '');
</script>

<header class="mb-4 flex items-center justify-between gap-2 print:hidden">
	<a
		href={resolve('/')}
		class="flex shrink-0 items-center gap-2 rounded-lg text-xl font-bold tracking-tight"
		aria-label="Rollcall, your spools"
	>
		<img src={asset('logo-mark.svg')} alt="" class="h-8 w-8 shrink-0" />
		<span class="hidden sm:inline">Rollcall</span>
	</a>
	<nav aria-label="Pages">
		<ul class="flex items-stretch gap-1 lg:gap-2">
			{#each links as l (l.href)}
				{@const active = l.match(current)}
				<li class={l.wide ? 'hidden sm:block' : ''}>
					<a
						href={l.href}
						aria-current={active ? 'page' : undefined}
						class="flex min-h-11 min-w-12 flex-col items-center justify-center rounded-lg px-2 py-1 text-[11px] font-semibold lg:flex-row lg:gap-1.5 lg:px-3 lg:text-sm {active
							? 'bg-orange-50 text-orange-800 ring-1 ring-orange-300 dark:bg-orange-950 dark:text-orange-200 dark:ring-orange-800'
							: 'text-slate-700 hover:bg-slate-100 dark:text-slate-200 dark:hover:bg-slate-800'}"
					>
						<MenuIcon name={l.icon} class="size-5 shrink-0" />
						<span>{l.label}</span>
					</a>
				</li>
			{/each}
		</ul>
	</nav>
</header>
