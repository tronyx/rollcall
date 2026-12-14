<script lang="ts">
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';
	import { resolve } from '$app/paths';
	import type { Activity } from '#lib/api/types.ts';
	import type { LiveStatus } from '#lib/state/live.ts';
	import { dateTime, dayOf } from '#lib/util/format.ts';

	// The activity as a console, like the one on the website: dark in every
	// mode (the `dark` class gives everything inside it the dark colors), with
	// the theme's accent, monospace times, and new entries sliding in.
	let {
		entries,
		fresh,
		status,
		filtered = false
	}: {
		entries: Activity[];
		/** Entries that arrived since the page loaded, which slide in. */
		fresh: ReadonlySet<string>;
		status: LiveStatus;
		/** There is activity, but the You or Others filter hides all of it. */
		filtered?: boolean;
	} = $props();

	// Entries grouped by day, newest first.
	const days = $derived.by(() => {
		const out: { day: string; items: Activity[] }[] = [];
		for (const a of entries) {
			const day = dayOf(a.created_at);
			if (out.at(-1)?.day === day) out.at(-1)!.items.push(a);
			else out.push({ day, items: [a] });
		}
		return out;
	});

	const verbs: Record<string, string> = {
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
	// What kind of change it was, as an icon as well as a color, each kind in
	// its own color as on the website: prints green, weights amber, and so on.
	// The theme's accent is kept for the links.
	const blue = 'text-sky-400';
	const red = 'text-red-400';
	const marks: Record<string, { icon: IconName; tint: string }> = {
		added: { icon: 'plus', tint: 'text-cyan-400' },
		changed: { icon: 'pencil', tint: blue },
		moved: { icon: 'move', tint: 'text-violet-400' },
		weight: { icon: 'scale', tint: 'text-amber-400' },
		deleted: { icon: 'trash', tint: red },
		merged: { icon: 'merge', tint: blue },
		split: { icon: 'split', tint: 'text-fuchsia-400' },
		printed: { icon: 'printer', tint: 'text-emerald-400' },
		unprinted: { icon: 'trash', tint: red }
	};
	const otherMark = { icon: 'clock' as IconName, tint: 'text-slate-400' };
	function actor(a: Activity): string {
		if (a.by_me) return 'You';
		if (a.actor_username) return a.actor_username;
		return a.action === 'printed' ? 'A printer' : 'Someone';
	}
	const time = (iso: string) =>
		new Date(iso).toLocaleTimeString(undefined, {
			hour: 'numeric',
			minute: '2-digit',
			second: '2-digit'
		});
	const said: Record<LiveStatus, string> = {
		connected: 'live',
		connecting: 'connecting…',
		reconnecting: 'reconnecting…'
	};
</script>

<section
	class="dark overflow-hidden rounded-2xl bg-slate-900 text-slate-100 shadow-2xl ring-1 ring-line [color-scheme:dark]"
	aria-label="Activity"
>
	<div
		class="flex items-center gap-3 border-b border-line-soft bg-slate-950/40 px-4 py-2.5 font-mono text-xs text-slate-400"
	>
		<span class="flex gap-1.5" aria-hidden="true">
			<i class="size-2.5 rounded-full bg-slate-700"></i>
			<i class="size-2.5 rounded-full bg-slate-700"></i>
			<i class="size-2.5 rounded-full bg-slate-700"></i>
		</span>
		<span>activity</span>
		<span aria-hidden="true">·</span>
		<span
			role="status"
			class="inline-flex items-center gap-1.5 {status === 'connected'
				? 'text-emerald-400'
				: 'text-amber-400'}"
		>
			<span
				class="size-1.5 rounded-full {status === 'connected'
					? 'animate-pulse bg-emerald-400'
					: 'bg-amber-400'}"
				aria-hidden="true"
			></span>
			{said[status]}
		</span>
	</div>

	{#if entries.length === 0 && filtered}
		<p class="px-4 py-10 font-mono text-sm text-slate-400">
			<span class="text-orange-400" aria-hidden="true">$</span> Nothing matches this filter.
		</p>
	{:else if entries.length === 0}
		<p class="px-4 py-10 font-mono text-sm text-slate-400">
			<span class="text-orange-400" aria-hidden="true">$</span> Waiting for activity<span
				class="ml-0.5 inline-block w-2 animate-pulse bg-slate-400"
				aria-hidden="true"
			>
				&nbsp;
			</span>
			<span class="mt-2 block font-sans text-slate-500">
				Changes to spools and prints show here as they happen.
			</span>
		</p>
	{:else}
		<div class="pb-2">
			{#each days as d (d.day)}
				<h2 class="stat-label flex items-center gap-3 px-4 pt-4 pb-2 text-slate-500">
					<span>{d.day}</span>
					<span class="h-px flex-1 bg-slate-800" aria-hidden="true"></span>
				</h2>
				<ol class="px-2">
					{#each d.items as a (a.id)}
						{@const mark = marks[a.action] ?? otherMark}
						<li
							class="relative grid grid-cols-[6rem_1rem_minmax(0,1fr)] items-start gap-x-3 rounded-lg border-l-2 px-2 py-2 text-sm not-first:before:absolute not-first:before:inset-x-2 not-first:before:top-0 not-first:before:h-px not-first:before:bg-slate-800/70 {a.action ===
							'printed'
								? 'border-emerald-400 bg-emerald-400/8'
								: 'border-transparent'}"
							class:feed-in={fresh.has(a.id)}
						>
							<time
								datetime={a.created_at}
								title={dateTime(a.created_at)}
								class="pt-px font-mono text-xs whitespace-nowrap text-slate-400 tabular-nums"
							>
								{time(a.created_at)}
							</time>
							<MenuIcon name={mark.icon} class="mt-0.5 size-4 shrink-0 {mark.tint}" />
							<div class="min-w-0">
								<p class="break-words text-slate-300">
									<span class="font-semibold text-white">{actor(a)}</span>
									{verbs[a.action] ?? a.action}
									{#if a.color_hex}
										<ColorSwatch
											hex={a.color_hex}
											size="xs"
											surface="dark"
											class="mr-0.5 align-[-0.15em]"
										/>
									{/if}
									{#if a.spool_id}
										<a
											href={resolve('/spools/[id]', { id: a.spool_id })}
											class="tap-pad font-medium text-orange-300 hover:underline"
										>
											{a.subject}
										</a>
									{:else if a.print_id}
										<a
											href={resolve('/prints')}
											class="tap-pad font-medium text-orange-300 hover:underline"
										>
											{a.subject}
										</a>
									{:else}
										<span class="font-medium text-white">{a.subject}</span>
									{/if}
									{#if a.owner_username}
										<span class="text-slate-400">({a.owner_username}'s)</span>
									{/if}
								</p>
								{#if a.detail}
									<p class="mt-0.5 font-mono text-xs break-words {mark.tint}">{a.detail}</p>
								{/if}
							</div>
						</li>
					{/each}
				</ol>
			{/each}
		</div>
	{/if}
</section>
