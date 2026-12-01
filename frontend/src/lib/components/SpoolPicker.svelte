<script lang="ts">
	// A spool picker you can type in: the list narrows to the spools whose
	// brand, material, color, label or location match every word typed.
	import type { Spool } from '#lib/api/types.ts';
	import { grams } from '#lib/util/format.ts';
	import { spoolLabel } from '#lib/util/prints.ts';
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

	const current = $derived(value ? spools.find((s) => s.id === value) : undefined);
	const shown = $derived(current ? spoolLabel(current) : (none ?? 'Pick a spool'));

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
		class="w-full truncate rounded-lg border-0 bg-white py-2 pr-8 pl-3 text-sm shadow-sm ring-1 ring-slate-300 placeholder:text-slate-500 focus:ring-2 focus:ring-orange-500 disabled:opacity-50 dark:bg-slate-800 dark:ring-slate-700 dark:placeholder:text-slate-400"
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
			class="absolute z-30 mt-1 max-h-72 w-full overflow-auto rounded-lg bg-white py-1 text-sm shadow-lg ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-700"
		>
			{#each options as o, i (o.id ?? '')}
				<li
					id="{uid}-{i}"
					data-i={i}
					role="option"
					aria-selected={o.id === (value ?? null)}
					class="flex cursor-pointer items-center gap-2 px-3 py-2 {i === active
						? 'bg-orange-50 dark:bg-slate-800'
						: ''}"
					onpointerdown={(e) => {
						// Keep the focus in the field, so the blur doesn't close the list first.
						e.preventDefault();
						pick(o);
					}}
					onpointermove={() => (active = i)}
				>
					{#if o.spool}
						<span
							class="size-3.5 shrink-0 rounded-full ring-1 ring-black/15 dark:ring-white/30"
							style:background={o.spool.color_hex ?? 'transparent'}
						></span>
						<span class="min-w-0 flex-1 truncate">
							{spoolLabel(o.spool)}{o.spool.is_abrasive ? ' (abrasive)' : ''}
						</span>
						<span class="shrink-0 text-xs text-slate-500 tabular-nums dark:text-slate-400">
							{grams(o.spool.remaining_weight_g)}
						</span>
					{:else}
						<span class="text-slate-600 dark:text-slate-300">{none}</span>
					{/if}
					{#if o.id === (value ?? null)}
						<svg
							class="size-4 shrink-0 text-orange-700 dark:text-orange-400"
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
