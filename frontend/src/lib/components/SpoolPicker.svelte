<script lang="ts">
	// A spool picker you can type in: the list narrows to the spools whose
	// brand, material, color, label or location match every word typed.
	import type { Spool } from '#lib/api/types.ts';
	import { grams } from '#lib/util/format.ts';
	import ColorSwatch from './ColorSwatch.svelte';
	import { spoolLabel, spoolWhere } from '#lib/util/prints.ts';
	import { dayOf } from '#lib/util/format.ts';
	import { searchSpools } from '#lib/util/spoolSearch.ts';

	let {
		spools,
		value,
		onpick,
		label,
		none = null,
		disabled = false,
		class: cls = ''
	}: {
		/** The choices, best first. */
		spools: Spool[];
		value: string | null | undefined;
		onpick: (id: string | null) => void;
		/** What the field is for, for screen readers. */
		label: string;
		/** When set, an option with this text picks no spool. */
		none?: string | null;
		disabled?: boolean;
		class?: string;
	} = $props();

	const uid = $props.id();
	let open = $state(false);
	let query = $state('');
	let active = $state(0);
	let listEl = $state<HTMLUListElement>();
	let inputEl = $state<HTMLInputElement>();

	// The list floats over the page, not inside what holds the field: in a
	// dialog or a card that scrolls it would be cut off after two rows. It
	// opens below the field, or above it when there's more room there, as
	// tall as fits, up to 20 rows' worth.
	let place = $state('');
	function measure() {
		if (!inputEl) return;
		const r = inputEl.getBoundingClientRect();
		const gap = 4;
		const margin = 8;
		const below = window.innerHeight - r.bottom - gap - margin;
		const above = r.top - gap - margin;
		const up = below < 240 && above > below;
		const height = Math.max(120, Math.min(560, up ? above : below));
		const vertical = up
			? `bottom: ${window.innerHeight - r.top + gap}px;`
			: `top: ${r.bottom + gap}px;`;
		place = `${vertical} left: ${r.left}px; width: ${r.width}px; max-height: ${height}px;`;
	}
	$effect(() => {
		if (!open) return;
		measure();
		// Scrolling the page or the dialog, or a resize, moves the field.
		window.addEventListener('scroll', measure, true);
		window.addEventListener('resize', measure);
		return () => {
			window.removeEventListener('scroll', measure, true);
			window.removeEventListener('resize', measure);
		};
	});

	const current = $derived(value ? spools.find((s) => s.id === value) : undefined);
	// Spools that read the same in every way shown (two blacks on one shelf
	// with the same left) also say what tells them apart: when they were
	// added, if that differs, else "id" and the end of their id (rolls split from one
	// pack keep the pack's day). A label code needs no help: it's in the name,
	// so spools with different codes never read the same. By spool id.
	const twins = $derived.by(() => {
		const groups = new Map<string, Spool[]>();
		const key = (s: Spool) => `${spoolLabel(s)}|${spoolWhere(s)}|${grams(s.remaining_weight_g)}`;
		for (const s of spools) groups.set(key(s), [...(groups.get(key(s)) ?? []), s]);
		const apart = new Map<string, string>();
		for (const group of groups.values()) {
			if (group.length < 2) continue;
			const days = group.map((s) => dayOf(s.created_at));
			const byDay = new Set(days).size === days.length;
			group.forEach((s, i) => apart.set(s.id, byDay ? `added ${days[i]}` : `id ${s.id.slice(-4)}`));
		}
		return apart;
	});
	// The picked spool, with what tells it from its twins, so you see which one it is.
	const shown = $derived(
		current
			? [spoolLabel(current), twins.get(current.id), grams(current.remaining_weight_g)]
					.filter(Boolean)
					.join(' · ')
			: (none ?? 'Pick a spool')
	);

	type Option = { id: string | null; spool?: Spool };
	const options = $derived.by((): Option[] => {
		const found = searchSpools(spools, query).map((s) => ({ id: s.id, spool: s }));
		return none !== null && !query.trim() ? [{ id: null }, ...found] : found;
	});

	function show() {
		if (disabled || open) return;
		query = '';
		open = true;
		const i = options.findIndex((o) => o.id === (value ?? null));
		active = Math.max(0, i);
		scrollToActive();
	}

	function close() {
		open = false;
		query = '';
	}

	function pick(o: Option) {
		close();
		if (o.id !== (value ?? null)) onpick(o.id);
	}

	function scrollToActive() {
		queueMicrotask(() =>
			listEl?.querySelector(`[data-i="${active}"]`)?.scrollIntoView({ block: 'nearest' })
		);
	}

	function key(e: KeyboardEvent) {
		if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
			e.preventDefault();
			if (!open) return show();
			const n = options.length;
			if (!n) return;
			active = (active + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
			scrollToActive();
		} else if (e.key === 'Enter' && open) {
			e.preventDefault();
			const o = options[active];
			if (o) pick(o);
		} else if (e.key === 'Escape' && open) {
			e.preventDefault();
			close();
		}
	}
