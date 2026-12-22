<script lang="ts">
	// The S3-compatible storage each backup is copied to after it is made.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { BackupRemote } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { untrack } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		remote = $bindable(),
		keep
	}: {
		remote: BackupRemote;
		/** How many backups are kept, here and there. */
		keep: number;
	} = $props();

	const fill = (r: BackupRemote) => ({
		enabled: r.enabled,
		endpoint: r.endpoint ?? '',
		region: r.region ?? '',
		bucket: r.bucket ?? '',
		prefix: r.prefix ?? '',
		access_key: r.access_key ?? '',
		path_style: r.path_style
	});
	let form = $state(untrack(() => fill(remote)));
	let secretKey = $state('');
	let busy = $state<'save' | 'test' | null>(null);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	// Shown once there is something to show, or when asked for.
	let open = $state(untrack(() => remote.enabled || !!remote.endpoint));
	unsaved(
		() => changed({ ...form, secretKey }, { ...fill(remote), secretKey: '' }),
		'the backup storage'
	);

	async function store() {
		remote = await api.saveBackupRemote({
			enabled: form.enabled,
			endpoint: form.endpoint.trim() || null,
			region: form.region.trim() || null,
			bucket: form.bucket.trim() || null,
			prefix: form.prefix.trim() || null,
			access_key: form.access_key.trim() || null,
			path_style: form.path_style,
			// Left out, the saved one stays.
			...(secretKey ? { secret_key: secretKey } : {})
		});
		form = fill(remote);
		secretKey = '';
	}

	async function run(what: 'save' | 'test', action: () => Promise<void>, fallback: string) {
		busy = what;
		error = null;
		notice = null;
		try {
			await action();
		} catch (e) {
			error = e instanceof ApiError ? e.message : fallback;
		} finally {
			busy = null;
		}
	}

	const save = (e: SubmitEvent) => {
		e.preventDefault();
		return run(
			'save',
			async () => {
				await store();
				notice = remote.enabled
					? 'Saved. The next backup is copied there.'
					: 'Saved. Backups stay on this server.';
			},
			'Could not save.'
		);
	};

	// What is in the form is saved first, so the test tries what you see.
	const test = () =>
		run(
			'test',
			async () => {
				await store();
				const { backups } = await api.testBackupRemote();
				notice =
					backups === 0
						? 'It works. There are no backups there yet.'
						: `It works. ${backups} ${backups === 1 ? 'backup is' : 'backups are'} there.`;
			},
			'Could not reach the storage.'
		);

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-line-strong';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const button =
		'rounded-lg px-3 py-1.5 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:ring-line-strong dark:hover:bg-slate-800';
	const primary = 'btn-primary px-3 py-1.5';
</script>

<h3 class="text-sm font-semibold">A copy somewhere else</h3>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	Backups on the same disk as everything else are lost with it. Rollcall can copy each one to
	S3-compatible storage after it is made: Amazon S3, Backblaze B2, Cloudflare R2, Wasabi, or MinIO
	on a NAS of your own. The newest {keep} are kept there too.
</p>

{#if remote.enabled && remote.last_error}
	<Notice kind="warning" class="mt-2">
		Copying has been failing{remote.last_error_at
			? ` since ${dateTime(remote.last_error_at)}`
			: ''}: {remote.last_error}
	</Notice>
{:else if remote.enabled && remote.last_at}
	<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
		Last copied {dateTime(remote.last_at)}{remote.last_name ? ` (${remote.last_name})` : ''}.
	</p>
{/if}

{#if open}
	<form onsubmit={save} class="mt-3 grid gap-3 sm:grid-cols-2">
		<label class="flex items-center gap-2 text-sm sm:col-span-2">
			<input type="checkbox" class="size-4 accent-orange-600" bind:checked={form.enabled} />
			<span class="font-medium">Copy each backup to this storage</span>
		</label>
		<div class="sm:col-span-2">
			<span class="flex items-center gap-1">
				<label for="{uid}-remote-address" class={label}>Address</label>
				<Help id="remote.address" label="Address" />
			</span>
			<input
				id="{uid}-remote-address"
				class={input}
				type="url"
				inputmode="url"
				autocomplete="off"
				autocapitalize="off"
				spellcheck="false"
				placeholder="https://s3.eu-central-1.amazonaws.com"
				required={form.enabled}
				bind:value={form.endpoint}
			/>
		</div>
		<label>
			<span class={label}>Bucket</span>
			<input
				class={input}
				autocomplete="off"
				autocapitalize="off"
				spellcheck="false"
				required={form.enabled}
				bind:value={form.bucket}
			/>
		</label>
		<label>
			<span class={label}>Folder in the bucket (optional)</span>
			<input
				class={input}
				autocomplete="off"
				autocapitalize="off"
				spellcheck="false"
				placeholder="rollcall"
				bind:value={form.prefix}
			/>
		</label>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-remote-region" class={label}>Region</label>
				<Help id="remote.region" label="Region" />
			</span>
			<input
				id="{uid}-remote-region"
				class={input}
				autocomplete="off"
				autocapitalize="off"
				spellcheck="false"
				placeholder="us-east-1"
				bind:value={form.region}
			/>
		</div>
		<div>
			<span class="flex items-center gap-1">
				<label for="{uid}-remote-accessKey" class={label}>Access key</label>
				<Help id="remote.accessKey" label="Access key" />
			</span>
			<input
				id="{uid}-remote-accessKey"
				class={input}
				autocomplete="off"
				autocapitalize="off"
				spellcheck="false"
				required={form.enabled}
				bind:value={form.access_key}
			/>
		</div>
		<label class="sm:col-span-2">
			<span class={label}>Secret key</span>
			<input
				class={input}
				type="password"
				autocomplete="new-password"
				placeholder={remote.secret_key_set ? 'Saved; type to replace' : ''}
				required={form.enabled && !remote.secret_key_set}
				bind:value={secretKey}
			/>
		</label>
		<label class="flex items-start gap-2 text-sm sm:col-span-2">
			<input
				type="checkbox"
				class="mt-0.5 size-4 accent-orange-600"
				bind:checked={form.path_style}
			/>
			<span>
				Put the bucket in the path
				<span class="block text-xs text-slate-500 dark:text-slate-400">
					On for MinIO and most storage you run yourself. Off puts the bucket in front of the
					address, as Amazon S3 prefers.
				</span>
			</span>
		</label>
		<div class="flex flex-wrap gap-2 sm:col-span-2">
			<button type="submit" class={primary} disabled={busy !== null}>
				{busy === 'save' ? 'Saving…' : 'Save'}
			</button>
			<button type="button" class={button} disabled={busy !== null} onclick={test}>
				{busy === 'test' ? 'Trying…' : 'Save and try it'}
			</button>
		</div>
	</form>
{:else}
	<button type="button" class="{button} mt-2" onclick={() => (open = true)}>
		Set up remote storage…
	</button>
{/if}
{#if notice}
	<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">{notice}</p>
{/if}
{#if error}
	<p class="mt-2 text-sm break-words text-red-600 dark:text-red-400" role="alert">{error}</p>
{/if}
