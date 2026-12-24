<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import { copyText } from '#lib/util/clipboard.ts';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import { viewOnly } from '#lib/state/session.svelte.ts';
	import { onMount } from 'svelte';

	let write = $state<boolean | null>(null);
	let error = $state<string | null>(null);
	let copied = $state<string | null>(null);

	// The full address, with BASE_PATH, as a client outside the browser needs it.
	const endpoint = $derived(
		`${page.url.origin}${resolve('/')}api/mcp`.replace(/([^:])\/\//g, '$1/')
	);
	const claudeCode = $derived(
		`claude mcp add --transport http rollcall ${endpoint} --header "Authorization: Bearer YOUR_TOKEN"`
	);
	const json = $derived(
		JSON.stringify(
			{
				mcpServers: {
					rollcall: {
						type: 'http',
						url: endpoint,
						headers: { Authorization: 'Bearer YOUR_TOKEN' }
					}
				}
			},
			null,
			2
		)
	);

	onMount(async () => {
		try {
			write = (await api.mcpSettings()).write;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load this setting.';
		}
	});

	async function toggle(on: boolean) {
		error = null;
		const before = write;
		write = on;
		try {
			write = (await api.saveMcpSettings({ write: on })).write;
		} catch (e) {
			write = before;
			error = e instanceof ApiError ? e.message : 'Could not save.';
		}
	}

	async function copy(what: string, text: string) {
		copied = (await copyText(text)) ? what : `${what}-failed`;
		setTimeout(() => (copied = null), 3000);
	}

	const code =
		'block min-w-0 flex-1 overflow-x-auto rounded-lg bg-slate-100 px-3 py-2 text-xs whitespace-pre select-all dark:bg-slate-800';
</script>

<h2 class="mb-1 font-semibold">AI assistants</h2>
<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
	Let an AI assistant such as Claude look at your spools, prints, usage, printers and dryers, over
	MCP (the Model Context Protocol). It signs in with an API token from
	<a href="#account" class="font-semibold text-accent-700 dark:text-accent-400">Your account</a>, so
	it sees what you see.
</p>

{#if error}
	<Notice kind="error" class="mb-3">
		{error}
	</Notice>
{/if}

{#if viewOnly()}
	<p class="mb-4 text-sm text-slate-600 dark:text-slate-300">
		Your account is view only, so an assistant can look and can't change anything.
	</p>
{/if}
<label class="mb-4 flex items-start gap-2 text-sm" data-write>
	<input
		type="checkbox"
		class="mt-0.5 size-4 accent-accent-600"
		checked={!!write}
		disabled={write === null}
		onchange={(e) => toggle(e.currentTarget.checked)}
	/>
	<span>
		<strong>Allow changes</strong>: log prints, set what's left on a spool, pick the spool for a
		waiting print, and start and end drying. Off, assistants can only look. An assistant with a
		read-only token only looks either way.
	</span>
</label>

<div class="space-y-3 text-sm">
	<div>
		<p class="mb-1 text-xs font-medium text-slate-600 dark:text-slate-300">Address</p>
		<div class="flex gap-2">
			<code class={code}>{endpoint}</code>
			<button
				type="button"
				class="link-action shrink-0 self-start"
				onclick={() => copy('url', endpoint)}
			>
				{copied === 'url' ? 'Copied' : copied === 'url-failed' ? 'Select it to copy' : 'Copy'}
			</button>
		</div>
	</div>
	<div>
		<p class="mb-1 text-xs font-medium text-slate-600 dark:text-slate-300">Claude Code</p>
		<div class="flex gap-2">
			<code class={code}>{claudeCode}</code>
			<button
				type="button"
				class="link-action shrink-0 self-start"
				onclick={() => copy('cc', claudeCode)}
			>
				{copied === 'cc' ? 'Copied' : copied === 'cc-failed' ? 'Select it to copy' : 'Copy'}
			</button>
		</div>
	</div>
	<details>
		<summary class="cursor-pointer text-xs font-medium text-slate-600 dark:text-slate-300">
			Other apps (JSON settings)
		</summary>
		<div class="mt-2 flex gap-2">
			<code class={code}>{json}</code>
			<button
				type="button"
				class="link-action shrink-0 self-start"
				onclick={() => copy('json', json)}
			>
				{copied === 'json' ? 'Copied' : copied === 'json-failed' ? 'Select it to copy' : 'Copy'}
			</button>
		</div>
	</details>
	<p class="text-xs text-slate-500 dark:text-slate-400">
		Put your token in place of YOUR_TOKEN. The assistant's computer has to reach this address; over
		the internet, use HTTPS.
		<a
			href={resolve('/settings') + '#account'}
			class="font-semibold text-accent-700 dark:text-accent-400"
		>
			Make a token
		</a>
	</p>
</div>
