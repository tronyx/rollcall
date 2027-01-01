<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { api, ApiError, errorText, onSignedOut, type ConnectorState } from '#lib/api.ts';
	import Login from '#lib/components/Login.svelte';
	import Message from '#lib/components/Message.svelte';
	import Pair from '#lib/components/Pair.svelte';
	import Printers from '#lib/components/Printers.svelte';
	import Settings from '#lib/components/Settings.svelte';
	import Setup from '#lib/components/Setup.svelte';
	import Slices from '#lib/components/Slices.svelte';
	import Status from '#lib/components/Status.svelte';

	/** How often the page asks for the state while it can be seen. */
	const POLL_MS = 5_000;
	/**
	 * How many times in a row an app may not answer before its page gives up:
	 * an app that starts again is at another address.
	 */
	const GONE_AFTER = 3;

	let screen = $state<'loading' | 'failed' | 'closed' | 'setup' | 'login' | 'main'>('loading');
	/** An app on this computer: no password, and opened from its icon. */
	let local = $state(false);
	let connector = $state<ConnectorState | null>(null);
	let error = $state<string | null>(null);
	let loginNotice = $state<string | null>(null);
	let unpairing = $state<'no' | 'asking' | 'busy'>('no');
	let unpairError = $state<string | null>(null);
	let signingOut = $state(false);
	let unanswered = 0;

	const paired = $derived(connector !== null && connector.status.state !== 'unpaired');
	/** Which screen is showing, once its heading is there to focus. */
	const shown = $derived(
		screen === 'loading' || (screen === 'main' && connector === null) ? null : screen
	);

	/**
	 * The code the app opened the page with, taken out of the address: it
	 * works once, so it is no use there.
	 */
	function takeCode(): string | null {
		const code = /^#open=(.+)$/.exec(location.hash)?.[1] ?? null;
		if (code) history.replaceState(history.state, '', location.pathname + location.search);
		return code;
	}

	async function start(code: string | null = null) {
		screen = 'loading';
		error = null;
		try {
			// One already used or too old leaves the session as it was.
			if (code)
				await api.open(code).catch((e) => {
					if (!(e instanceof ApiError)) throw e;
				});
			const session = await api.session();
			local = session.local ?? false;
			if (local && !session.signed_in) screen = 'closed';
			else if (session.setup_needed) screen = 'setup';
			else if (session.signed_in) await enter();
			else screen = 'login';
		} catch (e) {
			error = errorText(e);
			screen = 'failed';
		}
	}

	async function enter() {
		loginNotice = null;
		screen = 'main';
		await refresh();
	}

	async function refresh() {
		try {
			const got = await api.state();
			// Signed out while it was asked: the answer is no longer wanted.
			if (screen !== 'main') return;
			connector = got;
			error = null;
			unanswered = 0;
		} catch (e) {
			unanswered = e instanceof ApiError ? 0 : unanswered + 1;
			if (local && screen === 'main' && unanswered >= GONE_AFTER) {
				api.forget();
				signedOut(null);
				return;
			}
			// An ended session has already sent the page back to Sign in.
			if (screen === 'main' && !(e instanceof ApiError && e.code === 'signed_out'))
				error = errorText(e);
		}
	}

	function signedOut(notice: string | null) {
		screen = local ? 'closed' : 'login';
		connector = null;
		error = null;
		unpairing = 'no';
		loginNotice = notice;
	}

	onMount(() => {
		onSignedOut(() => signedOut('You were signed out. Sign in again.'));
		start(takeCode());
		return () => onSignedOut(null);
	});

	// Each new screen's heading takes the focus, so a keyboard or screen
	// reader user is told where they are and starts from there.
	$effect(() => {
		if (!shown) return;
		tick().then(() => document.querySelector<HTMLElement>('h1')?.focus());
	});

	// Every few seconds while the page can be seen, and once more as soon as
	// it can be seen again.
	$effect(() => {
		if (screen !== 'main') return;
		let timer: ReturnType<typeof setInterval> | undefined;
		const schedule = () => {
			clearInterval(timer);
			timer = document.visibilityState === 'hidden' ? undefined : setInterval(refresh, POLL_MS);
		};
		const visible = () => {
			if (document.visibilityState !== 'hidden') refresh();
			schedule();
		};
		schedule();
		document.addEventListener('visibilitychange', visible);
		return () => {
			clearInterval(timer);
			document.removeEventListener('visibilitychange', visible);
		};
	});

	async function unpair() {
		unpairing = 'busy';
		unpairError = null;
		try {
			await api.unpair();
			unpairing = 'no';
			await refresh();
		} catch (e) {
			unpairError = errorText(e);
			unpairing = 'asking';
		}
	}

	async function signOut() {
		signingOut = true;
		try {
			await api.logout();
			signedOut(null);
		} catch (e) {
			error = errorText(e);
		} finally {
			signingOut = false;
		}
	}
