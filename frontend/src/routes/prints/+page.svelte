<script lang="ts">
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { copyText } from '#lib/util/clipboard.ts';
	import SpoolPicker from '#lib/components/SpoolPicker.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { asset, resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { LibraryModel, Print, PrintSlot, Project, Spool } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import ProjectPlan from '#lib/components/ProjectPlan.svelte';
	import LogPrintDialog from '#lib/components/LogPrintDialog.svelte';
	import GramsEstimate from '#lib/components/GramsEstimate.svelte';
	import { costs, dateTime, duration, grams, money, printedAt } from '#lib/util/format.ts';
	import { replaceState } from '$app/navigation';
	import {
		gcodeSummary,
		printCost,
		printTotal,
		spoolChoices,
		spoolLabel,
		tempName
	} from '#lib/util/prints.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { onMount } from 'svelte';

	// Prints come a page at a time, newest first; the rest load as the end of
	// the list comes near, so a long history opens as fast as a short one.
	const PAGE = 50;
	/** The most the server gives in one answer. */
	const MOST = 500;
	let prints = $state<Print[]>([]);
	/** Where the next page starts; null once everything is loaded. */
	let next = $state<string | null>(null);
	/** How many prints match in all, loaded or not. */
	let total = $state<number | null>(null);
	let loadingMore = $state(false);
	let moreError = $state<string | null>(null);
	let spools = $state<Spool[]>([]);
	/** Whether the spools for the pickers have arrived. */
	let spoolsLoaded = $state(false);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let onlyPending = $state(page.url.searchParams.has('pending'));
	let projects = $state<Project[]>([]);
	// Models from the library, to say which one a print was.
	let models = $state<LibraryModel[]>([]);
	// Only this project's prints; in the address so Stats can link to it.
	let projectId = $state(page.url.searchParams.get('project') ?? '');
	const project = $derived(projects.find((x) => x.id === projectId) ?? null);
	// Naming a new project for a print ("<print id>"), and renaming the one shown.
	let naming = $state<string | null>(null);
	let newName = $state('');
	let renaming = $state(false);
	let confirmProjectDelete = $state(false);

	// Per slot ("<print id>:<slot>"): the spool picked and whether to remember the preset.
	let picked = $state<Record<string, string>>({});
	let remember = $state<Record<string, boolean>>({});
	/** Grams typed for slots a printer reported without them. */
	let typed = $state<Record<string, number | null>>({});
	let busy = $state<string | null>(null);
	let confirmDelete = $state<string | null>(null);
	// The print whose model menu is being used, which then lists every model.
	let choosingModel = $state<string | null>(null);
	// The print whose time is being changed, and the hours and minutes typed.
	let timing = $state<string | null>(null);
	let hours = $state<number | null>(null);
	let minutes = $state<number | null>(null);

	let fileInput = $state<HTMLInputElement>();
	let loggingByHand = $state(false);
	let uploading = $state(false);
	let notice = $state<string | null>(null);

	const origin = page.url.origin;
	const scriptLine = $derived(
		`"python3" "/path/to/rollcall-print.py" --url ${origin} --token YOUR_TOKEN`
	);
	let copied = $state<'yes' | 'no' | null>(null);

	// Counts the loads from the top: an answer that a newer load has
	// replaced is dropped.
	let loads = 0;
	/** How many prints still need a spool picked, loaded or not. */
	let pendingCount = $state(0);

	const waiting = (p: Print) => !p.awaiting_print && p.slots.some((s) => s.status === 'pending');

	/**
	 * Loads the prints from the top: one page, or as many as `atLeast` when
	 * what is on the page is only being brought up to date.
	 */
	async function loadPrints(atLeast = PAGE) {
		const mine = ++loads;
		const project_id = projectId || undefined;
		try {
			const [p, needing] = await Promise.all([
				api.printsPage({
					project_id,
					pending: onlyPending,
					limit: Math.min(MOST, Math.max(PAGE, atLeast))
				}),
				// The count on the "Needs a spool" tab; the list is worth showing without it.
				onlyPending
					? null
					: api.printsPage({ project_id, pending: true, limit: 1 }).catch(() => null)
			]);
			if (mine !== loads) return;
			prints = p.items;
			next = p.next;
			total = p.total;
			pendingCount = onlyPending ? (p.total ?? p.items.length) : (needing?.total ?? pendingCount);
			moreError = null;
			error = null;
		} catch (e) {
			if (mine === loads) error = e instanceof ApiError ? e.message : 'Could not load prints.';
		} finally {
			if (mine === loads) loading = false;
		}
	}

	/** The next page, added below what is shown. */
	async function loadMore() {
		if (!next || loadingMore) return;
		const mine = loads;
		loadingMore = true;
		moreError = null;
		try {
			const p = await api.printsPage({
				project_id: projectId || undefined,
				pending: onlyPending,
				limit: PAGE,
				cursor: next
			});
			if (mine !== loads) return;
			const have = new Set(prints.map((x) => x.id));
			prints = [...prints, ...p.items.filter((x) => !have.has(x.id))];
			next = p.next;
			total = p.total ?? total;
		} catch (e) {
			if (mine === loads) {
				moreError = e instanceof ApiError ? e.message : 'Could not load more prints.';
			}
		} finally {
			loadingMore = false;
		}
	}

	/** Loads the next page when the end of the list comes near the screen. */
	function nearEnd(node: HTMLElement) {
		if (typeof IntersectionObserver === 'undefined') return;
		const io = new IntersectionObserver(
			(entries) => {
				if (entries.some((e) => e.isIntersecting) && !moreError) loadMore();
			},
			{ rootMargin: '600px' }
		);
		io.observe(node);
		return { destroy: () => io.disconnect() };
	}

	function refreshPending() {
		const mine = loads;
		api
			.printsPage({ project_id: projectId || undefined, pending: true, limit: 1 })
			.then((p) => {
				if (mine === loads && p.total !== null) pendingCount = p.total;
			})
			.catch(() => {});
	}

	async function loadSpools() {
		try {
			spools = await api.spools();
			spoolsLoaded = true;
		} catch {
			// The pickers keep what they had.
		}
	}

	/**
	 * What the prints are shown with: the spools for the pickers, the
	 * projects and the models. The prints don't wait for them.
	 */
	function loadRest() {
		loadSpools();
		api
			.projects()
			.then((r) => (projects = r))
			.catch(() => {});
		api
			.models({ sort: 'name' })
			.then((r) => (models = r))
			.catch(() => {});
	}

	/** Brings the page up to date, keeping as many prints loaded. */
	function load() {
		loadRest();
		return loadPrints(prints.length);
	}

	/**
	 * Reads these spools again, after a print took from them or gave back.
	 * A few are read one by one; the whole list only when many changed.
	 */
	async function refreshSpools(ids: Iterable<string>) {
		const want = [...new Set(ids)];
		if (!want.length) return;
		if (!spoolsLoaded || want.length > 8) return loadSpools();
		const fresh = (await Promise.all(want.map((id) => api.spool(id).catch(() => null)))).filter(
			(s) => s !== null
		);
		const byId = new Map(fresh.map((s) => [s.id, s]));
		const have = new Set(spools.map((s) => s.id));
		spools = [
			...spools.map((s) => byId.get(s.id) ?? s),
			// One that was used up and has filament again.
			...fresh.filter((s) => !have.has(s.id))
		];
	}

	const spoolIds = (p: Print | undefined) =>
		p ? p.slots.map((s) => s.spool_id).filter((id) => id !== null) : [];

	onMount(() => {
		load();
		return onLiveChange(
			['prints', 'spools', 'filaments', 'slicer-profiles', 'projects', 'models'],
			load
		);
	});

	function showProject(id: string) {
		projectId = id;
		renaming = false;
		confirmProjectDelete = false;
		const params = new URLSearchParams(page.url.search);
		if (id) params.set('project', id);
		else params.delete('project');
		const qs = params.toString();
		replaceState(resolve('/prints') + (qs ? `?${qs}` : ''), page.state);
		loading = true;
		loadPrints();
	}

	/** All prints, or only the ones that need a spool: the server's work, so none is missed. */
	function showPending(only: boolean) {
		if (onlyPending === only) return;
		onlyPending = only;
		loading = true;
		loadPrints();
	}

	/** Sets a print's project and outcome, keeping the project totals current. */
	async function setPrint(p: Print, change: { project_id?: string | null; failed?: boolean }) {
		await act(p.id, async () => {
			const updated = await api.updatePrint(p.id, {
				project_id: change.project_id !== undefined ? change.project_id : p.project_id,
				outcome: change.failed !== undefined ? (change.failed ? 'failed' : 'success') : p.outcome
			});
			projects = await api.projects();
			return updated;
		});
	}

	function startTiming(p: Print) {
		timing = p.id;
		const m = Math.round((p.duration_s ?? 0) / 60);
		hours = p.duration_s == null ? null : Math.floor(m / 60);
		minutes = p.duration_s == null ? null : m % 60;
	}

	/** Saves how long the print ran; both fields empty clears it. */
	async function saveTime(e: SubmitEvent, p: Print) {
		e.preventDefault();
		const empty = (v: number | null) => v === null || String(v).trim() === '';
		const s =
			empty(hours) && empty(minutes)
				? null
				: Math.round((Number(hours) || 0) * 3600 + (Number(minutes) || 0) * 60);
		await act(p.id, async () => {
			const updated = await api.updatePrint(p.id, {
				project_id: p.project_id,
				outcome: p.outcome,
				duration_s: s
			});
			projects = await api.projects();
			timing = null;
			return updated;
		});
	}

	async function addProject(p: Print) {
		const name = newName.trim();
		if (!name) return;
		busy = p.id;
		error = null;
		let created: Project | undefined;
		try {
			created = await api.createProject({ name });
			projects = [created, ...projects];
			naming = null;
			newName = '';
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not add the project.';
		} finally {
			busy = null;
		}
		if (created) await setPrint(p, { project_id: created.id });
	}

	async function saveProject(changes: { name?: string; archived?: boolean }) {
		if (!project) return;
		busy = 'project';
		error = null;
		try {
			const updated = await api.updateProject(project.id, {
				name: changes.name ?? project.name,
				notes: project.notes,
				archived: changes.archived ?? project.archived
			});
			projects = projects.map((x) => (x.id === updated.id ? updated : x));
			renaming = false;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not save the project.';
		} finally {
			busy = null;
		}
	}

	async function removeProject() {
		if (!project) return;
		busy = 'project';
		try {
			await api.deleteProject(project.id);
			projects = projects.filter((x) => x.id !== project.id);
			showProject('');
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not delete the project.';
		} finally {
			busy = null;
			confirmProjectDelete = false;
		}
	}

	// A print whose last spool was just picked leaves "Needs a spool" at once.
	const shown = $derived(onlyPending ? prints.filter(waiting) : prints);
	// The spools each waiting slot may take from, likeliest first. Ranked
	// once for a slot, however often the page asks.
	const choicesBySlot = $derived.by(() => {
		const out = new Map<string, Spool[]>();
		for (const p of shown) {
			if (p.awaiting_print) continue;
			for (const s of p.slots) {
				if (s.status === 'pending') out.set(key(p, s), spoolChoices(s, spools));
			}
		}
		return out;
	});
	const NO_SPOOLS: Spool[] = [];
	const choicesFor = (p: Print, s: PrintSlot) => choicesBySlot.get(key(p, s)) ?? NO_SPOOLS;

	const key = (p: Print, s: PrintSlot) => `${p.id}:${s.slot}`;

	/**
	 * A slot's grams: from the slicer, else what was typed for it, else the
	 * printer's estimate, which shows in the field until you change it.
	 */
	function gramsOf(p: Print, s: PrintSlot): number | null {
		if (s.grams != null) return s.grams;
		const k = key(p, s);
		const g = k in typed ? typed[k] : (s.estimated_grams ?? null);
		return g != null && g > 0 ? g : null;
	}

	function replace(updated: Print) {
		prints = prints.map((p) => (p.id === updated.id ? updated : p));
	}

	/**
	 * Does one change to a print. `fn` answers the print as it is now, and
	 * calls `touch` for any other print whose spools it changed.
	 */
	async function act(k: string, fn: (touch: (p: Print) => void) => Promise<Print | void>) {
		busy = k;
		error = null;
		const touched = new Set<string>();
		const touch = (p: Print | undefined) => {
			for (const id of spoolIds(p)) touched.add(id);
		};
		try {
			const result = await fn(touch);
			if (result) {
				touch(prints.find((p) => p.id === result.id));
				touch(result);
				replace(result);
			}
			// Weights changed: read those spools again for the pickers.
			await refreshSpools(touched);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'That didn’t work.';
			// Part of it may have happened.
			if (spoolsLoaded) loadSpools();
		} finally {
			busy = null;
		}
		refreshPending();
	}

	function log(p: Print, s: PrintSlot) {
		const k = key(p, s);
		const spoolId = picked[k] ?? choicesFor(p, s)[0]?.id;
		const g = gramsOf(p, s);
		if (!spoolId || g == null) return;
		const spool = spools.find((x) => x.id === spoolId);
		notice = null;
		act(k, async () => {
			const updated = await api.assignPrintSlot(p.id, s.slot, {
				spool_id: spoolId,
				remember: remember[k] ?? true,
				...(s.grams == null ? { grams: g } : {})
			});
			// With "Needs a spool" showing, the print may drop out of the list.
			if (spool) notice = `Took ${grams(g)} from ${spoolLabel(spool)} for ${p.name}.`;
			return updated;
		});
	}

	/** The pending slots that have a spool to take from. */
	function ready(p: Print): PrintSlot[] {
		return p.slots.filter(
			(s) =>
				s.status === 'pending' &&
				gramsOf(p, s) != null &&
				(picked[key(p, s)] ?? choicesFor(p, s)[0]?.id)
		);
	}

	/** Takes every waiting filament of a print from the spool shown for it. */
	function takeAll(p: Print) {
		const slots = ready(p);
		notice = null;
		act(p.id, async () => {
			let updated: Print | undefined;
			for (const s of slots) {
				const k = key(p, s);
				updated = await api.assignPrintSlot(p.id, s.slot, {
					spool_id: (picked[k] ?? choicesFor(p, s)[0]?.id)!,
					remember: remember[k] ?? true,
					...(s.grams == null ? { grams: gramsOf(p, s)! } : {})
				});
			}
			const total = slots.reduce((g, s) => g + (gramsOf(p, s) ?? 0), 0);
			notice = `Took ${grams(total)} for ${p.name}.`;
			return updated;
		});
	}

	/** Logs the same print once more, from the same spools. */
	function printAgain(p: Print) {
		notice = null;
		act(p.id, async (touch) => {
			const again = await api.printAgain(p.id);
			touch(again);
			prints = [again, ...prints];
			if (total !== null) total += 1;
			const taken = again.slots
				.filter((s) => s.status === 'logged')
				.reduce((g, s) => g + (s.grams ?? 0), 0);
			notice = taken
				? `Logged ${p.name} again and took ${grams(taken)}.`
				: `Logged ${p.name} again. Pick the spools below.`;
		});
	}

	function markPrinted(p: Print) {
		notice = null;
		act(p.id, async () => {
			const done = await api.markPrinted(p.id);
			const taken = done.slots.filter((s) => s.status === 'logged').length;
			notice =
				taken === done.slots.length
					? `Took ${p.name}'s filament off your spools.`
					: `Logged ${p.name}. Pick the spool for what's left below.`;
			return done;
		});
	}

	async function removePrint(p: Print) {
		await act(p.id, async (touch) => {
			await api.deletePrint(p.id);
			touch(p);
			prints = prints.filter((x) => x.id !== p.id);
			if (total !== null) total -= 1;
		});
		confirmDelete = null;
	}

	async function upload(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const files = [...(input.files ?? [])];
		input.value = '';
		uploading = true;
		error = null;
		notice = null;
		const added: string[] = [];
		const took: string[] = [];
		for (const f of files) {
			try {
				const p = await api.logPrint(f.name, gcodeSummary(await f.text()));
				if (prints.some((x) => x.id === p.id)) replace(p);
				else {
					prints = [p, ...prints];
					if (total !== null) total += 1;
				}
				added.push(p.name);
				took.push(...spoolIds(p));
			} catch (err) {
				error = `${f.name}: ${err instanceof ApiError ? err.message : 'could not read it'}`;
			}
		}
		uploading = false;
		if (added.length) {
			notice = `Added ${added.join(', ')}.`;
			refreshPending();
			await refreshSpools(took);
		}
	}

	/** A print logged by hand goes to the top, and the spools it took from are read again. */
	async function loggedByHand(p: Print) {
		if (total !== null && !prints.some((x) => x.id === p.id)) total += 1;
		prints = [p, ...prints.filter((x) => x.id !== p.id)];
		const taken = p.slots.reduce((g, s) => g + (s.grams ?? 0), 0);
		notice = `Logged ${p.name} and took ${grams(taken)}.`;
		await refreshSpools(spoolIds(p));
	}

	/** The spool a waiting slot would take from, when it holds less than the slot used. */
	function short(p: Print, s: PrintSlot): Spool | null {
		const g = gramsOf(p, s);
		const choices = choicesFor(p, s);
		const id = picked[key(p, s)] ?? choices[0]?.id;
		const spool = choices.find((x) => x.id === id);
		return spool && g != null && g > spool.remaining_weight_g ? spool : null;
	}

	async function copy() {
		copied = (await copyText(scriptLine)) ? 'yes' : 'no';
		setTimeout(() => (copied = null), 3000);
	}

	const card =
		'rounded-2xl bg-white p-4 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800';
	const small = 'text-sm font-semibold text-orange-700 dark:text-orange-400';
	const select =
		'min-w-0 flex-1 rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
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
			class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-orange-800 disabled:opacity-50"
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

