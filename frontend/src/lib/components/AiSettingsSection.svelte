<script lang="ts">
	import { secretField } from '#lib/autofill.ts';
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { AiProvider, AiSettings } from '#lib/api/types.ts';
	import { hosting } from '#lib/state/hosting.svelte.ts';
	import { HOSTED_ONLY } from '#lib/util/hosted.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let saved = $state<AiSettings | null>(null);
	let provider = $state<AiProvider>('none');
	let url = $state('');
	let model = $state('');
	// A new key; empty keeps the saved one.
	let key = $state('');
	let removeKey = $state(false);

	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	// Like `changed` below, without counting settings that come from the
	// environment: those aren't anything typed here.
	unsaved(
		() =>
			!!saved &&
			(provider !== saved.provider ||
				url !== (saved.url ?? '') ||
				model !== (saved.model ?? '') ||
				!!key.trim() ||
				removeKey),
		'the AI settings'
	);

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	function show(s: AiSettings) {
		saved = s;
		provider = s.provider;
		url = s.url ?? '';
		model = s.model ?? '';
		key = '';
		removeKey = false;
	}

	onMount(async () => {
		try {
			show(await api.aiSettings());
		} catch (e) {
			error = message(e, 'Could not load the AI settings.');
		}
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		notice = null;
		try {
			show(
				await api.saveAiSettings({
					provider,
					url: provider === 'local' ? url : saved?.url,
					model,
					...(removeKey ? { api_key: '' } : key.trim() ? { api_key: key.trim() } : {})
				})
			);
			notice = 'Saved.';
		} catch (err) {
			error = message(err, 'Could not save.');
		} finally {
			busy = false;
		}
	}

	async function test() {
		busy = true;
		error = null;
		notice = null;
		try {
			const { draft } = await api.testAi();
			const read = [draft.brand_name, draft.material_code, draft.color_name]
				.filter(Boolean)
				.join(' ');
			notice = `It works. From a sample label it read: ${read || 'some details'}.`;
		} catch (err) {
			error = message(err, 'The test failed.');
		} finally {
			busy = false;
		}
	}

	const choices = $derived<{ value: AiProvider; title: string; text: string }[]>([
		{
			value: 'none',
			title: 'None',
			text: 'Links are read by Rollcall’s own parser only. Free, and nothing leaves your server.'
		},
		// A hosted Rollcall reaches no server on a local network.
		hosting.hosted
			? {
					value: 'local',
					title: 'OpenAI-compatible',
					text: `A model server at an internet address, such as a hosted GPU on RunPod. ${HOSTED_ONLY}`
				}
			: {
					value: 'local',
					title: 'OpenAI-compatible (local or hosted)',
					text: 'Ollama, LM Studio or vLLM on your own server (photos stay on your network), or a hosted GPU such as RunPod.'
				},
		{
			value: 'claude',
			title: 'Claude',
			text: 'Anthropic’s model, with your API key. Usually the most accurate, and billed by Anthropic.'
		}
	]);

	// A saved key is only kept for the provider it was saved with.
	const keySaved = $derived(!!saved?.api_key_set && provider === saved.provider);

	const changed = $derived(
		!!saved &&
			(provider !== saved.provider ||
				saved.from_environment ||
				url !== (saved.url ?? '') ||
				model !== (saved.model ?? '') ||
				!!key.trim() ||
				removeKey)
	);
</script>

<h2 class="font-semibold">AI</h2>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	Reads what Rollcall's parser misses on product pages, and photos of a label with <strong>
		Read a label
	</strong> in Add spool. You always check the result before saving.
</p>

{#if saved}
	<form onsubmit={save} class="mt-3 space-y-3">
		<fieldset class="grid gap-2 sm:grid-cols-3">
			<legend class="sr-only">AI step</legend>
			{#each choices as c (c.value)}
				<label
					class="flex cursor-pointer gap-2 rounded-xl p-3 ring-1 {provider === c.value
						? 'bg-accent-50 ring-accent-500 dark:bg-accent-950/40'
						: 'ring-line-strong'}"
				>
					<input
						type="radio"
						name="ai-provider"
						value={c.value}
						bind:group={provider}
						onchange={() => {
							// The model and key belong to the provider they were saved for.
							model = provider === saved?.provider ? (saved.model ?? '') : '';
							key = '';
							removeKey = false;
						}}
						class="mt-1 accent-accent-600"
					/>
					<span>
						<span class="block text-sm font-medium">{c.title}</span>
						<span class="block text-xs text-slate-500 dark:text-slate-400">{c.text}</span>
					</span>
				</label>
			{/each}
		</fieldset>

		{#if provider === 'local'}
			<div class="grid gap-3 sm:grid-cols-2">
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-ai-url" class="field-label">Server address</label>
						<Help id="ai.url" label="Server address" />
					</span>
					<input
						id="{uid}-ai-url"
						bind:value={url}
						required
						inputmode="url"
						placeholder={hosting.hosted ? 'https://ai.example.com' : 'http://ollama:11434'}
						class="field mt-1 w-full"
					/>
				</div>
				<label>
					<span class="field-label">Model</span>
					<input bind:value={model} required placeholder="qwen2.5:7b" class="field mt-1 w-full" />
				</label>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Any chat model reads product pages, such as <code>qwen2.5</code> or <code>llama3.2</code> in
				Ollama. Labels are read without AI. For the model to read a label's photos when their text
				isn't enough, it must take pictures, such as <code>qwen2.5vl</code>,
				<code>llama3.2-vision</code> or <code>gemma3</code>. The address is as Rollcall's server
				sees it; for RunPod, <code>https://api.runpod.ai/v2/</code><em>endpoint ID</em><code>
					/openai/v1
				</code> with your RunPod API key.
			</p>
		{:else if provider === 'claude'}
			<label class="block sm:w-1/2">
				<span class="field-label">Model</span>
				<input bind:value={model} placeholder="claude-opus-5-5" class="field mt-1 w-full" />
			</label>
		{/if}

		{#if provider !== 'none'}
			<div class="sm:w-1/2">
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-ai-key" class="field-label">
							{provider === 'claude' ? 'Anthropic API key' : 'API key (if the server wants one)'}
						</label>
						<Help id="ai.key" label="API key" />
					</span>
					<input
						id="{uid}-ai-key"
						type="password"
						{...secretField}
						bind:value={key}
						disabled={removeKey}
						placeholder={keySaved
							? 'Saved; type a new one to replace it'
							: provider === 'claude' && saved.environment_key
								? 'Using ANTHROPIC_API_KEY from the server'
								: provider === 'claude'
									? 'sk-ant-…'
									: 'optional'}
						class="field mt-1 w-full"
					/>
				</div>
				{#if keySaved}
					<label class="mt-1 flex items-center gap-2 text-xs">
						<input type="checkbox" bind:checked={removeKey} class="accent-accent-600" />
						Remove the saved key
					</label>
				{/if}
			</div>
		{/if}

		{#if saved.from_environment}
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Nothing is picked here yet, so the server's <code>ANTHROPIC_API_KEY</code>
				{saved.environment_key ? 'turns Claude on' : "isn't set and the AI step is off"}.
			</p>
		{/if}

		<div class="flex flex-wrap gap-2">
			<button type="submit" disabled={busy || !changed} class="btn-primary px-3 py-1.5">
				Save
			</button>
			<button
				type="button"
				disabled={busy || changed || saved.provider === 'none'}
				onclick={test}
				class="btn-outline"
			>
				{busy ? 'Working…' : 'Test'}
			</button>
		</div>
	</form>
{/if}
{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{notice}
	</p>{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
