<script lang="ts">
	import MultiSelect from '#lib/components/MultiSelect.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { replaceState } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import LoadMore from '#lib/components/LoadMore.svelte';
	import LogPrintDialog from '#lib/components/LogPrintDialog.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import PrintCard from '#lib/components/prints/PrintCard.svelte';
	import ProjectPanel from '#lib/components/prints/ProjectPanel.svelte';
	import SlicerScriptHelp from '#lib/components/prints/SlicerScriptHelp.svelte';
	import PrintSuggestionNote from '#lib/components/shop/PrintSuggestionNote.svelte';
	import { api } from '#lib/api/client.ts';
	import type { PrintSuggestion } from '#lib/api/types.ts';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { loadPrinters, printerList } from '#lib/state/printers.svelte.ts';
	import { NO_PRINTER, PrintsView } from '#lib/state/printsView.svelte.ts';

	// The prints, what they are shown with, and what the cards do to them.
	// Which project and printers show is in the address, so Stats can link
	// to it and a reload keeps them.
	const view = new PrintsView({
		onlyPending: page.url.searchParams.has('pending'),
		projectId: page.url.searchParams.get('project') ?? '',
		printers: page.url.searchParams.get('printer') ?? ''
	});
	const project = $derived(view.project);
	// "No printer" holds the prints logged by hand, from a file, or on a
	// printer since removed.
	const printerChoices = $derived([
		{ value: NO_PRINTER, label: 'No printer' },
		...printerList.printers.map((p) => ({ value: p.id, label: p.name }))
	]);

	// Finished prints that look made for open orders, with the Shop on. Kept
	// as loaded while you count or mark them, so each keeps its undo.
	let suggestions = $state<PrintSuggestion[]>([]);
	const suggestionOf = $derived(new Map(suggestions.map((s) => [s.print_id, s])));
	function loadSuggestions() {
		if (!prefs.orders) return;
		api
			.printSuggestions()
			.then((s) => (suggestions = s))
			.catch(() => {});
	}
	$effect(() => {
		if (prefs.orders) loadSuggestions();
	});

	let fileInput = $state<HTMLInputElement>();
	let loggingByHand = $state(false);
	let uploading = $state(false);

	onMount(() => {
		view.load();
		void loadPrinters();
		return onLiveChange(
			['prints', 'spools', 'filaments', 'slicer-profiles', 'projects', 'models'],
			() => view.load()
		);
	});

	/** Puts one filter in the address, or takes it out, so a reload or a link keeps it. */
	function remember(key: string, value: string) {
		const params = new URLSearchParams(page.url.search);
		if (value) params.set(key, value);
		else params.delete(key);
		const qs = params.toString();
		replaceState(resolve('/prints') + (qs ? `?${qs}` : ''), page.state);
	}

	function showProject(id: string) {
		remember('project', id);
		view.show({ projectId: id });
	}

	/** Only the prints of the printers picked; none picked is every printer. */
	function showPrinters(picked: string | undefined) {
		const value = picked ?? '';
		if (value === view.printers) return;
		remember('printer', value);
		view.show({ printers: value });
	}

	/** All prints, or only the ones that need a spool: the server's work, so none is missed. */
	function showPending(only: boolean) {
		if (view.onlyPending !== only) view.show({ onlyPending: only });
	}

	async function upload(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const files = [...(input.files ?? [])];
		input.value = '';
		uploading = true;
		try {
			await view.upload(files);
		} finally {
			uploading = false;
		}
	}
</script>

<svelte:head>
	<title>Prints · Rollcall</title>
</svelte:head>

