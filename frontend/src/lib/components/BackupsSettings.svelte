<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { resolve } from '$app/paths';
	import BackupPasswordSettings from '#lib/components/BackupPasswordSettings.svelte';
	import BackupRemoteSettings from '#lib/components/BackupRemoteSettings.svelte';
	import JobProgress from '#lib/components/JobProgress.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		BackupCheck,
		BackupFile,
		BackupRemote,
		BackupSettings,
		Job,
		Restored
	} from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { session } from '#lib/state/session.svelte.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { isRunning, jobProblem } from '#lib/util/jobs.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let settings = $state<BackupSettings | null>(null);
	let folder = $state('');
	let backups = $state<BackupFile[]>([]);
	let remote = $state<BackupRemote | null>(null);

	// The backup being confirmed for restoring or deleting, by name; UPLOAD
	// for the chosen file (no backup has that name: they all end in .zip or
	// .zip.enc).
	const UPLOAD = 'upload';
	let restoreName = $state<string | null>(null);
	let deleteName = $state<string | null>(null);
	let upload = $state<File | null>(null);
	let fileInput = $state<HTMLInputElement | null>(null);

	let busy = $state(false);
	let working = $state<string | null>(null);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	// The backup and the check that are running, if any. `checkName` is the
	// backup being checked, or null for a check that was found running when
	// the page opened.
	let backupJob = $state<Job<BackupFile> | null>(null);
	let checkJob = $state<Job<BackupCheck> | null>(null);
	let checkName = $state<string | null>(null);

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	// The schedule's fields, as last loaded or saved.
	const schedule = (s: BackupSettings) => ({
		enabled: s.enabled,
		interval_hours: s.interval_hours,
		keep: s.keep,
		check_after: s.check_after !== false
	});
	let savedSchedule: unknown = null;
	unsaved(() => !!settings && changed(schedule(settings), savedSchedule), 'the backup schedule');

	async function load() {
		const o = await api.backups();
		settings = o.settings;
		savedSchedule = schedule(o.settings);
		folder = o.folder;
		backups = o.backups;
		remote = o.remote;
	}

	/**
	 * What changes without this page: the list and how the last backup and
	 * copy went. What is being typed into the forms stays.
	 */
	async function refresh() {
		try {
			const o = await api.backups();
			backups = o.backups;
			remote = o.remote;
			if (settings)
				settings = {
					...settings,
					last_backup_at: o.settings.last_backup_at,
					last_error: o.settings.last_error,
					last_error_at: o.settings.last_error_at,
					password_set: o.settings.password_set
				};
		} catch {
			// The next change asks again.
		}
	}

	/** A backup or check started earlier, or in another tab, shows here too. */
	async function pickUp() {
		try {
			const [making, checking] = await Promise.all([api.jobs('backup'), api.jobs('backup_check')]);
			backupJob ??= (making.find(isRunning) as Job<BackupFile> | undefined) ?? null;
			checkJob ??= (checking.find(isRunning) as Job<BackupCheck> | undefined) ?? null;
		} catch {
			// Only what is running is missing; the page works without it.
		}
	}

	onMount(() => {
		void (async () => {
			try {
				await load();
				await pickUp();
			} catch (e) {
				error = message(e, 'Could not load the backups.');
			}
		})();
		return onLiveChange(['backups'], refresh);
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
				const next = await api.updateBackupSettings({
					enabled: s.enabled,
					interval_hours: Number(s.interval_hours),
					keep: Number(s.keep),
					check_after: s.check_after !== false
				});
				settings = next;
				savedSchedule = schedule(next);
				notice = 'Saved.';
			},
			'Could not save.'
		);
	};

	const backUpNow = () =>
		run(
			'backup',
			async () => {
				backupJob = await api.createBackup();
			},
			'Could not back up.'
		);

	async function backedUp(job: Job) {
		backupJob = null;
		await refresh();
		const made = (job as Job<BackupFile>).result;
		const problem = jobProblem(job);
		if (problem) error = problem;
		else notice = made ? `Backed up to ${made.name}.` : 'Backed up.';
	}

	async function checked(job: Job) {
		checkJob = null;
		checkName = null;
		await refresh();
		const found = (job as Job<BackupCheck>).result;
		const problem = jobProblem(job);
		if (problem) error = problem;
		else if (found && !found.ok)
			error = `This backup can't be restored: ${found.detail ?? 'the check failed.'}`;
		else notice = 'Checked. This backup can be restored.';
	}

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

	/** A restore or a check of one backup, and what it is tried with. */
	interface Attempt {
		what: 'restore' | 'check';
		/** The backup's name, or UPLOAD for the chosen file. */
		name: string;
		password?: string;
		withoutSecrets?: boolean;
	}

	// A backup whose saved secrets this server's SECRET_KEY can't read: the
	// attempt refused, so it can be made again without them.
	let lockedOut = $state<Attempt | null>(null);
	// A protected backup the saved password doesn't open: the attempt that
	// was refused, asked again with the password typed here.
	let asking = $state<(Attempt & { wrong: boolean }) | null>(null);
	let askOpen = $state(false);
	let typed = $state('');

	async function attempted(a: Attempt) {
		if (a.what === 'check') {
			checkJob = await api.checkBackup(a.name, a.password);
			checkName = a.name;
		} else if (a.name !== UPLOAD) {
			restored(await api.restoreBackup(a.name, a.withoutSecrets, a.password));
		} else if (upload) {
			restored(await api.restoreUpload(upload, a.withoutSecrets, a.password));
		}
	}

	const attempt = (a: Attempt) =>
		run(
			a.what,
			async () => {
				lockedOut = null;
				try {
					await attempted(a);
				} catch (e) {
					if (e instanceof ApiError && e.code === 'backup_password') {
						asking = { ...a, wrong: e.data?.wrong === true };
						typed = '';
						askOpen = true;
						return;
					}
					if (
						a.what === 'restore' &&
						e instanceof ApiError &&
						e.status === 409 &&
						e.message.includes('SECRET_KEY')
					)
						lockedOut = a;
					throw e;
				}
			},
			a.what === 'check' ? 'Could not check the backup.' : 'Could not restore.'
		);

	const withPassword = (e: SubmitEvent) => {
		e.preventDefault();
		const a = asking;
		if (!a || !typed) return;
		askOpen = false;
		asking = null;
		void attempt({ what: a.what, name: a.name, withoutSecrets: a.withoutSecrets, password: typed });
	};

	function size(bytes: number): string {
		if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
		return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
	}

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-line-strong';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const button =
		'rounded-lg px-3 py-1.5 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:ring-line-strong dark:hover:bg-slate-800';
	const primary = 'btn-primary px-3 py-1.5';
	const danger =
		'rounded-lg bg-red-600 px-3 py-1.5 text-sm font-medium text-white disabled:opacity-50';
	const warning = 'text-xs text-red-700 dark:text-red-300';
	const part = 'mt-5 border-t border-slate-200 pt-4 dark:border-line-soft';
