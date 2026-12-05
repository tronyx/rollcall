<script lang="ts">
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Activity } from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { dateTime, dayOf } from '#lib/util/format.ts';
	import { onMount } from 'svelte';

	const PAGE = 50;
	let entries = $state<Activity[]>([]);
	let loading = $state(true);
	let more = $state(false);
	let fetching = $state(false);
	let error = $state<string | null>(null);
	// Only what other people did, or only yours.
	let who = $state<'all' | 'me' | 'others'>('all');

	async function load() {
		try {
			// Keep as many as are showing, so live updates don't cut the list short.
			const n = Math.max(PAGE, entries.length);
			const page = await api.activity({ limit: n });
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
		return onLiveChange(['spools', 'prints', 'locations'], load);
	});

	const shown = $derived(entries.filter((a) => who === 'all' || (who === 'me') === a.by_me));
	// Entries grouped by day, newest first.
	const days = $derived.by(() => {
		const out: { day: string; items: Activity[] }[] = [];
		for (const a of shown) {
			const day = dayOf(a.created_at);
			if (out.at(-1)?.day === day) out.at(-1)!.items.push(a);
			else out.push({ day, items: [a] });
		}
		return out;
	});

	const verbs: Record<Activity['action'], string> = {
		added: 'added',
		changed: 'changed',
		moved: 'moved',
		weight: 'updated the weight of',
		deleted: 'deleted',
		merged: 'merged',
		split: 'took out a spool of',
		printed: 'logged the print',
		unprinted: 'deleted the print'
	};
	// What kind of change it was, as an icon as well as a color.
	const green = 'text-emerald-700 dark:text-emerald-400';
	const blue = 'text-sky-700 dark:text-sky-400';
	const red = 'text-red-700 dark:text-red-400';
	const marks: Record<Activity['action'], { icon: IconName; tint: string }> = {
		added: { icon: 'plus', tint: green },
		changed: { icon: 'pencil', tint: blue },
		moved: { icon: 'move', tint: 'text-violet-700 dark:text-violet-400' },
		weight: { icon: 'scale', tint: 'text-amber-700 dark:text-amber-400' },
		deleted: { icon: 'trash', tint: red },
		merged: { icon: 'merge', tint: blue },
		split: { icon: 'split', tint: blue },
		printed: { icon: 'printer', tint: 'text-orange-700 dark:text-orange-400' },
		unprinted: { icon: 'trash', tint: red }
	};
	const otherMark = { icon: 'clock' as IconName, tint: 'text-slate-500 dark:text-slate-400' };
	function actor(a: Activity): string {
		if (a.by_me) return 'You';
		if (a.actor_username) return a.actor_username;
		return a.action === 'printed' ? 'A printer' : 'Someone';
	}
	const time = (iso: string) =>
		new Date(iso).toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
</script>

<svelte:head>
	<title>Activity · Rollcall</title>
</svelte:head>

<header class="mb-4 flex flex-wrap items-center justify-between gap-3">
	<h1 class="text-xl font-bold tracking-tight">Activity</h1>
	<div class="flex gap-1" role="group" aria-label="Whose changes">
		{#each [['all', 'Everyone'], ['me', 'You'], ['others', 'Others']] as [value, label] (value)}
			<button
				type="button"
				aria-pressed={who === value}
				onclick={() => (who = value as typeof who)}
				class="rounded-full px-3 py-1.5 text-sm font-medium whitespace-nowrap {who === value
					? 'bg-orange-700 text-white'
					: 'text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'}"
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
{:else if shown.length === 0}
	<div
		class="rounded-2xl border-2 border-dashed border-slate-300 px-4 py-12 text-center dark:border-slate-700"
	>
		<p class="font-medium">Nothing yet</p>
		<p class="mx-auto mt-1 max-w-md text-sm text-slate-500 dark:text-slate-400">
			Changes to spools and prints show here as they happen.
		</p>
	</div>
{:else}
	<div class="space-y-5">
		{#each days as d (d.day)}
			<section>
				<h2
					class="mb-2 text-xs font-semibold tracking-wide text-slate-500 uppercase dark:text-slate-400"
				>
					{d.day}
				</h2>
				<ol
					class="divide-y divide-slate-100 overflow-hidden rounded-2xl bg-white shadow-sm ring-1 ring-slate-200 dark:divide-slate-800 dark:bg-slate-900 dark:ring-slate-800"
				>
					{#each d.items as a (a.id)}
						{@const mark = marks[a.action] ?? otherMark}
						<li class="flex gap-3 px-4 py-3 text-sm">
							<MenuIcon name={mark.icon} class="mt-0.5 size-4 shrink-0 {mark.tint}" />
							<div class="min-w-0 flex-1">
								<p>
									<span class="font-semibold">{actor(a)}</span>
									{verbs[a.action] ?? a.action}
									{#if a.spool_id}
										<a
											href={resolve('/spools/[id]', { id: a.spool_id })}
											class="tap-pad font-medium text-orange-800 hover:underline dark:text-orange-300"
										>
											{a.subject}
										</a>
									{:else if a.print_id}
										<a
											href={resolve('/prints')}
											class="tap-pad font-medium text-orange-800 hover:underline dark:text-orange-300"
										>
											{a.subject}
										</a>
									{:else}
										<span class="font-medium">{a.subject}</span>
									{/if}
									{#if a.owner_username}
										<span class="text-slate-500 dark:text-slate-400">({a.owner_username}'s)</span>
									{/if}
								</p>
								{#if a.detail}
									<p class="mt-0.5 text-slate-600 dark:text-slate-300">{a.detail}</p>
								{/if}
							</div>
							<time
								datetime={a.created_at}
								title={dateTime(a.created_at)}
								class="shrink-0 text-xs text-slate-500 tabular-nums dark:text-slate-400"
							>
								{time(a.created_at)}
							</time>
						</li>
					{/each}
				</ol>
			</section>
		{/each}
	</div>
	{#if more}
		<div class="mt-4 text-center">
			<button
				type="button"
				onclick={loadMore}
				disabled={fetching}
				class="rounded-lg px-4 py-2 text-sm font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
			>
				{fetching ? 'Loading…' : 'Show older'}
			</button>
		</div>
	{/if}
{/if}
