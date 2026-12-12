<script lang="ts">
	import { asset, resolve } from '$app/paths';
	import { afterNavigate, goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api } from '#lib/api/client.ts';
	import { session, viewOnly } from '#lib/state/session.svelte.ts';
	import ViewOnlyChip from '#lib/components/ViewOnlyChip.svelte';
	import { roleLabel } from '#lib/util/auth.ts';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';
	import { prefs } from '#lib/state/prefs.svelte.ts';

	// The same bar on every page, so each page is one tap from the others.
	// `more`: on a phone there is room for four pages, so these sit one more
	// tap away under More, and on a tablet or narrow window too (with
	// Orders on, or in workshop mode's larger type, ten pages don't fit
	// beside the logo until about 1,140 px). From 1,280 px every page is on
	// the bar.
	const links: {
		href: string;
		icon: IconName;
		label: string;
		match: (id: string) => boolean;
		more?: boolean;
		/** Only for an account that turned Orders on. */
		orders?: boolean;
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
			href: resolve('/orders'),
			icon: 'bag',
			label: 'Orders',
			match: (id: string) => id.startsWith('/orders') || id === '/customers',
			more: true,
			orders: true
		},
		{
			href: resolve('/stats'),
			icon: 'chart',
			label: 'Stats',
			match: (id: string) => id === '/stats',
			more: true
		},
		{
			href: resolve('/calculator'),
			icon: 'calculator',
			label: 'Pricing',
			match: (id: string) => id === '/calculator',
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
	const shown = $derived(links.filter((l) => !l.orders || prefs.orders));
	const extras = $derived(shown.filter((l) => l.more));
	// The page you're on, when it's one of those under More.
	const inMore = $derived(extras.find((l) => l.match(current)));

	// The menus that drop from the bar: More (phones and tablets) and the account's.
	let open = $state<'more' | 'account' | null>(null);
	const moreOpen = $derived(open === 'more');
	const accountOpen = $derived(open === 'account');
	let moreButton = $state<HTMLButtonElement>();
	let accountButton = $state<HTMLButtonElement>();
	afterNavigate(() => (open = null));

	const accountHref = `${resolve('/settings')}#account`;
	let signingOut = $state(false);
	async function signOut() {
		signingOut = true;
		try {
			// Signed out here whatever the server says: a session it can't be
			// told about still ends when this browser forgets it.
			await api.logout().catch(() => {});
			session.user = null;
			open = null;
			await goto(resolve('/login'));
		} finally {
			signingOut = false;
		}
	}

	/** Closes a menu on a tap or a Tab outside it, and on Escape. */
	function dismissable(node: HTMLElement, which: 'more' | 'account') {
		const outside = (e: Event) => {
			if (open === which && !node.contains(e.target as Node)) open = null;
		};
		// Only when the focus lands somewhere else on the page: a tap that takes
		// the focus nowhere must not close the menu under the finger.
		const left = (e: FocusEvent) => {
			if (open === which && e.relatedTarget && !node.contains(e.relatedTarget as Node)) {
				open = null;
			}
		};
		const key = (e: KeyboardEvent) => {
			if (e.key !== 'Escape' || open !== which) return;
			open = null;
			(which === 'more' ? moreButton : accountButton)?.focus();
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
		'flex min-h-11 flex-col items-center justify-center rounded-xl px-1 py-1 text-[11px] font-semibold sm:min-w-12 sm:px-2 xl:flex-row xl:gap-1.5 xl:text-sm';
	const on =
		'bg-orange-50 text-orange-800 ring-1 ring-orange-300 dark:bg-orange-950 dark:text-orange-200 dark:ring-orange-800';
	const off = 'text-slate-700 hover:bg-slate-100 dark:text-slate-200 dark:hover:bg-slate-800';
</script>

<!-- Sticky, see-through and blurred, as on the website. It spans the page's
	padding so the bar runs edge to edge; --header-h in app.css is its height. -->
<header
	class="sticky top-0 z-45 -mx-4 -mt-4 mb-4 flex min-h-(--header-h) items-center justify-between gap-2 border-b border-line bg-page/80 px-4 py-2 backdrop-blur-md sm:-mx-6 sm:px-6 dark:border-line-soft print:hidden"
>
	<a
		href={resolve('/')}
		class="-m-1.5 flex shrink-0 items-center gap-2 rounded-lg p-1.5 text-xl font-bold tracking-tight"
		aria-label="Rollcall, your spools"
	>
		<img src={asset('logo-mark.svg')} alt="" width="32" height="32" class="h-8 w-8 shrink-0" />
		<!-- The name needs the room the pages take on a narrow bar. -->
		<span
			class="hidden md:inline in-data-[contrast=high]:xl:hidden in-data-[contrast=high]:2xl:inline"
		>
			Rollcall
		</span>
	</a>
	<nav aria-label="Pages" class="min-w-0 flex-1">
		<!-- justify-end-safe: should the pages ever not fit, they run off the
		     right, never the left, so the first ones stay in reach. -->
		<ul class="flex items-stretch justify-end-safe gap-0.5 sm:gap-1">
			{#each shown as l (l.href)}
				{@const active = l.match(current)}
				<li class={l.more ? 'hidden xl:block' : 'min-w-0 flex-1 sm:flex-none'}>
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
			<!-- Phones and tablets: the rest of the pages, one tap away. -->
			<li class="relative min-w-0 flex-1 sm:flex-none xl:hidden" use:dismissable={'more'}>
				<button
					bind:this={moreButton}
					type="button"
					aria-expanded={moreOpen}
					aria-controls="nav-more"
					onclick={() => (open = moreOpen ? null : 'more')}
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
					{#if session.user}
						<!-- Whose inventory this is, and the way out (on a phone; with
						     more room the account has its own menu at the end). -->
						<li class="mt-1 border-t border-slate-200 pt-1 sm:hidden dark:border-slate-700">
							<a
								href={accountHref}
								class="flex min-h-11 items-center gap-3 rounded-lg px-3 text-sm font-semibold {off}"
							>
								<MenuIcon name="user" class="size-5 shrink-0" />
								<span class="min-w-0">
									<span class="block truncate">{session.user.username}</span>
									<span class="block text-xs font-normal text-slate-500 dark:text-slate-400">
										Your account
									</span>
								</span>
							</a>
						</li>
						<li class="sm:hidden">
							<button
								type="button"
								onclick={signOut}
								disabled={signingOut}
								class="flex min-h-11 w-full items-center gap-3 rounded-lg px-3 text-left text-sm font-semibold disabled:opacity-50 {off}"
							>
								<MenuIcon name="move" class="size-5 shrink-0" />
								Sign out
							</button>
						</li>
					{/if}
				</ul>
			</li>
			{#if session.user}
				<!-- With room for it: the account, as an icon at the end of the
				     bar, set apart from the pages. The name is in its menu and
				     tooltip, so a long one never squeezes the pages. -->
				<li
					class="relative hidden border-l border-slate-200 pl-1 sm:block xl:pl-2 dark:border-slate-700"
					use:dismissable={'account'}
				>
					<button
						bind:this={accountButton}
						type="button"
						aria-expanded={accountOpen}
						aria-controls="nav-account"
						aria-label="Signed in as {session.user.username}. Account menu"
						title="Signed in as {session.user.username}"
						onclick={() => (open = accountOpen ? null : 'account')}
						class="flex min-h-11 min-w-11 items-center justify-center rounded-full {accountOpen
							? on
							: off}"
					>
						<MenuIcon name="user" class="size-5 shrink-0" />
					</button>
					<ul
						id="nav-account"
						hidden={!accountOpen}
						class="absolute top-full right-0 z-40 mt-1 w-56 rounded-xl bg-white p-1 shadow-lg ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-700"
					>
						<li class="px-3 py-2 text-sm text-slate-600 dark:text-slate-300">
							Signed in as
							<strong class="font-semibold break-all text-slate-900 dark:text-slate-100">
								{session.user.username}
							</strong>{session.user.role === 'member'
								? ''
								: ` (${roleLabel(session.user.role).toLowerCase()})`}
						</li>
						<li>
							<a
								href={accountHref}
								class="flex min-h-11 items-center gap-3 rounded-lg px-3 text-sm font-semibold {off}"
							>
								<MenuIcon name="user" class="size-5 shrink-0" />
								Your account
							</a>
						</li>
						<li>
							<button
								type="button"
								onclick={signOut}
								disabled={signingOut}
								class="flex min-h-11 w-full items-center gap-3 rounded-lg px-3 text-left text-sm font-semibold disabled:opacity-50 {off}"
							>
								<MenuIcon name="move" class="size-5 shrink-0" />
								Sign out
							</button>
						</li>
					</ul>
				</li>
			{/if}
		</ul>
	</nav>
</header>
{#if viewOnly()}
	<!-- The bar itself is full at most widths, so the chip sits right under
	     it on every page, with a word on what it means. -->
	<p
		class="-mt-2 mb-4 flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300 print:hidden"
	>
		<ViewOnlyChip />
		<span class="min-w-0">You can look around, but not change anything.</span>
	</p>
{/if}