<details class="{card} mb-4">
	<summary class="tap-pad cursor-pointer font-semibold">
		Log prints from your slicer with a script
	</summary>
	<div class="mt-3 space-y-3 text-sm text-slate-700 dark:text-slate-300">
		<p>
			OrcaSlicer and Bambu Studio can run a script each time they slice or export G-code. Rollcall's
			script sends the grams of each filament here, where the slice waits until it's printed: a
			connected printer reporting it, or <strong>Printed it</strong>, takes them from the right
			spool. Slicing again replaces the waiting slice. It needs Python 3.
		</p>
		<ol class="list-decimal space-y-2 pl-5">
			<li>
				Download <a href={asset('rollcall-print.py')} download class="tap-pad {small}">
					rollcall-print.py
				</a> and save it somewhere it can stay.
			</li>
			<li>
				Create an API token under <a href={resolve('/settings') + '#account'} class={small}>
					Settings › Your account
				</a>, and copy it.
			</li>
			<li>
				In the slicer, open the process settings, then <strong>
					Others › Post-processing Scripts
				</strong>, and add this line, with the script's real path and your token:
				<div class="mt-2 flex gap-2">
					<code
						class="min-w-0 flex-1 overflow-x-auto rounded-lg bg-slate-100 px-3 py-2 text-xs whitespace-nowrap select-all dark:bg-slate-800"
					>
						{scriptLine}
					</code>
					<button type="button" class={small} onclick={copy}>
						{copied === 'yes' ? 'Copied' : copied === 'no' ? 'Select it to copy' : 'Copy'}
					</button>
				</div>
				<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
					On Windows, use the full path to <code>python.exe</code>. Save the process preset so every
					print uses it.
				</p>
			</li>
			<li>
				So Rollcall knows which spool a print used, <strong>export the filament's preset</strong> from
				its tuned settings on the spool page, or pick the spool here the first time. Rollcall remembers
				the preset after that.
			</li>
		</ol>
		<p class="text-xs text-slate-500 dark:text-slate-400">
			A preset is logged by itself when its filament has one open spool (or one sealed spool).
			Otherwise the print waits here for you to pick one. If you only export what you print, add
			<code>--printed</code> to the line to take the filament straight away. A slice that isn't printed
			goes after 7 days.
		</p>
	</div>
