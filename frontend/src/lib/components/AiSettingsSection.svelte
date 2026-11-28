<script lang="ts">
	import { api, ApiError } from '#lib/api/client.ts';
	import type { AiProvider, AiSettings } from '#lib/api/types.ts';
	import { onMount } from 'svelte';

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

	const choices: { value: AiProvider; title: string; text: string }[] = [
		{
			value: 'none',
			title: 'None',
			text: 'Links are read by Rollcall’s own parser, and label photos on the phone. Free, and nothing leaves your server.'
		},
		{
			value: 'local',
			title: 'A model on your own server',
			text: 'Ollama, llama.cpp, LM Studio or anything with an OpenAI-compatible API. Free, and photos stay on your network.'
		},
		{
			value: 'claude',
			title: 'Claude',
			text: 'Anthropic’s model, with your API key. Usually the most accurate, and billed by Anthropic.'
		}
	];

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

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const button =
		'rounded-lg px-3 py-1.5 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:ring-slate-700 dark:hover:bg-slate-800';
	const primary =
		'rounded-lg bg-orange-600 px-3 py-1.5 text-sm font-semibold text-white disabled:opacity-50';
</script>

<h2 class="font-semibold">AI</h2>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	Reads what Rollcall's parser misses on product pages, and the text on label photos. You always
	check the result before saving.
</p>

{#if saved}
	<form onsubmit={save} class="mt-3 space-y-3">
		<fieldset class="grid gap-2 sm:grid-cols-3">
			<legend class="sr-only">AI step</legend>
			{#each choices as c (c.value)}
				<label
					class="flex cursor-pointer gap-2 rounded-xl p-3 ring-1 {provider === c.value
						? 'bg-orange-50 ring-orange-500 dark:bg-orange-950/40'
						: 'ring-slate-300 dark:ring-slate-700'}"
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
						class="mt-1 accent-orange-600"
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
				<label>
					<span class={label}>Server address</span>
					<input
						bind:value={url}
						required
						inputmode="url"
						placeholder="http://ollama:11434"
						class={input}
					/>
				</label>
				<label>
					<span class={label}>Model</span>
					<input bind:value={model} required placeholder="qwen2.5vl:7b" class={input} />
				</label>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				For label photos, pick a model that reads images, such as <code>qwen2.5vl</code> or
				<code>llama3.2-vision</code> in Ollama. The address is as Rollcall's server sees it.
			</p>
		{:else if provider === 'claude'}
			<label class="block sm:w-1/2">
				<span class={label}>Model</span>
				<input bind:value={model} placeholder="claude-opus-5-5" class={input} />
			</label>
		{/if}

		{#if provider !== 'none'}
			<div class="sm:w-1/2">
				<label>
					<span class={label}>
						{provider === 'claude' ? 'Anthropic API key' : 'API key (if the server wants one)'}
					</span>
					<input
						type="password"
						autocomplete="off"
						bind:value={key}
						disabled={removeKey}
						placeholder={keySaved
							? 'Saved; type a new one to replace it'
							: provider === 'claude' && saved.environment_key
								? 'Using ANTHROPIC_API_KEY from the server'
								: provider === 'claude'
									? 'sk-ant-…'
									: 'optional'}
						class={input}
					/>
				</label>
				{#if keySaved}
					<label class="mt-1 flex items-center gap-2 text-xs">
						<input type="checkbox" bind:checked={removeKey} class="accent-orange-600" />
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
			<button type="submit" disabled={busy || !changed} class={primary}>Save</button>
			<button
				type="button"
				disabled={busy || changed || saved.provider === 'none'}
				onclick={test}
				class={button}
			>
				{busy ? 'Working…' : 'Test'}
			</button>
		</div>
	</form>
{/if}
{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{notice}
	</p>{/if}
{#if error}<p class="mt-2 text-sm text-red-600" role="alert">{error}</p>{/if}
