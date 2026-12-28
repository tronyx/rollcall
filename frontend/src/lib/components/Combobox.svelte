<script lang="ts" generics="T">
	// A picker you can type in: the list narrows as you type, arrow keys move
	// through it, Enter picks, Escape closes. What an option looks like, and
	// how typing narrows the list, are up to the picker that uses it.
	import type { Snippet } from 'svelte';

	let {
		items,
		id: idOf,
		search,
		value,
		onpick,
		label,
		shown,
		searching = 'Type to search…',
		none = null,
		nothing,
		create = null,
		disabled = false,
		option,
		class: cls = ''
	}: {
		/** The choices, best first. */
		items: T[];
		/** Each choice's id. */
		id: (item: T) => string;
		/** The choices that match what was typed, best first. */
		search: (items: T[], query: string) => T[];
		value: string | null | undefined;
		onpick: (id: string | null) => void;
		/** What the field is for, for screen readers. */
		label: string;
		/** What the field says when it's closed: the choice, or what to do. */
		shown: string;
		/** Its placeholder while open. */
		searching?: string;
		/** When set, an option with this text picks nothing. */
		none?: string | null;
		/** Said when nothing matches what was typed. */
		nothing: (query: string) => string;
		/** When set, an option after the matches that makes a new one from
		 * what was typed. */
		create?: { label: (query: string) => string; run: (query: string) => void } | null;
		disabled?: boolean;
		/** One choice in the list. */
		option: Snippet<[T]>;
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

	type Option = { kind: 'item'; id: string; item: T } | { kind: 'none' } | { kind: 'create' };
	const options = $derived.by((): Option[] => {
		const typed = query.trim();
		const found: Option[] = search(items, query).map((item) => ({
			kind: 'item',
			id: idOf(item),
			item
		}));
		const first: Option[] = none !== null && !typed ? [{ kind: 'none' }] : [];
		const last: Option[] = create && typed ? [{ kind: 'create' }] : [];
		return [...first, ...found, ...last];
	});
	const optionId = (o: Option) => (o.kind === 'item' ? o.id : o.kind === 'none' ? null : '+');
	const matches = $derived(options.filter((o) => o.kind === 'item').length);

	function show() {
		if (disabled || open) return;
		query = '';
		open = true;
		const i = options.findIndex((o) => optionId(o) === (value ?? null));
		active = Math.max(0, i);
		scrollToActive();
	}

	function close() {
		open = false;
		query = '';
	}

	function pick(o: Option) {
		const typed = query.trim();
		close();
		if (o.kind === 'create') return create?.run(typed);
		const id = o.kind === 'item' ? o.id : null;
		if (id !== (value ?? null)) onpick(id);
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
		placeholder={open ? searching : shown}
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
			{#each options as o, i (optionId(o) ?? '')}
				<li
					id="{uid}-{i}"
					data-i={i}
					role="option"
					aria-selected={optionId(o) === (value ?? null)}
					class="flex cursor-pointer items-center gap-2.5 px-3 py-2 {i === active
						? 'bg-accent-50 dark:bg-slate-800'
						: ''} {o.kind === 'create'
						? 'border-t border-slate-100 font-medium text-accent-700 dark:border-line-soft dark:text-accent-400'
						: ''}"
					onpointerdown={(e) => {
						// Keep the focus in the field, so the blur doesn't close the list first.
						e.preventDefault();
						pick(o);
					}}
					onpointermove={() => (active = i)}
				>
					{#if o.kind === 'item'}
						{@render option(o.item)}
					{:else if o.kind === 'none'}
						<span class="text-slate-600 dark:text-slate-300">{none}</span>
					{:else}
						<span>{create?.label(query.trim())}</span>
					{/if}
					{#if o.kind !== 'create' && optionId(o) === (value ?? null)}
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
			{/each}
			{#if !matches && query.trim()}
				<li class="px-3 py-2 text-slate-500 dark:text-slate-400">{nothing(query)}</li>
			{/if}
		</ul>
	{/if}
</div>