</details>

<div class="mb-4 flex flex-wrap items-center gap-2">
	<div class="flex gap-1" role="group" aria-label="Show">
		{#each [{ id: false, label: 'All' }, { id: true, label: 'Needs a spool' }] as t (t.label)}
			<button
				type="button"
				aria-pressed={onlyPending === t.id}
				onclick={() => showPending(t.id)}
				class="rounded-full px-3 py-1.5 text-sm font-medium {onlyPending === t.id
					? 'bg-orange-700 text-white'
					: 'text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'}"
			>
				{t.label}
				{#if t.id}<span class="tabular-nums">{pendingCount}</span>{/if}
			</button>
		{/each}
	</div>
	{#if projects.length}
		<select
			class="{select} max-w-60 flex-none py-1.5"
			aria-label="Project"
			value={projectId}
			onchange={(e) => showProject(e.currentTarget.value)}
		>
			<option value="">Every project</option>
			{#each projects as pj (pj.id)}
				<option value={pj.id}>{pj.name}{pj.archived ? ' (archived)' : ''}</option>
			{/each}
		</select>
	{/if}
</div>

{#if project}
	<section class="{card} mb-4" data-write-all>
		{#if renaming}
			<form
				class="flex flex-wrap gap-2"
				onsubmit={(e) => {
					e.preventDefault();
					saveProject({ name: newName });
				}}
			>
				<input
					class="{select} py-1.5"
					aria-label="Project name"
					bind:value={newName}
					maxlength="200"
					required
				/>
				<button
					type="submit"
					class="rounded-lg bg-orange-700 px-3 py-1.5 text-sm font-semibold text-white disabled:opacity-50"
					disabled={busy === 'project'}
				>
					Save
				</button>
				<button
					type="button"
					class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
					onclick={() => (renaming = false)}
				>
					Cancel
				</button>
			</form>
		{:else}
			<div class="flex flex-wrap items-start justify-between gap-2">
				<div class="min-w-0">
					<h2 class="font-semibold break-words">
						{project.name}
						{#if project.archived}<span
								class="ml-1 rounded-full bg-slate-100 px-2 py-0.5 text-xs font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300"
							>
								archived
							</span>{/if}
					</h2>
					<p class="text-sm text-slate-600 dark:text-slate-300">
						{project.print_count}
						{project.print_count === 1
							? 'print'
							: 'prints'}{#if project.failed_count}&nbsp;({project.failed_count} failed){/if}
						· {grams(project.grams)}{#if costs(project.costs)}&nbsp;· {costs(project.costs)}{/if}
						{#if project.hours}· {project.hours} h{/if}
						{#if project.power_cost != null && project.power_currency}· {money(
								project.power_cost,
								project.power_currency
							)} power{/if}
					</p>
				</div>
				{#if confirmProjectDelete}
					<ConfirmInline
						message="Delete the project? Its prints stay."
						busy={busy === 'project'}
						onconfirm={removeProject}
						oncancel={() => (confirmProjectDelete = false)}
					/>
				{:else}
					<div class="flex flex-wrap gap-1">
						<button
							type="button"
							class="rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white"
							onclick={() => {
								newName = project.name;
								renaming = true;
							}}
						>
							Rename
						</button>
						<button
							type="button"
							class="rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white"
							disabled={busy === 'project'}
							onclick={() => saveProject({ archived: !project.archived })}
						>
							{project.archived ? 'Unarchive' : 'Archive'}
						</button>
						<button
							type="button"
							class="rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
							onclick={() => (confirmProjectDelete = true)}
						>
							Delete…
						</button>
					</div>
				{/if}
			</div>
		{/if}
		{#key project.id}
			<ProjectPlan projectId={project.id} {spools} />
		{/key}
	</section>
{/if}

{#if error}
	<Notice kind="error" class="mb-4">
		{error}
	</Notice>
{/if}
{#if notice}
	<Notice kind="success" class="mb-4">
		{notice}
	</Notice>
{/if}

{#if loading}
	<ListSkeleton rows count={4} label="Loading prints…" />
{:else if !shown.length}
	<div
		class="rounded-2xl border-2 border-dashed border-slate-300 py-12 text-center dark:border-slate-700"
	>
		<p class="font-medium">
			{onlyPending
				? 'Every print has its spool.'
				: project
					? 'No prints in this project yet.'
					: 'No prints yet.'}
		</p>
		{#if project}
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
				Pick this project on a print under Every project.
			</p>
		{:else if !onlyPending}
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
				Set up the slicer script above, or add a G-code file you printed.
			</p>
		{/if}
	</div>
{:else}
	<ul class="space-y-3" data-write-all>
		{#each shown as p (p.id)}
			<li class={card}>
				<div class="flex flex-wrap items-start justify-between gap-2">
					<div class="min-w-0">
						<h2 class="font-semibold break-words">
							{p.name}
							{#if p.outcome === 'failed'}
								<span
									class="ml-1 rounded-full bg-slate-200 px-2 py-0.5 align-middle text-xs font-medium text-slate-700 dark:bg-slate-700 dark:text-slate-200"
								>
									failed
								</span>
							{/if}
							{#if p.awaiting_print}
								<span
									class="ml-1 rounded-full bg-orange-100 px-2 py-0.5 align-middle text-xs font-medium text-orange-900 dark:bg-orange-950 dark:text-orange-100"
								>
									sliced, not printed yet
								</span>
							{/if}
						</h2>
						<p class="text-xs text-slate-500 dark:text-slate-400">
							{dateTime(printedAt(p))}
							{#if p.printer_name}· from {p.printer_name}{/if}
							{#if p.slicer}· {p.slicer}{/if}
							{#if p.printer_preset}· {p.printer_preset}{/if}
							{#if p.duration_s != null}· {duration(p.duration_s)}{/if}

							{#if printCost(p)}
								{@const c = printCost(p)!}
								·
								<span title={c.partial ? 'Only the filament with a price' : undefined}>
									{c.partial ? 'at least ' : ''}{money(c.amount, c.currency)} filament
								</span>
							{/if}
							{#if p.power_cost != null && p.power_currency}
								·
								<span title="Electricity, from the printer's watts and your rate per kWh">
									{money(p.power_cost, p.power_currency)} power
								</span>
							{/if}
							{#if printTotal(p)}
								{@const c = printTotal(p)!}
								·
								<span class="font-medium text-slate-700 dark:text-slate-200">
									{c.partial ? 'at least ' : ''}{money(c.amount, c.currency)} total
								</span>
							{/if}
						</p>
					</div>
					{#if confirmDelete === p.id}
						<ConfirmInline
							message={p.awaiting_print
								? 'Remove this slice? It took no filament.'
								: 'Delete and put the filament back?'}
							busy={busy === p.id}
							onconfirm={() => removePrint(p)}
							oncancel={() => (confirmDelete = null)}
						/>
					{:else if p.awaiting_print}
						<div class="flex flex-wrap items-center gap-2">
							<button
								type="button"
								class="rounded-lg bg-orange-700 px-3 py-1.5 text-sm font-semibold text-white hover:bg-orange-800 disabled:opacity-50"
								disabled={busy !== null}
								title="Take its filament off the spools now."
								onclick={() => markPrinted(p)}
							>
								Printed it
							</button>
							<button
								type="button"
								class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
								onclick={() => (confirmDelete = p.id)}
							>
								Remove
							</button>
						</div>
					{:else}
						<div class="flex flex-wrap items-center gap-2">
							{#if ready(p).length > 1}
								<button
									type="button"
									class="rounded-lg bg-orange-700 px-3 py-1.5 text-sm font-semibold text-white hover:bg-orange-800 disabled:opacity-50"
									disabled={busy !== null}
									onclick={() => takeAll(p)}
								>
									Take all {grams(ready(p).reduce((g, s) => g + (gramsOf(p, s) ?? 0), 0))}
								</button>
							{/if}
							<button
								type="button"
								class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
								onclick={() => (confirmDelete = p.id)}
							>
								Didn't print it…
							</button>
						</div>
					{/if}
				</div>

				{#if p.awaiting_print}
					<p class="mt-2 text-sm text-slate-600 dark:text-slate-400">
						When a connected printer reports it, or you tap Printed it, its filament comes off your
						spools. Slicing it again replaces it, and it goes after 7 days if it isn't printed.
					</p>
					{#if tempName(p.name)}
						<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
							The slicer gave it a temporary file name, so it can't be matched by name: the next
							print a connected printer reports within a day is taken as this one, under that
							print's name.
						</p>
					{/if}
				{/if}
				<ul class="mt-3 divide-y divide-slate-200 dark:divide-slate-800">
					{#each p.slots as s (s.slot)}
						{@const k = key(p, s)}
						<li class="py-2">
							<div class="flex items-center gap-3">
								<ColorSwatch hex={s.color_hex} size="sm" label={s.filament_type ?? 'Filament'} />
								<div class="min-w-0 flex-1">
									<p class="truncate text-sm font-medium">
										{s.profile_name ?? `Filament ${s.slot}`}
									</p>
									<p class="text-xs text-slate-500 dark:text-slate-400">
										{s.printer_slot_label ?? `Slot ${s.slot}`}{#if s.filament_type}&nbsp;· {s.filament_type}{/if}
									</p>
								</div>
								{#if s.grams != null}
									<span class="text-sm font-semibold tabular-nums">{grams(s.grams)}</span>
								{:else if s.status === 'pending'}
									<span
										class="rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-800 dark:bg-amber-950 dark:text-amber-200"
									>
										needs grams
									</span>
								{/if}
							</div>

							{#if s.status === 'logged'}
								<div class="mt-1 flex flex-wrap items-center justify-between gap-2 pl-9 text-sm">
									{#if s.spool && s.spool_id}
										<a
											href={resolve('/spools/[id]', { id: s.spool_id })}
											class="tap-pad min-w-0 truncate text-emerald-700 hover:underline dark:text-emerald-400"
										>
											✓ Taken from {spoolLabel(s.spool)}{s.cost != null && s.currency
												? ` · ${money(s.cost, s.currency)}`
												: ''}
										</a>
									{:else if s.used}
										<!-- The spool is gone; what it was and cost is kept with the print. -->
										<span class="min-w-0 break-words text-emerald-700 dark:text-emerald-400">
											✓ Taken from {s.used.brand_name}
											{s.used.material_code} · {s.used.color_name}{s.cost != null && s.currency
												? ` · ${money(s.cost, s.currency)}`
												: ''}
											<span class="text-slate-500 dark:text-slate-400">(spool deleted)</span>
										</span>
									{:else}
										<span class="text-emerald-700 dark:text-emerald-400">✓ Logged</span>
									{/if}
									<button
										type="button"
										class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
										disabled={busy === k}
										onclick={() => act(k, () => api.undoPrintSlot(p.id, s.slot))}
									>
										Undo
									</button>
								</div>
							{:else if s.status === 'skipped'}
								<div class="mt-1 flex items-center justify-between gap-2 pl-9 text-sm">
									<span class="text-slate-500 dark:text-slate-400">Skipped</span>
									<button
										type="button"
										class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 dark:text-slate-400"
										disabled={busy === k}
										onclick={() => act(k, () => api.undoPrintSlot(p.id, s.slot))}
									>
										Undo
									</button>
								</div>
							{:else if !p.awaiting_print}
								{@const choices = choicesFor(p, s)}
								{@const g = gramsOf(p, s)}
								<div class="mt-2 space-y-2 pl-9">
									{#if s.grams == null}
										<label class="block text-xs text-slate-600 dark:text-slate-300">
											{p.printer_id
												? 'The printer didn’t say how much this used, so enter it'
												: 'Enter what it used'}, from the slicer or the printer’s screen.
											<span class="mt-1 flex items-center gap-2">
												<input
													type="number"
													inputmode="decimal"
													min="0.01"
													step="0.01"
													placeholder="Grams"
													aria-label="Grams used from slot {s.slot}"
													value={k in typed ? (typed[k] ?? '') : (s.estimated_grams ?? '')}
													oninput={(e) => {
														const v = e.currentTarget.valueAsNumber;
														typed[k] = Number.isNaN(v) ? null : v;
													}}
													class="w-28 rounded-lg border-0 bg-white px-3 py-1.5 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700"
												/>
												g
											</span>
											<GramsEstimate slot={s} />
										</label>
									{/if}
									{#if choices.length}
										{@const low = short(p, s)}
										{#if low}
											<p class="text-xs text-amber-700 dark:text-amber-400" role="status">
												That's more than this spool has left ({grams(low.remaining_weight_g)}).
												Taking it marks the spool as used up.
											</p>
										{/if}
										<div class="flex flex-wrap gap-2">
											<SpoolPicker
												class="w-full basis-full"
												label="Spool for slot {s.slot}"
												spools={choices}
												value={picked[k] ?? choices[0].id}
												onpick={(id) => {
													if (id) picked[k] = id;
												}}
											/>
											<button
												type="button"
												class="rounded-lg bg-orange-700 px-3 py-2 text-sm font-semibold text-white disabled:opacity-50"
												disabled={busy === k || g == null}
												onclick={() => log(p, s)}
											>
												{g == null ? 'Take' : `Take ${grams(g)}`}
											</button>
											<button
												type="button"
												class="rounded-lg px-3 py-2 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
												disabled={busy === k}
												onclick={() =>
													act(k, () => api.assignPrintSlot(p.id, s.slot, { skip: true }))}
											>
												Skip
											</button>
											{#if p.slots.length > 1}
												<button
													type="button"
													class="rounded-lg px-3 py-2 text-sm font-semibold text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
													disabled={busy === k}
													onclick={() => act(k, () => api.removePrintSlot(p.id, s.slot))}
												>
													Remove
												</button>
											{/if}
										</div>
										{#if s.profile_name}
											<label
												class="flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300"
											>
												<input
													type="checkbox"
													class="size-4 accent-orange-600"
													checked={remember[k] ?? true}
													onchange={(e) => (remember[k] = e.currentTarget.checked)}
												/>
												{#if s.color_hex}
													<span>
														Next time “{s.profile_name}” prints in this color{' '}
														<ColorSwatch hex={s.color_hex} size="xs" class="align-[-2px]" />, take
														it from this spool's filament by itself
													</span>
												{:else}
													Next time, use this spool's filament for “{s.profile_name}” by itself
												{/if}
											</label>
										{/if}
									{:else}
										<p class="text-sm text-slate-500 dark:text-slate-400">
											No open or sealed spools to take it from.
											<button
												type="button"
												class={small}
												onclick={() =>
													act(k, () => api.assignPrintSlot(p.id, s.slot, { skip: true }))}
											>
												Skip
											</button>
											{#if p.slots.length > 1}
												·
												<button
													type="button"
													class={small}
													onclick={() => act(k, () => api.removePrintSlot(p.id, s.slot))}
												>
													Remove
												</button>
											{/if}
										</p>
									{/if}
								</div>
							{/if}
						</li>
					{/each}
				</ul>

				<div
					class="mt-2 flex flex-wrap items-center gap-2 border-t border-slate-200 pt-3 text-sm dark:border-slate-800"
				>
					{#if naming === p.id}
						<form
							class="flex min-w-0 flex-1 flex-wrap gap-2"
							onsubmit={(e) => {
								e.preventDefault();
								addProject(p);
							}}
						>
							<input
								class="{select} py-1.5"
								aria-label="New project name"
								placeholder="New project name"
								bind:value={newName}
								maxlength="200"
								required
							/>
							<button
								type="submit"
								class="rounded-lg bg-orange-700 px-3 py-1.5 text-sm font-semibold text-white disabled:opacity-50"
								disabled={busy === p.id}
							>
								Add
							</button>
							<button
								type="button"
								class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
								onclick={() => (naming = null)}
							>
								Cancel
							</button>
						</form>
					{:else}
						<select
							class="{select} basis-full py-1.5 sm:max-w-60 sm:basis-0"
							aria-label="Project for {p.name}"
							value={p.project_id ?? ''}
							disabled={busy === p.id}
							onchange={(e) => {
								const v = e.currentTarget.value;
								if (v === '+') {
									e.currentTarget.value = p.project_id ?? '';
									newName = '';
									naming = p.id;
								} else setPrint(p, { project_id: v || null });
							}}
						>
							<option value="">No project</option>
							{#each projects.filter((x) => !x.archived || x.id === p.project_id) as pj (pj.id)}
								<option value={pj.id}>{pj.name}</option>
							{/each}
							<option value="+">+ New project…</option>
						</select>
						{#if models.length || p.model_id}
							<select
								class="{select} basis-full py-1.5 sm:max-w-60 sm:basis-0"
								aria-label="Model for {p.name}"
								value={p.model_id ?? ''}
								disabled={busy === p.id}
								onpointerdown={() => (choosingModel = p.id)}
								onfocus={() => (choosingModel = p.id)}
								onchange={(e) => {
									const v = e.currentTarget.value || null;
									act(p.id, () => api.setPrintModel(p.id, v));
								}}
							>
								<option value="">No model</option>
								{#if p.model_id}
									<option value={p.model_id}>{p.model_name}</option>
								{/if}
								<!-- The other models are listed once the menu is reached for:
								     a long library on every print would slow the whole page. -->
								{#if choosingModel === p.id}
									{#each models as m (m.id)}
										{#if m.id !== p.model_id}<option value={m.id}>{m.name}</option>{/if}
									{/each}
								{/if}
							</select>
							{#if p.model_id}
								<a
									href={resolve('/models/[id]', { id: p.model_id })}
									class="self-center text-sm font-semibold text-orange-700 hover:underline dark:text-orange-400"
								>
									View model
								</a>
							{/if}
						{/if}
						{#if !p.awaiting_print}
							<button
								type="button"
								class="rounded-lg px-3 py-1.5 font-medium text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
								disabled={busy === p.id || p.slots.length >= 32}
								title="Add a filament this print used that isn't listed, then enter its grams and spool."
								onclick={() => act(p.id, () => api.addPrintSlot(p.id))}
							>
								+ Add filament
							</button>
							<button
								type="button"
								aria-pressed={p.outcome === 'failed'}
								class="rounded-lg px-3 py-1.5 font-medium ring-1 disabled:opacity-50 {p.outcome ===
								'failed'
									? 'bg-slate-700 text-white ring-slate-700 dark:bg-slate-200 dark:text-slate-900'
									: 'text-slate-700 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'}"
								disabled={busy === p.id}
								title="A failed print still used its filament; Stats shows how much went to waste."
								onclick={() => setPrint(p, { failed: p.outcome !== 'failed' })}
							>
								{p.outcome === 'failed' ? '✕ Failed' : 'Mark failed'}
							</button>
							<button
								type="button"
								class="rounded-lg px-3 py-1.5 font-medium text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
								disabled={busy === p.id}
								title="Log this print once more, taking the same filament from the same spools."
								onclick={() => printAgain(p)}
							>
								Print again
							</button>
							<button
								type="button"
								class="rounded-lg px-3 py-1.5 font-medium text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
								disabled={busy === p.id}
								title="How long it ran, for what it cost in power."
								onclick={() => (timing === p.id ? (timing = null) : startTiming(p))}
							>
								{p.duration_s == null ? 'Add time' : 'Change time'}
							</button>
						{/if}
					{/if}
				</div>
				{#if timing === p.id}
					<form class="mt-2 flex flex-wrap items-end gap-2" onsubmit={(e) => saveTime(e, p)}>
						<label class="w-20">
							<span class="text-xs font-medium text-slate-600 dark:text-slate-300">Hours</span>
							<input
								type="number"
								inputmode="numeric"
								min="0"
								step="1"
								bind:value={hours}
								class="mt-1 w-full rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-900"
							/>
						</label>
						<label class="w-20">
							<span class="text-xs font-medium text-slate-600 dark:text-slate-300">Minutes</span>
							<input
								type="number"
								inputmode="numeric"
								min="0"
								max="59"
								step="1"
								bind:value={minutes}
								class="mt-1 w-full rounded-lg border border-slate-300 bg-white px-2 py-1.5 text-sm dark:border-slate-700 dark:bg-slate-900"
							/>
						</label>
						<button
							type="submit"
							disabled={busy === p.id}
							class="rounded-lg bg-orange-700 px-3 py-1.5 text-sm font-semibold text-white disabled:opacity-50"
						>
							Save
						</button>
						<button
							type="button"
							class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
							onclick={() => (timing = null)}
						>
							Cancel
						</button>
					</form>
				{/if}
			</li>
		{/each}
	</ul>
	{#if next}
		<!-- More to load: it comes by itself near the end of the list, and the
		     button is there for when it doesn't. -->
		<div class="mt-4 flex flex-col items-center gap-2 text-sm" aria-live="polite">
			{#if moreError}
				<Notice kind="error">{moreError}</Notice>
			{/if}
			<p class="text-slate-600 dark:text-slate-400">
				Showing {shown.length.toLocaleString()}{total !== null
					? ` of ${total.toLocaleString()}`
					: ''} prints
			</p>
			<button
				type="button"
				onclick={loadMore}
				disabled={loadingMore}
				class="rounded-lg px-4 py-2 font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
			>
				{loadingMore ? 'Loading…' : 'Load more'}
			</button>
			{#key prints.length}
				<div use:nearEnd aria-hidden="true"></div>
			{/key}
		</div>
	{/if}
{/if}

<LogPrintDialog bind:open={loggingByHand} onLogged={loggedByHand} />
