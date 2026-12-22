<script lang="ts">
	// The password backups are encrypted with: set, changed or removed.
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { BackupSettings } from '#lib/api/types.ts';
	import Help from './Help.svelte';

	let {
		settings = $bindable()
	}: {
		settings: BackupSettings;
	} = $props();

	const uid = $props.id();
	let open = $state(false);
	let removing = $state(false);
	let password = $state('');
	let again = $state('');
	let kept = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	unsaved(() => open && !!(password || again), 'the backup password');

	const MIN = 8;
	const mismatch = $derived(again.length > 0 && password !== again);
	const ready = $derived(password.length >= MIN && password === again && kept);

	function ask() {
		password = '';
		again = '';
		kept = false;
		error = null;
		notice = null;
		removing = false;
		open = true;
	}

	async function change(to: string, done: string) {
		busy = true;
		error = null;
		notice = null;
		try {
			settings = { ...settings, ...(await api.setBackupPassword(to)) };
			open = false;
			removing = false;
			notice = done;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not save the password.';
		} finally {
			busy = false;
		}
	}

	const save = (e: SubmitEvent) => {
		e.preventDefault();
		if (ready) void change(password, 'Saved. Backups made from now on are encrypted.');
	};

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-line-strong';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const button =
		'rounded-lg px-3 py-1.5 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:ring-line-strong dark:hover:bg-slate-800';
	const primary = 'btn-primary px-3 py-1.5';
</script>

<h3 class="text-sm font-semibold">Password protection</h3>
{#if settings.password_set}
	<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
		New backups are encrypted with the backup password, wherever they are copied. Restoring one
		needs the password it was made with. Without it, a backup can't be opened by anyone, you
		included.
	</p>
	<div class="mt-2 flex flex-wrap items-center gap-2">
		{#if removing}
			<ConfirmInline
				message="Stop encrypting new backups? The ones already made keep their password."
				confirm="Remove the password"
				cancel="Keep it"
				{busy}
				onconfirm={() => change('', 'Removed. New backups are plain zip files again.')}
				oncancel={() => (removing = false)}
			/>
		{:else}
			<button type="button" class={button} onclick={ask}>Change the password…</button>
			<button type="button" class={button} onclick={() => (removing = true)}>Remove</button>
		{/if}
	</div>
{:else}
	<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
		Backups are plain zip files that anyone who gets a copy can read. With a password they are
		encrypted, so a copy is no use without it.
	</p>
	<button type="button" class="{button} mt-2" onclick={ask}>Set a password…</button>
{/if}
{#if notice}
	<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">{notice}</p>
{/if}
{#if error && !open}
	<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>
{/if}

<Modal
	bind:open
	title={settings.password_set ? 'Change the backup password' : 'Set a backup password'}
>
	<form onsubmit={save} class="space-y-3">
		<Notice kind="warning">
			There is no way to get this password back. A backup made with a password you no longer have
			can't be restored. Keep it somewhere safe that isn't this server, like a password manager.
		</Notice>
		<div class="block">
			<span class="flex items-center gap-1">
				<label for="{uid}-backups-password" class={label}>
					Password (at least {MIN} characters)
				</label>
				<Help id="backups.password" label="Backup password" />
			</span>
			<input
				id="{uid}-backups-password"
				class={input}
				type="password"
				autocomplete="new-password"
				minlength={MIN}
				required
				bind:value={password}
			/>
		</div>
		<label class="block">
			<span class={label}>The same password again</span>
			<input
				class={input}
				type="password"
				autocomplete="new-password"
				required
				aria-invalid={mismatch}
				aria-describedby={mismatch ? `${uid}-mismatch` : undefined}
				bind:value={again}
			/>
		</label>
		{#if mismatch}
			<p id="{uid}-mismatch" class="text-xs text-red-600 dark:text-red-400">
				The two don't match yet.
			</p>
		{/if}
		<label class="flex items-start gap-2 text-sm">
			<input type="checkbox" class="mt-0.5 size-4 accent-orange-600" bind:checked={kept} />
			<span>I've saved this password somewhere safe.</span>
		</label>
		{#if settings.password_set}
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Backups already made keep the password they were made with, so keep the old one for as long
				as you keep them.
			</p>
		{/if}
		{#if error}
			<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>
		{/if}
		<div class="flex flex-wrap justify-end gap-2">
			<button type="button" class={button} onclick={() => (open = false)}>Cancel</button>
			<button type="submit" class={primary} disabled={busy || !ready}>
				{busy ? 'Saving…' : 'Save the password'}
			</button>
		</div>
	</form>
</Modal>
