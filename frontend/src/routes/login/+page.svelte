<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import { asset, resolve } from '$app/paths';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { AuthStatus } from '#lib/api/types.ts';
	import { session } from '#lib/state/session.svelte.ts';
	import { askHosting, noteHosting } from '#lib/state/hosting.svelte.ts';
	import { safeNext } from '#lib/util/auth.ts';
	import { onMount } from 'svelte';

	let status = $state<AuthStatus | null>(null);
	let mode = $state<'login' | 'register'>('login');
	let username = $state('');
	let password = $state('');
	let confirm = $state('');
	let setupCode = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	// Set after restoring a backup, which signs everyone out.
	const restored = page.url.searchParams.get('restored');
	const next = $derived(safeNext(page.url.searchParams.get('next'), resolve('/')));
	const setup = $derived(status?.setup_needed ?? false);
	const registering = $derived(setup || mode === 'register');
	// A new install asks for the code Rollcall wrote to its log, so only
	// someone who can read the log can claim it.
	const askCode = $derived(setup && (status?.setup_code_needed ?? false));

	onMount(async () => {
		try {
			status = await api.authStatus();
			if (status.user) {
				noteHosting(status);
				session.user = status.user;
				await goto(next, { replaceState: true });
			}
		} catch (e) {
			error = e instanceof ApiError ? e.message : "Can't reach the Rollcall server.";
		}
	});

	function switchMode(m: 'login' | 'register') {
		mode = m;
		error = null;
		confirm = '';
	}

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		if (registering && password !== confirm) {
			error = "The passwords don't match.";
			return;
		}
		busy = true;
		try {
			const body = { username: username.trim(), password };
			const user = registering
				? await api.register({ ...body, setup_code: askCode ? setupCode.trim() : null })
				: await api.login(body);
			// Whether this Rollcall is hosted is only told to someone signed in,
			// so it is asked now, before any page shows. If that fails, the
			// layout asks once someone is signed in.
			if ((await askHosting()) === 'signed-out') {
				// The server took the sign-in, and the next request came without it.
				// A new account exists by now, the first one included: what is
				// left to do is sign in, not make it again.
				if (registering && status) {
					status = { ...status, setup_needed: false, setup_code_needed: false };
					mode = 'login';
					confirm = '';
				}
				error =
					"You're signed in, but this browser didn't keep the sign-in. Check that cookies are allowed for this site, and that you're using the address Rollcall is set up for.";
				return;
			}
			session.user = user;
			await goto(next, { replaceState: true });
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Something went wrong. Try again.';
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head><title>{registering ? 'Create an account' : 'Sign in'} · Rollcall</title></svelte:head>

<!-- The website's hero beside the form on a wide screen; on a phone the
     logo and headline sit above it. -->
<div
	class="mx-auto mt-8 grid max-w-sm items-center gap-8 sm:mt-16 lg:max-w-5xl lg:grid-cols-[1.1fr_minmax(0,24rem)] lg:gap-16"
>
	<div class="flex flex-col items-center gap-4 text-center lg:items-start lg:text-left">
		<div class="flex items-center gap-3">
			<img src={asset('logo-mark.svg')} alt="" width="48" height="48" class="h-12 w-auto" />
			<span class="text-2xl font-bold tracking-tight">Rollcall</span>
		</div>
		<h1 class="text-3xl font-extrabold tracking-tight sm:text-4xl lg:text-6xl">
			Every spool, <span class="text-accent-gradient">accounted for.</span>
		</h1>
		<p class="hidden max-w-md text-lg text-slate-600 lg:block dark:text-slate-400">
			The filament you own, how much is left on each spool, and the prints you make with it.
		</p>
	</div>

	<div>
		{#if restored}
			<Notice kind="success" class="mb-4">
				Restored the backup from {restored}. Sign in with an account from the backup.
			</Notice>
		{/if}
		{#if status}
			<form onsubmit={submit} class="card space-y-4 p-6 shadow-xl">
				<div>
					<h2 class="font-semibold">
						{setup ? 'Create the admin account' : registering ? 'Create an account' : 'Sign in'}
					</h2>
					{#if setup}
						<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
							This is the first account, so it can manage the others and decide whether people can
							register.
						</p>
					{/if}
				</div>
				{#if askCode}
					<label class="block">
						<span class="field-label">Setup code</span>
						<input
							type="text"
							bind:value={setupCode}
							autocomplete="off"
							autocapitalize="characters"
							spellcheck="false"
							required
							placeholder="XXXX-XXXX-XXXX"
							class="field mt-1 w-full font-mono uppercase"
						/>
						<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
							Rollcall wrote it to its log when it started: run
							<code>docker compose logs rollcall</code>, or look in the service's log. On Windows,
							right-click the Rollcall icon near the clock and choose
							<strong>Show the setup code</strong>.
						</span>
					</label>
				{/if}
				<label class="block">
					<span class="field-label">Username</span>
					<input
						type="text"
						bind:value={username}
						autocomplete="username"
						autocapitalize="none"
						spellcheck="false"
						required
						maxlength="40"
						class="field mt-1 w-full"
					/>
				</label>
				<label class="block">
					<span class="field-label">Password</span>
					<input
						type="password"
						bind:value={password}
						autocomplete={registering ? 'new-password' : 'current-password'}
						required
						minlength={registering ? 12 : undefined}
						class="field mt-1 w-full"
					/>
					{#if registering}
						<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
							At least 12 characters.
						</span>
					{/if}
				</label>
				{#if registering}
					<label class="block">
						<span class="field-label">Password again</span>
						<input
							type="password"
							bind:value={confirm}
							autocomplete="new-password"
							required
							class="field mt-1 w-full"
						/>
					</label>
				{/if}
				{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
				<button type="submit" disabled={busy} class="btn-primary w-full">
					{busy ? 'One moment…' : registering ? 'Create account' : 'Sign in'}
				</button>
			</form>

			{#if !setup}
				<p class="mt-4 text-center text-sm text-slate-600 dark:text-slate-400">
					{#if mode === 'register'}
						Have an account?
						<button
							type="button"
							class="font-medium text-accent-700 hover:underline dark:text-accent-400"
							onclick={() => switchMode('login')}
						>
							Sign in
						</button>
					{:else if status.registration_enabled}
						New here?
						<button
							type="button"
							class="font-medium text-accent-700 hover:underline dark:text-accent-400"
							onclick={() => switchMode('register')}
						>
							Create an account
						</button>
					{:else}
						Need an account? Ask your Rollcall admin.
					{/if}
				</p>
			{/if}
		{:else if error}
			<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>
		{/if}
	</div>
</div>
