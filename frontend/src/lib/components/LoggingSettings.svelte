<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { LoggingSettings, LogLevel, LogRotation } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let saved = $state<LoggingSettings | null>(null);
	let level = $state<LogLevel>('normal');
	// '' uses the server's default.
	let rotation = $state<LogRotation | ''>('');
	let keep = $state<number | null>(null);

	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	const changed = $derived(
		!!saved &&
			(level !== saved.level ||
				rotation !== (saved.rotation ?? '') ||
				(keep ?? null) !== saved.keep)
	);
	unsaved(() => changed, 'the logging settings');

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	function show(s: LoggingSettings) {
		saved = s;
		level = s.level;
		rotation = s.rotation ?? '';
		keep = s.keep;
	}

	onMount(async () => {
		try {
			show(await api.loggingSettings());
		} catch (e) {
			error = message(e, 'Could not load the logging settings.');
		}
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!saved) return;
		busy = true;
		error = null;
		notice = null;
		try {
			show(
				await api.saveLoggingSettings({
					// Only what changed, so a level doesn't clear files saved before.
					...(level !== saved.level ? { level } : {}),
					...(rotation !== (saved.rotation ?? '') ? { rotation: rotation || null } : {}),
					...((keep ?? null) !== saved.keep ? { keep: keep ?? null } : {})
				})
			);
			notice = 'Saved.';
		} catch (err) {
			error = message(err, 'Could not save.');
		} finally {
			busy = false;
		}
	}

	const levels: { value: LogLevel; title: string; text: string }[] = [
		{ value: 'normal', title: 'Normal', text: 'What Rollcall does, and what goes wrong.' },
		{
			value: 'debug',
			title: 'Debug',
			text: 'Also each request, and the steps of printer connections and other work in the background.'
		},
		{
			value: 'verbose',
			title: 'Verbose',
			text: 'Also what printers and other services send, cut short after 4 KB. The log grows quickly.'
		}
	];
	const name = (l: LogLevel) => levels.find((x) => x.value === l)?.title ?? l;
	const rotations: { value: LogRotation; label: string }[] = [
		{ value: 'hourly', label: 'Every hour' },
		{ value: 'daily', label: 'Every day' },
		{ value: 'weekly', label: 'Every week' }
	];
	const every = (r: LogRotation) => rotations.find((x) => x.value === r)?.label.toLowerCase() ?? r;
</script>

<h2 class="font-semibold">Logging</h2>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	How much Rollcall writes in its log, and how long the log files are kept. The log is where to look
	when something goes wrong, such as a printer that won't connect.
</p>

{#if saved}
	<form onsubmit={save} class="mt-3 space-y-4">
		<fieldset>
			<legend class="flex items-center gap-1">
				<span class="field-label">Level</span>
				<Help id="logging.level" label="Level" />
			</legend>
			<div class="mt-1 grid gap-2 sm:grid-cols-3">
				{#each levels as l (l.value)}
					<label
						class="flex gap-2 rounded-xl p-3 ring-1 {saved.rust_log
							? 'cursor-not-allowed opacity-60'
							: 'cursor-pointer'} {level === l.value
							? 'bg-orange-50 ring-orange-500 dark:bg-orange-950/40'
							: 'ring-slate-300 dark:ring-line-strong'}"
					>
						<input
							type="radio"
							name="{uid}-level"
							value={l.value}
							bind:group={level}
							disabled={saved.rust_log}
							class="mt-1 accent-orange-600"
						/>
						<span>
							<span class="block text-sm font-medium">{l.title}</span>
							<span class="block text-xs text-slate-500 dark:text-slate-400">{l.text}</span>
						</span>
					</label>
				{/each}
			</div>
			<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
				{#if saved.rust_log}
					The server's <code>RUST_LOG</code> is set, so it decides the level. Remove it to pick one here.
				{:else if saved.level_until}
					{name(saved.level)} until {dateTime(saved.level_until)}, then back to {name(
						saved.default_level
					)}.
				{:else}
					A level other than {name(saved.default_level)} lasts a day, or until Rollcall restarts.
				{/if}
			</p>
		</fieldset>

		{#if saved.dir}
			<div class="grid gap-3 sm:grid-cols-2">
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-rotation" class="field-label">Start a new file</label>
						<Help id="logging.rotation" label="Start a new file" />
					</span>
					<select id="{uid}-rotation" bind:value={rotation} class="field mt-1 w-full">
						<option value="">Default ({every(saved.default_rotation)})</option>
						{#each rotations as r (r.value)}
							<option value={r.value}>{r.label}</option>
						{/each}
					</select>
				</div>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-keep" class="field-label">Files to keep</label>
						<Help id="logging.keep" label="Files to keep" />
					</span>
					<input
						id="{uid}-keep"
						type="number"
						min="1"
						max="1000"
						step="1"
						inputmode="numeric"
						bind:value={keep}
						placeholder="{saved.default_keep} (default)"
						class="field mt-1 w-full"
					/>
				</div>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				The files are written to <code>{saved.dir}</code>.
			</p>
		{:else}
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Rollcall logs only to its console, such as <code>docker logs</code>. Set
				<code>LOG_DIR</code> on the server to keep log files too.
			</p>
		{/if}

		<div class="flex flex-wrap gap-2">
			<button type="submit" disabled={busy || !changed} class="btn-primary px-3 py-1.5">
				Save
			</button>
			{#if saved.dir}
				<a href={api.logsUrl()} download class="btn-outline">Download logs</a>
			{/if}
		</div>
	</form>
{/if}
{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{notice}
	</p>{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
