<script lang="ts">
	import { asset, resolve } from '$app/paths';
	import { afterNavigate } from '$app/navigation';
	import { page } from '$app/state';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';

	// The same bar on every page, so each page is one tap from the others.
	// `more`: on a phone there is room for four pages, so these sit one more
	// tap away under More; with room for it, every page is on the bar.
	const links: {
		href: string;
		icon: IconName;
		label: string;
		match: (id: string) => boolean;
		more?: boolean;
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
			match: (id: string) => id.startsWith('/models')
		},
		{
			href: resolve('/stats'),
			icon: 'chart',
			label: 'Stats',
			match: (id: string) => id === '/stats',
			more: true
		},
		{
			href: resolve('/activity'),
			icon: 'clock',
			label: 'Activity',
			match: (id: string) => id === '/activity',
			more: true
		},
		{
			href: resolve('/labels'),
			icon: 'tag',
			label: 'Labels',
			match: (id: string) => id === '/labels',
			more: true
		},
		{
			href: resolve('/settings'),
			icon: 'sliders',
			label: 'Settings',
			match: (id: string) => id === '/settings',
			more: true
		}
	];
	const current = $derived(page.route.id ?? '');
	const extras = links.filter((l) => l.more);
	// The page you're on, when it's one of those under More.
	const inMore = $derived(extras.find((l) => l.match(current)));

	let moreOpen = $state(false);
	let moreButton = $state<HTMLButtonElement>();
	afterNavigate(() => (moreOpen = false));

	/** Closes the More menu on a tap or a Tab outside it, and on Escape. */
	function dismissable(node: HTMLElement) {
		const outside = (e: Event) => {
			if (moreOpen && !node.contains(e.target as Node)) moreOpen = false;
		};
		// Only when the focus lands somewhere else on the page: a tap that takes
		// the focus nowhere must not close the menu under the finger.
		const left = (e: FocusEvent) => {
			if (e.relatedTarget && !node.contains(e.relatedTarget as Node)) moreOpen = false;
		};
		const key = (e: KeyboardEvent) => {
			if (e.key !== 'Escape' || !moreOpen) return;
			moreOpen = false;
			moreButton?.focus();
		};
		document.addEventListener('pointerdown', outside);
		node.addEventListener('focusout', left);
		node.addEventListener('keydown', key);
		return {
			destroy() {
				document.removeEventListener('pointerdown', outside);
				node.removeEventListener('focusout', left);
				node.removeEventListener('keydown', key);
			}
		};
	}

	const item =
		'flex min-h-11 flex-col items-center justify-center rounded-lg px-1 py-1 text-[11px] font-semibold sm:min-w-12 sm:px-2 lg:flex-row lg:gap-1.5 lg:px-3 lg:text-sm';
	const on =
		'bg-orange-50 text-orange-800 ring-1 ring-orange-300 dark:bg-orange-950 dark:text-orange-200 dark:ring-orange-800';
	const off = 'text-slate-700 hover:bg-slate-100 dark:text-slate-200 dark:hover:bg-slate-800';
</script>

<header class="mb-4 flex items-center justify-between gap-2 print:hidden">
	<a
		href={resolve('/')}
		class="-m-1.5 flex shrink-0 items-center gap-2 rounded-lg p-1.5 text-xl font-bold tracking-tight"
		aria-label="Rollcall, your spools"
	>
		<img src={asset('logo-mark.svg')} alt="" width="32" height="32" class="h-8 w-8 shrink-0" />
		<span class="hidden sm:inline">Rollcall</span>
	</a>
	<nav aria-label="Pages" class="min-w-0 flex-1 sm:flex-none">
		<ul class="flex items-stretch justify-end gap-0.5 sm:gap-1 lg:gap-2">
			{#each links as l (l.href)}
				{@const active = l.match(current)}
				<li class={l.more ? 'hidden sm:block' : 'min-w-0 flex-1 sm:flex-none'}>
					<a
						href={l.href}
						aria-current={active ? 'page' : undefined}
						class="{item} {active ? on : off}"
					>
						<MenuIcon name={l.icon} class="size-5 shrink-0" />
						<span>{l.label}</span>
					</a>
				</li>
			{/each}
			<!-- Phones: the rest of the pages, one tap away. -->
			<li class="relative min-w-0 flex-1 sm:hidden" use:dismissable>
				<button
					bind:this={moreButton}
					type="button"
					aria-expanded={moreOpen}
					aria-controls="nav-more"
					onclick={() => (moreOpen = !moreOpen)}
					class="{item} w-full {inMore ? on : off}"
				>
					<MenuIcon name="more" class="size-5 shrink-0" />
					<span>
						More{#if inMore}<span class="sr-only">, with {inMore.label}, this page</span>{/if}
					</span>
				</button>
				<ul
					id="nav-more"
					hidden={!moreOpen}
					class="absolute top-full right-0 z-40 mt-1 w-48 rounded-xl bg-white p-1 shadow-lg ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-700"
				>
					{#each extras as l (l.href)}
						{@const active = l.match(current)}
						<li>
							<a
								href={l.href}
								aria-current={active ? 'page' : undefined}
								class="flex min-h-11 items-center gap-3 rounded-lg px-3 text-sm font-semibold {active
									? on
									: off}"
							>
								<MenuIcon name={l.icon} class="size-5 shrink-0" />
								{l.label}
							</a>
						</li>
					{/each}
				</ul>
			</li>
		</ul>
	</nav>
</header>
