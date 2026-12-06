<script lang="ts">
	// The spools on the dashboard, as cards or as rows, with the next page
	// loaded as the end of the list comes near.
	import type { Spool } from '#lib/api/types.ts';
	import Notice from '#lib/components/Notice.svelte';
	import SpoolCard from '#lib/components/SpoolCard.svelte';
	import SpoolRow from '#lib/components/SpoolRow.svelte';
	import type { SpoolList } from '#lib/state/spoolList.svelte.ts';

	let {
		list,
		compact,
		selecting,
		picked,
		onpick,
		onchanged,
		onbuyagain,
		onlogseveral
	}: {
		list: SpoolList;
		/** Rows, not cards. */
		compact: boolean;
		selecting: boolean;
		/** The ids picked while selecting. */
		picked: ReadonlySet<string>;
		onpick: (id: string) => void;
		/** A card changed its spool. */
		onchanged: (spool: Spool) => void;
		onbuyagain: (spool: Spool) => void;
		onlogseveral: (spool: Spool) => void;
	} = $props();

	// Yours first, then each person's who shared some with you, so it is
	// plain whose a spool is. One group needs no heading. The server sends
	// them in this order, so a group is whole before the next one starts.
	const groups = $derived.by(() => {
		const byOwner = new Map<string, Spool[]>();
		for (const s of list.spools) {
			const key = s.owner_username ?? '';
			const list = byOwner.get(key);
			if (list) list.push(s);
			else byOwner.set(key, [s]);
		}
		const out: { key: string; title: string; spools: Spool[] }[] = [];
		const mine = byOwner.get('');
		if (mine) out.push({ key: '', title: 'Your spools', spools: mine });
		// The other owners in the order the server sent them (by name), so
		// a page that arrives later never lands above one already shown.
		for (const [o, theirs] of byOwner) {
			if (o !== '') out.push({ key: o, title: `Shared with you by ${o}`, spools: theirs });
		}
		return out;
	});

	/** Loads the next page when the end of the list comes near the screen. */
	function nearEnd(node: HTMLElement) {
		if (typeof IntersectionObserver === 'undefined') return;
		const io = new IntersectionObserver(
			(entries) => {
				if (entries.some((e) => e.isIntersecting) && !list.moreError) list.more();
			},
			{ rootMargin: '600px' }
		);
		io.observe(node);
		return { destroy: () => io.disconnect() };
	}
</script>

<div class="space-y-4 pb-[calc(1.5rem+env(safe-area-inset-bottom))] sm:pb-0">
	{#each groups as g (g.key)}
		<section aria-label={g.title}>
			{#if groups.length > 1 || g.key}
				<h2
					class="mb-2 flex items-baseline gap-2 text-sm font-semibold text-slate-700 dark:text-slate-200"
				>
					{g.title}
					{#if !list.next}
						<!-- Only once they are all loaded is this how many there are. -->
						<span class="font-normal text-slate-500 tabular-nums dark:text-slate-400">
							{g.spools.length}
						</span>
					{/if}
				</h2>
			{/if}
			{#if compact}
				<div
					class="overflow-hidden rounded-2xl bg-white shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800"
				>
					<!-- Column names, lined up with SpoolRow's columns. Each row already says
					     what its values are, so a screen reader skips these. -->
					<div
						class="flex items-center gap-3 border-b border-slate-200 px-3 py-1.5 text-xs font-medium text-slate-600 dark:border-slate-800 dark:text-slate-400"
						aria-hidden="true"
					>
						{#if selecting}<span class="w-5 shrink-0"></span>{/if}
						<span class="w-6 shrink-0"></span>
						<span class="min-w-0 flex-1">Spool</span>
						<span class="hidden w-20 shrink-0 sm:block">Status</span>
						<span class="hidden w-16 shrink-0 text-right md:block">Length</span>
						<span class="w-24 shrink-0 text-right">Left</span>
					</div>
					<ul class="divide-y divide-slate-100 dark:divide-slate-800">
						{#each g.spools as spool (spool.id)}
							<SpoolRow {spool} {selecting} selected={picked.has(spool.id)} onSelect={onpick} />
						{/each}
					</ul>
				</div>
			{:else}
				<div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
					{#each g.spools as spool (spool.id)}
						<SpoolCard
							{spool}
							onChanged={onchanged}
							{selecting}
							selected={picked.has(spool.id)}
							onSelect={onpick}
							onBuyAgain={onbuyagain}
							onLogSeveral={onlogseveral}
						/>
					{/each}
				</div>
			{/if}
		</section>
	{/each}
	{#if list.next}
		<!-- More to load: it comes by itself near the end of the list, and
		     the button is there for when it doesn't. -->
		<div class="flex flex-col items-center gap-2 py-2 text-sm" aria-live="polite">
			{#if list.moreError}
				<Notice kind="error">{list.moreError}</Notice>
			{/if}
			<p class="text-slate-600 dark:text-slate-400">
				Showing {list.spools.length.toLocaleString()}{list.total !== null
					? ` of ${list.total.toLocaleString()}`
					: ''} spools
			</p>
			<button
				type="button"
				onclick={() => list.more()}
				disabled={list.loadingMore}
				class="rounded-lg px-4 py-2 font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
			>
				{list.loadingMore ? 'Loading…' : 'Load more'}
			</button>
			{#key list.spools.length}
				<div use:nearEnd aria-hidden="true"></div>
			{/key}
		</div>
	{/if}
</div>
