<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { copyText } from '#lib/util/clipboard.ts';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewSpoolmanToken, SpoolmanClient, SpoolmanToken } from '#lib/api/types.ts';
	import { dateTime, dayOf } from '#lib/util/format.ts';
	import { TOKEN_LIFETIMES, expiryNote, tokenExpired } from '#lib/util/auth.ts';
	import { moonrakerConfig, spoolmanServer } from '#lib/util/spoolman.ts';
	import { viewOnly } from '#lib/state/session.svelte.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';

	const uid = $props.id();

	// The printers and apps that speak Spoolman's API. They all get the same
	// kind of address; which one it's for decides the setup steps shown.
	const CLIENTS: { id: SpoolmanClient; label: string }[] = [
		{ id: 'klipper', label: 'Klipper (Moonraker, Mainsail, Fluidd)' },
		{ id: 'snapmaker_u1', label: 'Snapmaker U1 (Extended Firmware)' },
		{ id: 'spoolpainter', label: 'SpoolPainter (Android)' },
		{ id: 'spoolsense', label: 'SpoolSense (iPhone app, scanner)' },
		{ id: 'other', label: 'Something else' }
	];
	const clientLabel = (c: SpoolmanClient | null | undefined) =>
		CLIENTS.find((x) => x.id === c)?.label ?? 'Not set';

	let tokens = $state<SpoolmanToken[]>([]);
	let name = $state('');
	let client = $state<SpoolmanClient | ''>('');
	let days = $state(0);
	let created = $state<NewSpoolmanToken | null>(null);
	let copied = $state<string | null>(null);
	let confirmToken = $state<string | null>(null);
	let stepsFor = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	unsaved(() => !!name.trim(), 'the new Spoolman address');

	// The address has the token in it, so it can only be shown when the
	// token is made.
	const server = $derived(
		created ? spoolmanServer(page.url.origin, resolve('/'), created.secret) : ''
	);
	const moonraker = $derived(server ? moonrakerConfig(server) : '');

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	onMount(async () => {
		try {
			tokens = await api.spoolmanTokens();
		} catch (e) {
			error = message(e, 'Could not load your Spoolman addresses.');
		}
	});

	async function create(e: SubmitEvent) {
		e.preventDefault();
		if (!name.trim() || !client) return;
		busy = true;
		error = null;
		try {
			created = await api.createSpoolmanToken(name.trim(), client, days);
			tokens = [...tokens, created];
			name = '';
			client = '';
			days = 0;
			copied = null;
		} catch (err) {
			error = message(err, 'Could not make the address.');
		} finally {
			busy = false;
		}
	}

	async function remove(id: string) {
		busy = true;
		error = null;
		try {
			await api.deleteSpoolmanToken(id);
			tokens = tokens.filter((t) => t.id !== id);
			if (created?.id === id) created = null;
			if (stepsFor === id) stepsFor = null;
			confirmToken = null;
		} catch (err) {
			error = message(err, 'Could not delete the address.');
		} finally {
			busy = false;
		}
	}

	async function copy(what: string, text: string) {
		copied = (await copyText(text)) ? what : `${what}-failed`;
	}

	const code =
		'block min-w-0 flex-1 overflow-x-auto rounded bg-white px-2 py-1 text-xs whitespace-pre select-all dark:bg-slate-900';
</script>

