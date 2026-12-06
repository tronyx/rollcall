<script lang="ts">
	import { resolve } from '$app/paths';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { BackupFile, BackupSettings, Restored } from '#lib/api/types.ts';
	import { session } from '#lib/state/session.svelte.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { onMount } from 'svelte';

	let settings = $state<BackupSettings | null>(null);
	let folder = $state('');
	let backups = $state<BackupFile[]>([]);

	// The backup being confirmed for restoring or deleting, by name; "upload"
	// for the chosen file.
	let restoreName = $state<string | null>(null);
	let deleteName = $state<string | null>(null);
	let upload = $state<File | null>(null);
	let fileInput = $state<HTMLInputElement | null>(null);

	let busy = $state(false);
	let working = $state<string | null>(null);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	async function load() {
		const o = await api.backups();
		settings = o.settings;
		folder = o.folder;
		backups = o.backups;
	}

	onMount(async () => {
		try {
			await load();
		} catch (e) {
			error = message(e, 'Could not load the backups.');
		}
	});

	async function run(what: string, action: () => Promise<void>, fallback: string) {
		busy = true;
		working = what;
		error = null;
		notice = null;
		try {
			await action();
		} catch (e) {
			error = message(e, fallback);
		} finally {
			busy = false;
			working = null;
		}
	}

	const saveSettings = (e: SubmitEvent) => {
		e.preventDefault();
		if (!settings) return;
		const s = settings;
		return run(
			'save',
			async () => {
				settings = await api.updateBackupSettings({
					enabled: s.enabled,
					interval_hours: Number(s.interval_hours),
					keep: Number(s.keep)
				});
				notice = 'Saved.';
			},
			'Could not save.'
		);
	};

	const backUpNow = () =>
		run(
			'backup',
			async () => {
				const file = await api.createBackup();
				await load();
				notice = `Backed up to ${file.name}.`;
			},
			'Could not back up.'
		);

	const remove = (name: string) =>
		run(
			'delete',
			async () => {
				await api.deleteBackup(name);
				backups = backups.filter((b) => b.name !== name);
				deleteName = null;
			},
			'Could not delete the backup.'
		);

	/** After a restore everyone is signed out, so back to the login page. */
	function restored(r: Restored) {
		session.user = null;
		const when = encodeURIComponent(dateTime(r.created_at));
		window.location.assign(`${resolve('/login')}?restored=${when}`);
	}

	// A backup whose saved secrets this server's SECRET_KEY can't read: the
	// one refused, so it can be restored without them.
	let lockedOut = $state<string | null>(null);

	async function restoring(what: string, action: () => Promise<Restored>) {
		lockedOut = null;
		try {
			restored(await action());
		} catch (e) {
			if (e instanceof ApiError && e.status === 409 && e.message.includes('SECRET_KEY'))
				lockedOut = what;
			throw e;
		}
	}

	const restore = (name: string, withoutSecrets = false) =>
		run(
			'restore',
			() => restoring(name, () => api.restoreBackup(name, withoutSecrets)),
			'Could not restore.'
		);

	const restoreFile = (withoutSecrets = false) =>
		run(
			'restore',
			async () => {
				const file = upload;
				if (file) await restoring('upload', () => api.restoreUpload(file, withoutSecrets));
			},
			'Could not restore that file.'
		);

	function size(bytes: number): string {
		if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
		return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
	}

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const button =
		'rounded-lg px-3 py-1.5 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:ring-slate-700 dark:hover:bg-slate-800';
	const primary =
		'rounded-lg bg-orange-700 px-3 py-1.5 text-sm font-semibold text-white disabled:opacity-50';
	const danger =
		'rounded-lg bg-red-600 px-3 py-1.5 text-sm font-medium text-white disabled:opacity-50';
	const warning = 'text-xs text-red-700 dark:text-red-300';
</script>