</script>

<div class="relative {cls}">
	<input
		bind:this={inputEl}
		type="text"
		role="combobox"
		aria-label={label}
		aria-expanded={open}
		aria-controls="{uid}-list"
		aria-autocomplete="list"
		aria-activedescendant={open && options[active] ? `${uid}-${active}` : undefined}
		autocomplete="off"
		spellcheck="false"
		{disabled}
		placeholder={open ? 'Type to search spools…' : shown}
		value={open ? query : shown}
		oninput={(e) => {
			query = e.currentTarget.value;
			open = true;
			active = 0;
		}}
		onfocus={show}
		onclick={show}
		onblur={close}
		onkeydown={key}
		class="field w-full truncate pr-8 placeholder:text-slate-500 disabled:opacity-50 dark:placeholder:text-slate-400"
	/>
	<svg
		class="pointer-events-none absolute top-1/2 right-2.5 size-4 -translate-y-1/2 text-slate-500"
		viewBox="0 0 20 20"
		fill="none"
		stroke="currentColor"
		stroke-width="1.75"
		aria-hidden="true"
	>
		{#if open}<circle cx="9" cy="9" r="5.5" /><path d="M13 13l4 4" />{:else}<path
				d="M6 8l4 4 4-4"
			/>{/if}
	</svg>
	{#if open}
		<ul
			bind:this={listEl}
			id="{uid}-list"
			role="listbox"
			aria-label={label}
			style={place}
			class="fixed z-50 overflow-auto rounded-lg bg-white py-1 text-sm shadow-lg ring-1 ring-slate-200 dark:bg-overlay dark:ring-line-strong"
		>
			{#each options as o, i (o.id ?? '')}
				<li
					id="{uid}-{i}"
					data-i={i}
					role="option"
					aria-selected={o.id === (value ?? null)}
					class="flex cursor-pointer items-center gap-2.5 px-3 py-2 {i === active
						? 'bg-accent-50 dark:bg-slate-800'
						: ''}"
					onpointerdown={(e) => {
						// Keep the focus in the field, so the blur doesn't close the list first.
						e.preventDefault();
						pick(o);
					}}
					onpointermove={() => (active = i)}
				>
					{#if o.spool}
						<ColorSwatch of={o.spool} size="sm" />
						<span class="min-w-0 flex-1">
							<!-- Wraps on a phone: the color at the end is what tells spools apart. -->
							<span class="line-clamp-2">
								{spoolLabel(o.spool)}{o.spool.is_abrasive ? ' (abrasive)' : ''}
							</span>
							<!-- What tells it from another spool of the same filament. What tells
								 twins apart comes first, where a narrow list can't cut it off. -->
							<span class="flex text-xs text-slate-600 dark:text-slate-400">
								{#if twins.has(o.spool.id)}
									<span class="shrink-0 font-medium">{twins.get(o.spool.id)}&nbsp;·&nbsp;</span>
								{/if}
								<span class="min-w-0 truncate">{spoolWhere(o.spool)}</span>
							</span>
						</span>
						<span
							class="shrink-0 text-xs font-medium text-slate-700 tabular-nums dark:text-slate-300"
						>
							{grams(o.spool.remaining_weight_g)}
						</span>
					{:else}
						<span class="text-slate-600 dark:text-slate-300">{none}</span>
					{/if}
					{#if o.id === (value ?? null)}
						<svg
							class="size-4 shrink-0 text-accent-700 dark:text-accent-400"
							viewBox="0 0 20 20"
							fill="none"
							stroke="currentColor"
							stroke-width="2"
							aria-hidden="true"
						>
							<path d="M4.5 10.5l3.5 3.5 7.5-8" />
						</svg>
					{/if}
				</li>
			{:else}
				<li class="px-3 py-2 text-slate-500 dark:text-slate-400">No spool matches "{query}".</li>
			{/each}
		</ul>
	{/if}
</div>
