<script lang="ts">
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
	import { onLiveChange } from '#lib/state/live.ts';
	import { PrintsView } from '#lib/state/printsView.svelte.ts';

	// The prints, what they are shown with, and what the cards do to them.
	// Which project shows is in the address, so Stats can link to it.
	const view = new PrintsView({
		onlyPending: page.url.searchParams.has('pending'),
		projectId: page.url.searchParams.get('project') ?? ''
	});
	const project = $derived(view.project);

	let fileInput = $state<HTMLInputElement>();
	let loggingByHand = $state(false);
	let uploading = $state(false);

	onMount(() => {
		view.load();
		return onLiveChange(
			['prints', 'spools', 'filaments', 'slicer-profiles', 'projects', 'models'],
			() => view.load()
		);
	});

	function showProject(id: string) {
		const params = new URLSearchParams(page.url.search);
		if (id) params.set('project', id);
		else params.delete('project');
		const qs = params.toString();
		replaceState(resolve('/prints') + (qs ? `?${qs}` : ''), page.state);
		view.show({ projectId: id });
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
	<h1 class="text-xl font-bold tracking-tight">Prints</h1>
	<div class="flex flex-wrap gap-2" data-write>
		<button
			type="button"
			onclick={() => (loggingByHand = true)}
			class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 hover:bg-slate-100 dark:ring-slate-700 dark:hover:bg-slate-800"
		>
			Log by hand
		</button>
		<button
			type="button"
			onclick={() => fileInput?.click()}
			disabled={uploading}
			class="btn-primary shadow-sm"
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
				class="rounded-full px-3 py-1.5 text-sm font-medium {view.onlyPending === t.id
					? 'bg-orange-700 text-white'
					: 'text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'}"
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
		class="rounded-2xl border-2 border-dashed border-slate-300 py-12 text-center dark:border-slate-700"
	>
		<p class="font-medium">
			{view.onlyPending
				? 'Every print has its spool.'
				: project
					? 'No prints in this project yet.'
					: 'No prints yet.'}
		</p>
		{#if project}
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
				Pick this project on a print under Every project.
			</p>
		{:else if !view.onlyPending}
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
				Set up the slicer script above, or add a G-code file you printed.
			</p>
		{/if}
	</div>
{:else}
	<ul class="space-y-3" data-write-all>
		{#each view.shown as p (p.id)}
			<PrintCard {view} print={p} />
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