<div class="flex flex-wrap items-center justify-between gap-2">
	<h2 class="font-semibold">Backups</h2>
	{#if settings}
		<button type="button" class={button} disabled={busy} onclick={backUpNow}>
			{working === 'backup' ? 'Backing up…' : 'Back up now'}
		</button>
	{/if}
</div>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	A backup holds every account, spool, setting and photo. It restores on any database Rollcall
	supports, so it's also how you move to another one. Saved passwords and tokens are in it only when
	the server has a <code>SECRET_KEY</code>, and then encrypted: restoring needs the same key.
</p>

{#if settings}
	<form onsubmit={saveSettings} class="mt-3 flex flex-wrap items-end gap-3">
		<label class="flex items-center gap-2 py-2">
			<input type="checkbox" bind:checked={settings.enabled} class="size-4 accent-orange-600" />
			<span class="text-sm font-medium">Back up automatically</span>
		</label>
		<label class="w-32">
			<span class={label}>Every (hours)</span>
			<input
				type="number"
				inputmode="numeric"
				min="1"
				max="720"
				step="1"
				required
				bind:value={settings.interval_hours}
				disabled={!settings.enabled}
				class={input}
			/>
		</label>
		<label class="w-32">
			<span class={label}>Keep the last</span>
			<input
				type="number"
				inputmode="numeric"
				min="1"
				max="365"
				step="1"
				required
				bind:value={settings.keep}
				class={input}
			/>
		</label>
		<button type="submit" disabled={busy} class={primary}>Save</button>
	</form>
	<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
		Saved on the server in <code class="break-all">{folder}</code>.
		{#if settings.last_backup_at}The last one was made {dateTime(settings.last_backup_at)}.{/if}
	</p>
	{#if settings.last_error}
		<Notice kind="warning" class="mt-2">
			The automatic backup has been failing{settings.last_error_at
				? ` since ${dateTime(settings.last_error_at)}`
				: ''}: {settings.last_error}
		</Notice>
	{/if}
{/if}

{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{notice}
	</p>{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
{#if lockedOut}
	<div class="mt-2 flex flex-wrap items-center gap-2">
		<button
			type="button"
			disabled={busy}
			class={danger}
			onclick={() => (lockedOut === 'upload' ? restoreFile(true) : restore(lockedOut!, true))}
		>
			{working === 'restore' ? 'Restoring…' : 'Restore without the saved secrets'}
		</button>
		<button type="button" class={button} onclick={() => (lockedOut = null)}>Cancel</button>
	</div>
{/if}

{#if settings}
	{#if backups.length}
		<ul class="mt-3 divide-y divide-slate-200 text-sm dark:divide-slate-800">
			{#each backups as b (b.name)}
				<li class="py-2">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="min-w-0">
							<div class="font-medium">{dateTime(b.created_at)}</div>
							<div class="text-xs break-all text-slate-500 dark:text-slate-400">
								{b.name} · {size(b.size_bytes)}
							</div>
						</div>
						{#if restoreName === b.name}
							<span class="flex flex-wrap items-center gap-2">
								<span class={warning}>
									Replace everything with this backup? Everyone is signed out.
								</span>
								<button
									type="button"
									disabled={busy}
									class={danger}
									onclick={() => restore(b.name)}
								>
									{working === 'restore' ? 'Restoring…' : 'Restore'}
								</button>
								<button type="button" class={button} onclick={() => (restoreName = null)}>
									Cancel
								</button>
							</span>
						{:else if deleteName === b.name}
							<span class="flex flex-wrap items-center gap-2">
								<span class="text-xs">Delete this backup?</span>
								<button type="button" disabled={busy} class={danger} onclick={() => remove(b.name)}>
									Delete
								</button>
								<button type="button" class={button} onclick={() => (deleteName = null)}>
									Keep
								</button>
							</span>
						{:else}
							<span class="flex flex-wrap gap-2">
								<a href={api.backupUrl(b.name)} download class={button}>Download</a>
								<button
									type="button"
									class={button}
									onclick={() => {
										restoreName = b.name;
										deleteName = null;
									}}
								>
									Restore
								</button>
								<button
									type="button"
									class={button}
									onclick={() => {
										deleteName = b.name;
										restoreName = null;
									}}
								>
									Delete
								</button>
							</span>
						{/if}
					</div>
				</li>
			{/each}
		</ul>
	{:else}
		<p class="mt-3 text-sm text-slate-500 dark:text-slate-400">No backups yet.</p>
	{/if}

	<div class="mt-4 rounded-xl bg-slate-50 p-3 dark:bg-slate-800/50">
		<label class="block">
			<span class={label}>Restore from a backup file</span>
			<input
				bind:this={fileInput}
				type="file"
				accept=".zip,application/zip"
				onchange={(e) => {
					upload = (e.currentTarget as HTMLInputElement).files?.[0] ?? null;
					restoreName = upload ? 'upload' : null;
				}}
				class="mt-1 block w-full text-sm file:mr-3 file:rounded-lg file:border-0 file:bg-white file:px-3 file:py-1.5 file:text-sm file:font-medium file:ring-1 file:ring-slate-300 dark:file:bg-slate-800 dark:file:text-slate-100 dark:file:ring-slate-700"
			/>
		</label>
		{#if upload && restoreName === 'upload'}
			<div class="mt-2 flex flex-wrap items-center gap-2">
				<span class={warning}>
					Replace everything with {upload.name}? Everyone is signed out.
				</span>
				<button type="button" disabled={busy} class={danger} onclick={() => restoreFile()}>
					{working === 'restore' ? 'Restoring…' : 'Restore'}
				</button>
				<button
					type="button"
					class={button}
					onclick={() => {
						upload = null;
						restoreName = null;
						if (fileInput) fileInput.value = '';
					}}
				>
					Cancel
				</button>
			</div>
		{/if}
	</div>
{/if}
