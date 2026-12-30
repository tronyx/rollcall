<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import '@fontsource-variable/inter';
	import '@fontsource-variable/jetbrains-mono';
	import '../app.css';
	import { beforeNavigate, goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError, handleSignedOut } from '#lib/api/client.ts';
	import { session, viewOnly } from '#lib/state/session.svelte.ts';
	import { askHosting, hosting, noteHosting } from '#lib/state/hosting.svelte.ts';
	import ViewOnlyNotice from '#lib/components/ViewOnlyNotice.svelte';
	import AppNav from '#lib/components/AppNav.svelte';
	import ShortcutHelp from '#lib/components/ShortcutHelp.svelte';
	import UpdateNotice from '#lib/components/UpdateNotice.svelte';
	import WhatsNew from '#lib/components/WhatsNew.svelte';
	import AppUpdate from '#lib/components/AppUpdate.svelte';
	import ScanListener from '#lib/components/ScanListener.svelte';
	import ScanDialog from '#lib/components/ScanDialog.svelte';
	import SlowNotice from '#lib/components/SlowNotice.svelte';
	import { loadPrefs } from '#lib/state/prefs.svelte.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { resetLookups } from '#lib/state/lookups.svelte.ts';
	import { apply, followDevice, savedMode, savedTheme } from '#lib/theme.ts';
	import { watchInstall } from '#lib/state/install.svelte.ts';
	import { onMount } from 'svelte';
	import { okToLeave, pending } from '#lib/state/unsaved.svelte.ts';

	let { children } = $props();

	// A form with changes not saved yet: ask before a link or the back
	// button takes the page away. Closing the tab or reloading gets the
	// browser's own question instead, which is all a page may show then.
	beforeNavigate((nav) => {
		if (nav.type === 'leave') {
			if (pending().length) nav.cancel();
			return;
		}
		if (!okToLeave()) nav.cancel();
	});

	// The account's own settings that every page uses, such as the amounts
	// on the quick-deduct buttons: loaded once someone is signed in, and
	// again when they change in another tab.
	$effect(() => {
		if (!session.user) return;
		loadPrefs();
		return onLiveChange(['settings'], loadPrefs);
	});

	// Whether this Rollcall is hosted is known before anyone is signed in
	// here, but for a sign-in whose own question about it failed: asked again.
	$effect(() => {
		if (session.user && !hosting.known) void askHosting();
	});

	// The shared lists (locations, materials, brands) are the account's:
	// forgotten when it signs out, so the next one doesn't see them.
	const account = $derived(session.user?.id ?? null);
	$effect(() => {
		if (account === null) return;
		return () => resetLookups();
	});

	// A view-only account: the stylesheet hides what changes things (every
	// `data-write` control and "+ Add" button) from this one attribute.
	$effect(() => {
		document.documentElement.toggleAttribute('data-view-only', viewOnly());
	});

	let checked = $state(false);
	let loadError = $state<string | null>(null);
	const onLogin = $derived(page.route.id === '/login');
	// A customer's quote: for anyone with the link, so nobody is asked to
	// sign in, and nothing of the app shows.
	const forCustomer = $derived(page.route.id === '/quote');
	// The wall view fills the screen, without the bar.
	const wall = $derived(page.route.id === '/wall');
	const bar = $derived(!onLogin && !wall && !forCustomer);

	function toLogin() {
		session.user = null;
		if (page.route.id === '/login' || page.route.id === '/quote') return;
		const next = page.url.pathname + page.url.search;
		goto(`${resolve('/login')}?next=${encodeURIComponent(next)}`, { replaceState: true });
	}

	// The saved theme, and light or dark following the device when it's set to.
	onMount(() => {
		apply(savedTheme(), savedMode());
		return followDevice();
	});

	// Whether Rollcall can be installed as an app here, and whether the
	// server has been updated since this page loaded.
	onMount(watchInstall);

	onMount(async () => {
		handleSignedOut(toLogin);
		if (page.route.id === '/quote') {
			checked = true;
			return;
		}
		try {
			const status = await api.authStatus();
			// Whether this Rollcall is hosted comes with who is signed in, so no
			// page shows before it is known.
			noteHosting(status);
			session.user = status.user;
			if (!session.user) toLogin();
		} catch (e) {
			loadError = e instanceof ApiError ? e.message : "Can't reach the Rollcall server.";
		} finally {
			checked = true;
		}
	});
</script>

<SlowNotice />
<ViewOnlyNotice />
{#if !wall}
	<a
		href="#main"
		class="sr-only z-50 rounded-lg bg-white px-3 py-2 font-semibold text-slate-900 shadow-lg ring-2 ring-accent-600 focus:not-sr-only focus:fixed focus:top-2 focus:left-2"
	>
		Skip to content
	</a>
{/if}
<div
	class={wall
		? 'min-h-dvh'
		: 'mx-auto min-h-dvh max-w-(--page-width) px-4 pt-4 pb-24 sm:px-6 print:max-w-none print:p-0'}
>
	{#if loadError}
		<Notice kind="error">
			{loadError}
		</Notice>
	{:else if checked && (forCustomer || session.user || onLogin)}
		{#if bar}<AppNav />{/if}
		{#if bar}<AppUpdate />{/if}
		{#if bar && session.user?.is_admin}<UpdateNotice />{/if}
		{#if bar}<WhatsNew />{/if}
		{#if !onLogin && !forCustomer}<ShortcutHelp />{/if}
		{#if bar}<ScanListener /><ScanDialog />{/if}
		<main id="main" tabindex="-1">
			{@render children()}
		</main>
	{/if}
</div>