</script>

<svelte:head>
	<title>{connector ? `${connector.name} · Rollcall Connector` : 'Rollcall Connector'}</title>
</svelte:head>

<div class="mx-auto max-w-2xl px-4 py-8">
	<header class="mb-6 flex items-center justify-between gap-4">
		<div class="flex min-w-0 items-center gap-3">
			<img src="/favicon.svg" alt="" width="40" height="40" class="size-10" />
			<div class="min-w-0">
				<p class="eyebrow">Rollcall Connector</p>
				{#if screen === 'main' && connector}
					<h1 class="truncate text-lg font-bold tracking-tight" tabindex="-1">{connector.name}</h1>
				{/if}
			</div>
		</div>
		{#if screen === 'main' && !local}
			<button type="button" class="btn-outline shrink-0" disabled={signingOut} onclick={signOut}>
				Sign out
			</button>
		{/if}
	</header>

	<main class="space-y-4">
		{#if screen === 'loading'}
			<p class="text-sm text-slate-600 dark:text-slate-400" role="status">Loading</p>
		{:else if screen === 'failed'}
			<h1 class="text-lg font-semibold" tabindex="-1">The page couldn't load</h1>
			<Message kind="error">{error}</Message>
			<button type="button" class="btn-outline" onclick={() => start()}>Try again</button>
		{:else if screen === 'closed'}
			<h1 class="text-lg font-semibold" tabindex="-1">Open this page from the icon</h1>
			<Message>
				Choose Open Rollcall Connector from the Rollcall Connector icon, near the clock on the
				taskbar. You can close this tab.
			</Message>
		{:else if screen === 'setup'}
			<Setup ondone={enter} />
		{:else if screen === 'login'}
			<Login ondone={enter} notice={loginNotice} />
		{:else}
			{#if error}<Message kind="error">{error}</Message>{/if}
			{#if connector}
				<section class="card space-y-4">
					<h2 class="font-semibold">Rollcall</h2>
					<Status status={connector.status} />
					{#if paired}
						<div class="space-y-3 border-t border-line-soft pt-4 text-sm">
							{#if connector.address}
								<p>
									Paired with
									<span class="font-mono break-all">{connector.address}</span>
								</p>
							{/if}
							{#if connector.status.state === 'removed' || connector.status.state === 'needs_update'}
								<p class="text-slate-600 dark:text-slate-400">
									To pair it again, unpair it here, then enter a new pairing code from Rollcall.
								</p>
							{/if}
							{#if unpairing === 'no'}
								<button
									type="button"
									class="btn-outline"
									onclick={() => {
										unpairing = 'asking';
										unpairError = null;
									}}
								>
									Unpair
								</button>
							{:else}
								<div class="space-y-3 rounded-xl bg-raised p-3">
									<p>
										Unpair this Rollcall Connector? It stops connecting to Rollcall and forgets its
										key. Its list of printers is kept. Remove it in Rollcall too.
										{#if connector.slices?.waiting}
											{connector.slices.waiting === 1
												? 'The slice that is still waiting is dropped.'
												: `The ${connector.slices.waiting} slices that are still waiting are dropped.`}
										{/if}
									</p>
									{#if unpairError}<Message kind="error">{unpairError}</Message>{/if}
									<div class="flex flex-wrap gap-2">
										<button
											type="button"
											class="btn-primary"
											disabled={unpairing === 'busy'}
											onclick={unpair}
										>
											Yes, unpair
										</button>
										<button
											type="button"
											class="btn-outline"
											disabled={unpairing === 'busy'}
											onclick={() => (unpairing = 'no')}
										>
											Cancel
										</button>
									</div>
								</div>
							{/if}
						</div>
					{:else}
						<div class="border-t border-line-soft pt-4">
							<Pair trust={connector.trust} onpaired={refresh} />
						</div>
					{/if}
				</section>

				<Printers
					list={connector.list}
					suggestions={connector.suggestions}
					{local}
					onchange={refresh}
				/>

				{#if connector.slices && paired}
					<Slices slices={connector.slices} onchange={refresh} />
				{/if}

				<Settings name={connector.name} password={!local} onchange={refresh} />

				<p class="text-center text-xs text-slate-500 dark:text-slate-400">
					Version {connector.version}
				</p>
			{/if}
		{/if}
	</main>
</div>
