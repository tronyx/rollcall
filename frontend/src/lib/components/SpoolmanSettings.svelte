<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { copyText } from '#lib/util/clipboard.ts';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewSpoolmanToken, SpoolmanToken } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { moonrakerConfig, spoolmanServer } from '#lib/util/spoolman.ts';
	import { viewOnly } from '#lib/state/session.svelte.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';

	const uid = $props.id();

	let tokens = $state<SpoolmanToken[]>([]);
	let name = $state('');
	let created = $state<NewSpoolmanToken | null>(null);
	let copied = $state<string | null>(null);
	let confirmToken = $state<string | null>(null);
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
		if (!name.trim()) return;
		busy = true;
		error = null;
		try {
			created = await api.createSpoolmanToken(name.trim());
			tokens = [...tokens, created];
			name = '';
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

<h2 class="mb-1 font-semibold">Spoolman API</h2>
<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
	Klipper printers (through Moonraker) and the Snapmaker U1 with the Extended Firmware can use
	Rollcall as if it were a Spoolman server. The filament a print uses comes off the spool loaded in
	the printer, and the U1 links its NFC cards to your spools. The SpoolPainter Android app can write
	NFC tags for your spools through it. Each printer or app gets an address with a secret in it,
	which works only for this and acts as your account.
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
		<p class="text-xs">
			<strong>Snapmaker U1 (Extended Firmware):</strong> in the firmware's settings, under Integrations,
			set Spoolman Integration to Enabled and paste the address above as the Spoolman URL.
		</p>
		<p class="text-xs">
			<strong>SpoolPainter (Android):</strong> paste the address above as its Spoolman server. It lists
			your spools and writes NFC tags for them. Add new spools in Rollcall.
		</p>
		<p class="pt-2 text-xs">
			<strong>Klipper (Moonraker):</strong> add these lines to <code>moonraker.conf</code>, then
			restart Moonraker. They hold the same address.
		</p>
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
	</div>
{/if}

{#if tokens.length}
	<ul class="mb-4 divide-y divide-slate-200 text-sm dark:divide-slate-800">
		{#each tokens as t (t.id)}
			<li class="flex flex-wrap items-center justify-between gap-2 py-2">
				<div class="min-w-0">
					<div class="font-medium">{t.name}</div>
					<div class="text-xs text-slate-500 dark:text-slate-400">
						{t.last_used_at ? `Last used ${dateTime(t.last_used_at)}` : 'Not used yet'}
					</div>
				</div>
				{#if confirmToken === t.id}
					<ConfirmInline
						{busy}
						onconfirm={() => remove(t.id)}
						oncancel={() => (confirmToken = null)}
					/>
				{:else}
					<button type="button" class="btn-outline" onclick={() => (confirmToken = t.id)}>
						Delete
					</button>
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
		<p class="text-xs text-slate-500 dark:text-slate-400">
			You paste the address Rollcall makes into the printer. It works until you delete it or change
			your password. Delete one and that printer stops reporting to Rollcall.
		</p>
		<button type="submit" disabled={busy || !name.trim()} class="btn-primary">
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
		Rollcall has the parts of Spoolman's API these printers use: spools, filament use, NFC cards. It
		doesn't add or change filaments or brands from a printer, and it isn't for Spoolman's Home
		Assistant integration.
		<a
			href="https://docs.rollcallapp.dev/printers/#-spoolman-api"
			target="_blank"
			rel="noopener"
			class="font-semibold text-orange-700 dark:text-orange-400"
		>
			More about it
		</a>
	</p>
</div>

{#if error}<p class="mt-3 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
