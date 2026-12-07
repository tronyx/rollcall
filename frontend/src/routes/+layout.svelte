<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import '../app.css';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError, handleSignedOut } from '#lib/api/client.ts';
	import { session, viewOnly } from '#lib/state/session.svelte.ts';
	import ViewOnlyNotice from '#lib/components/ViewOnlyNotice.svelte';
	import AppNav from '#lib/components/AppNav.svelte';
	import ShortcutHelp from '#lib/components/ShortcutHelp.svelte';
	import UpdateNotice from '#lib/components/UpdateNotice.svelte';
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

	let { children } = $props();

	// The account's own settings that every page uses, such as the amounts
	// on the quick-deduct buttons: loaded once someone is signed in, and
	// again when they change in another tab.
	$effect(() => {
		if (!session.user) return;
		loadPrefs();
		return onLiveChange(['settings'], loadPrefs);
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
	// The wall view fills the screen, without the bar.
	const wall = $derived(page.route.id === '/wall');

	function toLogin() {
		session.user = null;
		if (page.route.id === '/login') return;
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
		try {
			session.user = (await api.authStatus()).user;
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
<div
	class={wall
		? 'min-h-dvh'
		: 'mx-auto min-h-dvh max-w-(--page-width) px-4 pt-4 pb-24 sm:px-6 print:max-w-none print:p-0'}
>
	{#if loadError}
		<Notice kind="error">
			{loadError}
		</Notice>
	{:else if checked && (session.user || onLogin)}
		{#if !onLogin && !wall}<AppNav />{/if}
		{#if !onLogin && !wall}<AppUpdate />{/if}
		{#if !onLogin && !wall && session.user?.is_admin}<UpdateNotice />{/if}
		{#if !onLogin}<ShortcutHelp />{/if}
		{#if !onLogin && !wall}<ScanListener /><ScanDialog />{/if}
		{@render children()}
	{/if}
</div>