<!-- How to set up one printer or app. With the address (just made), the
     Klipper lines hold it and can be copied; later they say where it goes. -->
{#snippet steps(c: SpoolmanClient | null | undefined, withAddress: boolean)}
	{#if c === 'snapmaker_u1'}
		<p class="text-xs">
			In the firmware's settings, under Integrations, set Spoolman Integration to Enabled and paste
			the address as the Spoolman URL. The U1 then links its NFC cards to your spools.
		</p>
	{:else if c === 'klipper'}
		<p class="text-xs">
			Add these lines to <code>moonraker.conf</code>, then restart Moonraker. The filament each
			print uses comes off the spool you pick in Mainsail or Fluidd.
		</p>
		{#if withAddress}
			<div class="flex gap-2">
				<code class={code}>{moonraker}</code>
				<button
					type="button"
					class="btn-outline shrink-0 self-start"
					onclick={() => copy('conf', moonraker)}
				>
					{copied === 'conf'
						? 'Copied'
						: copied === 'conf-failed'
							? 'Select it to copy'
							: 'Copy the lines'}
				</button>
			</div>
		{:else}
			<code class={code}>{moonrakerConfig('<the address>')}</code>
		{/if}
	{:else if c === 'spoolpainter'}
		<p class="text-xs">
			Paste the address as SpoolPainter's Spoolman server. It lists your spools and writes NFC tags
			for them. Add new spools in Rollcall.
		</p>
	{:else if c === 'spoolsense'}
		<p class="text-xs">
			Paste the address as the Spoolman URL in the SpoolSense app's settings, or as the Spoolman
			server in the middleware's <code>config.yaml</code>. It finds your spools by their NFC tags
			and links new ones. Add new spools in Rollcall: SpoolSense can't make them here.
		</p>
	{:else}
		<p class="text-xs">Paste the address where the printer or app asks for a Spoolman server.</p>
	{/if}
{/snippet}

<h2 class="mb-1 font-semibold">Apps and printers</h2>
<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
	Printers and apps that work with a Spoolman server can use Rollcall in its place: Klipper (through
	Moonraker, with Mainsail or Fluidd), the Snapmaker U1 with the Extended Firmware, the SpoolPainter
	Android app and SpoolSense. They see your spools, take off the filament prints use, and link NFC
	tags. Each gets an address with a secret in it, which works only for this and acts as your
	account.
</p>

{#if created}
	<div class="mb-4 space-y-2 rounded-lg p-3 text-sm {NOTICE_TINT}" role="status">
		<p class="flex items-start gap-2">
			<NoticeIcon kind="success" class="mt-px" />
			<span>
				Copy the address for <strong>{created.name}</strong> now. It won't be shown again.
			</span>
		</p>
		<p class="text-xs font-semibold">Address</p>
		<div class="flex gap-2">
			<code class={code}>{server}</code>
			<button
				type="button"
				class="btn-outline shrink-0 self-start"
				onclick={() => copy('url', server)}
			>
				{copied === 'url'
					? 'Copied'
					: copied === 'url-failed'
						? 'Select it to copy'
						: 'Copy address'}
			</button>
		</div>
		<p class="pt-1 text-xs font-semibold">{clientLabel(created.client)}</p>
		{@render steps(created.client, true)}
	</div>
{/if}

{#if tokens.length}
	<ul class="mb-4 divide-y divide-slate-200 text-sm dark:divide-line-soft">
		{#each tokens as t (t.id)}
			<li class="py-2">
				<div class="flex flex-wrap items-center justify-between gap-2">
					<div class="min-w-0">
						<div class="font-medium">
							{t.name}
							{#if tokenExpired(t)}<span
									class="ml-1 rounded-full bg-red-100 px-2 py-0.5 text-xs font-medium text-red-800 dark:bg-red-950 dark:text-red-200"
								>
									Expired
								</span>{/if}
						</div>
						<div class="text-xs text-slate-500 dark:text-slate-400">
							{clientLabel(t.client)} ·
							{t.last_used_at ? `Last used ${dateTime(t.last_used_at)}` : 'Not used yet'}
							{#if expiryNote(t, dayOf)}· {expiryNote(t, dayOf)}{/if}
						</div>
					</div>
					{#if confirmToken === t.id}
						<ConfirmInline
							{busy}
							onconfirm={() => remove(t.id)}
							oncancel={() => (confirmToken = null)}
						/>
					{:else}
						<div class="flex gap-2">
							<button
								type="button"
								class="btn-outline"
								aria-expanded={stepsFor === t.id}
								aria-controls="{uid}-steps-{t.id}"
								onclick={() => (stepsFor = stepsFor === t.id ? null : t.id)}
							>
								Setup steps
							</button>
							<button type="button" class="btn-outline" onclick={() => (confirmToken = t.id)}>
								Delete
							</button>
						</div>
					{/if}
				</div>
				{#if stepsFor === t.id}
					<div
						id="{uid}-steps-{t.id}"
						class="mt-2 space-y-2 rounded-lg bg-slate-50 p-3 dark:bg-slate-900/50"
					>
						<p class="text-xs text-slate-500 dark:text-slate-400">
							The address was shown once, when it was made. Lost it? Delete this one and make
							another.
						</p>
						{@render steps(t.client, false)}
					</div>
				{/if}
			</li>
		{/each}
	</ul>
{/if}

{#if viewOnly()}
	<p class="text-sm text-slate-600 dark:text-slate-300">
		Your account is view only, so it can't make an address. You can delete the ones you made before.
	</p>
{:else}
	<form onsubmit={create} class="space-y-2">
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-spoolman-client" class="field-label">For</label>
				<Help id="spoolman.client" label="For" />
			</span>
			<select id="{uid}-spoolman-client" bind:value={client} class="field mt-1 w-full">
				<option value="" disabled>Pick the printer or app</option>
				{#each CLIENTS as c (c.id)}
					<option value={c.id}>{c.label}</option>
				{/each}
			</select>
		</div>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-spoolman-name" class="field-label">Name (for your list)</label>
				<Help id="spoolman.name" label="Name" />
			</span>
			<input
				id="{uid}-spoolman-name"
				type="text"
				bind:value={name}
				placeholder="Voron 2.4"
				class="field mt-1 w-full"
			/>
		</div>
		<label class="block">
			<span class="field-label">It lasts</span>
			<select bind:value={days} class="field mt-1 w-full">
				{#each TOKEN_LIFETIMES as l (l.days)}<option value={l.days}>{l.label}</option>{/each}
			</select>
		</label>
		<p class="text-xs text-slate-500 dark:text-slate-400">
			You paste the address Rollcall makes into the printer or app.
			{days > 0
				? 'After its last day it stops working, and you make a new one.'
				: 'It works until you delete it or change your password.'}
			Delete one and that printer or app stops reaching Rollcall.
		</p>
		<button type="submit" disabled={busy || !name.trim() || !client} class="btn-primary">
			Make an address
		</button>
	</form>
{/if}

<div class="mt-4 space-y-1 text-xs text-slate-500 dark:text-slate-400">
	<p>
		A spool loaded in a printer that Rollcall is connected to (Printers › Connection) isn't charged
		again from Spoolman reports: Rollcall logs that printer's prints itself.
	</p>
	<p>
		Rollcall has the parts of Spoolman's API these use: spools, filaments and brands, filament use,
		NFC tags. It doesn't add or change spools, filaments or brands from a printer or app, and it
		isn't for Spoolman's Home Assistant integration.
		<a
			href="https://docs.rollcallapp.dev/printers/#-spoolman-api"
			target="_blank"
			rel="noopener"
			class="font-semibold text-accent-700 dark:text-accent-400"
		>
			More about it
		</a>
	</p>
</div>

{#if error}<p class="mt-3 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
