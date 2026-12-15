<script lang="ts">
	import ActivityConsole from '#lib/components/ActivityConsole.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Activity } from '#lib/api/types.ts';
	import { onLiveChange, onLiveStatus, type LiveStatus } from '#lib/state/live.ts';
	import { onMount } from 'svelte';

	const PAGE = 50;
	let entries = $state<Activity[]>([]);
	let loading = $state(true);
	let more = $state(false);
	let fetching = $state(false);
	let error = $state<string | null>(null);
	// Only what other people did, or only yours.
	let who = $state<'all' | 'me' | 'others'>('all');
	let status = $state<LiveStatus>('connecting');
	// What arrived since the page loaded slides in; the first load doesn't.
	let known: Set<string> | null = null;
	let fresh = $state<ReadonlySet<string>>(new Set());

	async function load() {
		try {
			// Keep as many as are showing, so live updates don't cut the list short.
			const n = Math.max(PAGE, entries.length);
			const page = await api.activity({ limit: n });
			if (known) fresh = new Set(page.filter((a) => !known!.has(a.id)).map((a) => a.id));
			known = new Set(page.map((a) => a.id));
			entries = page;
			more = page.length === n;
			error = null;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the activity.';
		} finally {
			loading = false;
		}
	}

	async function loadMore() {
		const last = entries.at(-1);
		if (!last) return;
		fetching = true;
		try {
			const page = await api.activity({ before: last.id, limit: PAGE });
			for (const a of page) known?.add(a.id);
			entries = [...entries, ...page];
			more = page.length === PAGE;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load more.';
		} finally {
			fetching = false;
		}
	}

	onMount(() => {
		load();
		const stopStatus = onLiveStatus((s) => (status = s));
		const stop = onLiveChange(['spools', 'prints', 'locations'], load);
		return () => {
			stop();
			stopStatus();
		};
	});

	const shown = $derived(entries.filter((a) => who === 'all' || (who === 'me') === a.by_me));
</script>

<svelte:head>
	<title>Activity · Rollcall</title>
</svelte:head>

<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
	<PageTitle eyebrow="Live" title="Activity" />
	<div class="flex gap-1" role="group" aria-label="Whose changes">
		{#each [['all', 'Everyone'], ['me', 'You'], ['others', 'Others']] as [value, label] (value)}
			<button
				type="button"
				aria-pressed={who === value}
				onclick={() => {
					who = value as typeof who;
					// What slid in already shouldn't slide in again when the list redraws.
					fresh = new Set();
				}}
				class="pill-tab whitespace-nowrap {who === value ? 'pill-tab-on' : ''}"
			>
				{label}
			</button>
		{/each}
	</div>
</header>
<p class="mb-4 text-sm text-slate-500 dark:text-slate-400">
	Who added, moved, weighed, printed with or deleted what, in your inventory and the locations
	shared with you.
</p>

{#if error}
	<Notice kind="error" class="mb-4">
		{error}
	</Notice>
{/if}

{#if loading}
	<ListSkeleton rows count={5} label="Loading activity…" />
{:else}
	<ActivityConsole entries={shown} {fresh} {status} filtered={entries.length > 0} />
	{#if more}
		<div class="mt-4 text-center">
			<button
				type="button"
				onclick={loadMore}
				disabled={fetching}
				class="btn-outline px-4 py-2 font-semibold"
			>
				{fetching ? 'Loading…' : 'Show older'}
			</button>
		</div>
	{/if}
{/if}