</script>

<div class="flex flex-wrap items-center justify-between gap-2">
	<h2 class="font-semibold">Backups</h2>
	{#if settings}
		<button type="button" class={button} disabled={busy || backupJob !== null} onclick={backUpNow}>
			{backupJob ? 'Backing up…' : 'Back up now'}
		</button>
	{/if}
</div>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	A backup holds every account, spool, setting and photo. It restores on any database Rollcall
	supports, so it's also how you move to another one. Saved passwords and tokens are in it only when
	the server has a <code>SECRET_KEY</code>, and then encrypted: restoring needs the same key.
</p>

{#if settings}
	<form onsubmit={saveSettings} class="mt-3 space-y-2">
		<div class="flex flex-wrap items-end gap-3">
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
			<div class="w-32">
				<span class="flex items-center gap-1">
					<label for="{uid}-backups-keep" class={label}>Keep the last</label>
					<Help id="backups.keep" label="Keep the last" />
				</span>
				<input
					id="{uid}-backups-keep"
					type="number"
					inputmode="numeric"
					min="1"
					max="365"
					step="1"
					required
					bind:value={settings.keep}
					class={input}
				/>
			</div>
		</div>
		<label class="flex items-start gap-2 text-sm">
			<input
				type="checkbox"
				class="mt-0.5 size-4 accent-orange-600"
				bind:checked={
					() => settings?.check_after !== false,
					(on) => {
						if (settings) settings.check_after = on;
					}
				}
			/>
			<span>
				Check each backup after it is made
				<span class="block text-xs text-slate-500 dark:text-slate-400">
					Rollcall reads the new backup back and restores it into an empty database on the side, so
					a backup that can't be restored is found now and not on the day you need it. Nothing you
					have is touched.
				</span>
			</span>
		</label>
		<button type="submit" disabled={busy} class={primary}>Save</button>
	</form>
	<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
		Saved on the server in <code class="break-all">{folder}</code>.
		{#if settings.last_backup_at}The last one was made {dateTime(settings.last_backup_at)}.{/if}
	</p>
	{#if settings.last_error}
		<Notice kind="warning" class="mt-2">
			Backups have been failing{settings.last_error_at
				? ` since ${dateTime(settings.last_error_at)}`
				: ''}: {settings.last_error}
		</Notice>
	{/if}
{/if}

{#if backupJob}
	<JobProgress bind:job={backupJob} onend={backedUp} class="mt-3" />
{/if}
{#if checkJob && !backups.some((b) => b.name === checkName)}
	<JobProgress bind:job={checkJob} onend={checked} class="mt-3" />
{/if}

{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{notice}
	</p>{/if}
{#if error}<p class="mt-2 text-sm break-words text-red-600 dark:text-red-400" role="alert">
		{error}
	</p>{/if}
{#if lockedOut}
	<div class="mt-2 flex flex-wrap items-center gap-2">
		<button
			type="button"
			disabled={busy}
			class={danger}
			onclick={() => lockedOut && attempt({ ...lockedOut, withoutSecrets: true })}
		>
			{working === 'restore' ? 'Restoring…' : 'Restore without the saved secrets'}
		</button>
		<button type="button" class={button} onclick={() => (lockedOut = null)}>Cancel</button>
	</div>
{/if}

{#if settings}
	{#if backups.length}
		<ul class="mt-3 divide-y divide-slate-200 text-sm dark:divide-line-soft">
			{#each backups as b (b.name)}
				<li class="py-2">
					<div class="flex flex-wrap items-center justify-between gap-2">
						<div class="min-w-0">
							<div class="font-medium">
								{dateTime(b.created_at)}
								{#if b.encrypted}
									<span
										class="ml-1 rounded-full bg-slate-200 px-2 py-0.5 text-xs font-medium text-slate-700 dark:bg-slate-700 dark:text-slate-200"
									>
										Protected
									</span>
								{/if}
							</div>
							<div class="text-xs break-all text-slate-500 dark:text-slate-400">
								{b.name} · {size(b.size_bytes)}
							</div>
							{#if b.check?.ok}
								<div class="text-xs text-emerald-700 dark:text-emerald-400">
									Checked {dateTime(b.check.checked_at)}: it can be restored.
									{#if b.check.detail}<span class="text-slate-500 dark:text-slate-400">
											{b.check.detail}
										</span>{/if}
								</div>
							{:else if b.check}
								<div class="text-xs break-words text-red-700 dark:text-red-300">
									Check failed {dateTime(b.check.checked_at)}: {b.check.detail ??
										"it can't be restored."}
								</div>
							{:else}
								<div class="text-xs text-slate-500 dark:text-slate-400">Not checked yet.</div>
							{/if}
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
									onclick={() => attempt({ what: 'restore', name: b.name })}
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
									disabled={busy || checkJob !== null}
									onclick={() => attempt({ what: 'check', name: b.name })}
								>
									Check
								</button>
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
					{#if checkJob && checkName === b.name}
						<JobProgress bind:job={checkJob} onend={checked} class="mt-2" />
					{/if}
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
				accept=".zip,.enc,application/zip"
				onchange={(e) => {
					upload = (e.currentTarget as HTMLInputElement).files?.[0] ?? null;
					restoreName = upload ? UPLOAD : null;
				}}
				class="mt-1 block w-full text-sm file:mr-3 file:rounded-lg file:border-0 file:bg-white file:px-3 file:py-1.5 file:text-sm file:font-medium file:ring-1 file:ring-slate-300 dark:file:bg-slate-800 dark:file:text-slate-100 dark:file:ring-line-strong"
			/>
		</label>
		{#if upload && restoreName === UPLOAD}
			<div class="mt-2 flex flex-wrap items-center gap-2">
				<span class={warning}>
					Replace everything with {upload.name}? Everyone is signed out.
				</span>
				<button
					type="button"
					disabled={busy}
					class={danger}
					onclick={() => attempt({ what: 'restore', name: UPLOAD })}
				>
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

	<div class={part}><BackupPasswordSettings bind:settings /></div>
	{#if remote}
		<div class={part}><BackupRemoteSettings bind:remote keep={settings.keep} /></div>
	{/if}
{/if}

<Modal bind:open={askOpen} title="This backup needs its password">
	<form onsubmit={withPassword} class="space-y-3">
		<p class="text-sm">
			{#if asking?.wrong}
				That password doesn't open this backup. It needs the one that was set when it was made.
			{:else}
				This backup is protected, and the password saved here isn't the one it was made with. Type
				the password it was made with.
			{/if}
		</p>
		<label class="block">
			<span class={label}>Backup password</span>
			<!-- svelte-ignore a11y_autofocus -->
			<input
				class={input}
				type="password"
				autocomplete="off"
				required
				autofocus
				bind:value={typed}
			/>
		</label>
		<div class="flex flex-wrap justify-end gap-2">
			<button type="button" class={button} onclick={() => (askOpen = false)}>Cancel</button>
			<button type="submit" class={primary} disabled={!typed}>
				{asking?.what === 'check' ? 'Check' : 'Restore'}
			</button>
		</div>
	</form>
</Modal>