<header class="mb-4 flex flex-wrap items-center justify-between gap-3">
	<PageTitle eyebrow="History" title="Prints" />
	<div class="flex flex-wrap gap-2">
		<a href={resolve('/prints/queue')} class="btn-outline px-4 py-2 font-semibold">Queue</a>
		<button
			type="button"
			data-write
			onclick={() => (loggingByHand = true)}
			class="btn-outline px-4 py-2 font-semibold"
		>
			Log by hand
		</button>
		<button
			type="button"
			data-write
			onclick={() => fileInput?.click()}
			disabled={uploading}
			class="btn-primary"
		>
			{uploading ? 'Reading…' : '+ Add from G-code'}
		</button>
	</div>
	<input
		bind:this={fileInput}
		type="file"
		accept=".gcode,.gco,text/x-gcode"
		multiple
		class="hidden"
		onchange={upload}
		aria-label="G-code files"
	/>
</header>

<SlicerScriptHelp />

<div class="mb-4 flex flex-wrap items-center gap-2">
	<div class="flex gap-1" role="group" aria-label="Show">
		{#each [{ id: false, label: 'All' }, { id: true, label: 'Needs a spool' }] as t (t.label)}
			<button
				type="button"
				aria-pressed={view.onlyPending === t.id}
				onclick={() => showPending(t.id)}
				class="pill-tab {view.onlyPending === t.id ? 'pill-tab-on' : ''}"
			>
				{t.label}
				{#if t.id}<span class="tabular-nums">{view.pendingCount}</span>{/if}
			</button>
		{/each}
	</div>
	{#if view.projects.length}
		<select
			class="field max-w-60 min-w-0 flex-none"
			aria-label="Project"
			value={view.projectId}
			onchange={(e) => showProject(e.currentTarget.value)}
		>
			<option value="">Every project</option>
			{#each view.projects as pj (pj.id)}
				<option value={pj.id}>{pj.name}{pj.archived ? ' (archived)' : ''}</option>
			{/each}
		</select>
	{/if}
	{#if printerList.printers.length || view.printers}
		<MultiSelect
			class="field max-w-60 min-w-0"
			label="Printer"
			all="Every printer"
			plural="printers"
			choices={printerChoices}
			bind:value={() => view.printers || undefined, showPrinters}
		/>
	{/if}
	{#if view.shown.length}
		<button
			type="button"
			class="btn-outline ml-auto px-3 py-1.5 text-sm"
			onclick={() => view.openAll(!view.allOpen)}
		>
			{view.allOpen ? 'Collapse all' : 'Expand all'}
		</button>
	{/if}
</div>

{#if project}
	{#key project.id}
		<ProjectPanel {view} {project} onremoved={() => showProject('')} />
	{/key}
{/if}

{#if view.error}
	<Notice kind="error" class="mb-4">
		{view.error}
	</Notice>
{/if}
{#if view.notice}
	<Notice kind="success" class="mb-4">
		{view.notice}
	</Notice>
{/if}

{#if view.loading}
	<ListSkeleton rows count={4} label="Loading prints…" />
{:else if !view.shown.length}
	<div
		class="rounded-2xl border-2 border-dashed border-slate-300 py-12 text-center dark:border-line-strong"
	>
		<p class="font-medium">
			{view.onlyPending
				? 'Every print has its spool.'
				: view.printers
					? 'No prints on these printers.'
					: project
						? 'No prints in this project yet.'
						: 'No prints yet.'}
		</p>
		{#if project}
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
				Pick this project on a print under Every project.
			</p>
		{:else if !view.onlyPending}
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400" data-write>
				Set up the slicer script above, or add a G-code file you printed.
			</p>
		{/if}
	</div>
{:else}
	<ul class="space-y-3" data-write-all>
		{#each view.shown as p (p.id)}
			<PrintCard {view} print={p} />
			{#if suggestionOf.get(p.id)}
				<li class="-mt-2">
					<PrintSuggestionNote
						suggestion={suggestionOf.get(p.id)!}
						write
						onchange={() => view.load()}
					/>
				</li>
			{/if}
		{/each}
	</ul>
	{#if view.next}
		<LoadMore
			class="mt-4"
			shown={view.shown.length}
			total={view.total}
			noun="prints"
			loading={view.loadingMore}
			error={view.moreError}
			onmore={() => view.more()}
		/>
	{/if}
{/if}

<LogPrintDialog bind:open={loggingByHand} onLogged={(p) => view.loggedByHand(p)} />
