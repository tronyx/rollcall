<script lang="ts">
	// A drop-down that picks any number of values. `value` is the picked
	// values joined by commas (the way the spool filters send them), or
	// undefined when nothing is picked, which means every one.

	export interface Choice {
		value: string;
		label: string;
		/** How far in to draw it, such as a location inside another. */
		depth?: number;
	}

	let {
		value = $bindable(),
		choices,
		label,
		all,
		plural,
		class: cls = ''
	}: {
		value?: string;
		choices: readonly Choice[];
		/** What it filters, for screen readers: "Brand". */
		label: string;
		/** Shown when nothing is picked: "All brands". */
		all: string;
		/** Shown for several: "brands", as in "3 brands". */
		plural: string;
		class?: string;
	} = $props();

	const uid = $props.id();
	let open = $state(false);
	let root = $state<HTMLElement>();

	const picked = $derived(
		new Set(
			(value ?? '')
				.split(',')
				.map((v) => v.trim())
				.filter(Boolean)
		)
	);
	const shown = $derived.by(() => {
		const names = choices.filter((c) => picked.has(c.value)).map((c) => c.label);
		if (!names.length) return all;
		if (names.length <= 2) return names.join(', ');
		return `${names.length} ${plural}`;
	});

	function toggle(v: string) {
		const next = new Set(picked);
		if (next.has(v)) next.delete(v);
		else next.add(v);
		// Keep the order of the list, so the address reads the same each time.
		const list = choices.map((c) => c.value).filter((c) => next.has(c));
		value = list.length ? list.join(',') : undefined;
	}

	function outside(e: MouseEvent) {
		if (open && root && !root.contains(e.target as Node)) open = false;
	}
	function key(e: KeyboardEvent) {
		if (open && e.key === 'Escape') {
			open = false;
			root?.querySelector<HTMLElement>('button')?.focus();
		}
	}
</script>

<svelte:window onclick={outside} onkeydown={key} />

<div class="relative" bind:this={root}>
	<button
		type="button"
		class="{cls} flex items-center justify-between gap-2 text-left {picked.size
			? 'font-medium text-orange-800 dark:text-orange-200'
			: ''}"
		aria-haspopup="true"
		aria-expanded={open}
		aria-controls="pick-{uid}"
		aria-label="{label}: {shown}"
		onclick={() => (open = !open)}
	>
		<span class="truncate">{shown}</span>
		<svg
			viewBox="0 0 20 20"
			class="size-4 shrink-0 text-slate-500"
			fill="currentColor"
			aria-hidden="true"
		>
			<path
				d="M5.2 7.2a.75.75 0 0 1 1.06.02L10 11.1l3.74-3.88a.75.75 0 1 1 1.08 1.04l-4.28 4.44a.75.75 0 0 1-1.08 0L5.18 8.26a.75.75 0 0 1 .02-1.06Z"
			/>
		</svg>
	</button>
	<div
		id="pick-{uid}"
		hidden={!open}
		role="group"
		aria-label={label}
		class="absolute left-0 z-30 mt-1 max-h-72 w-full overflow-y-auto rounded-xl bg-white p-1 text-sm shadow-lg ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-line-strong"
	>
		{#each choices as c (c.value)}
			<label
				class="flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-slate-100 dark:hover:bg-slate-800"
				style:padding-left={c.depth ? `${0.5 + c.depth}rem` : undefined}
			>
				<input
					type="checkbox"
					class="size-4 shrink-0 rounded accent-orange-600"
					checked={picked.has(c.value)}
					onchange={() => toggle(c.value)}
				/>
				<span class="text-slate-800 dark:text-slate-100">{c.label}</span>
			</label>
		{:else}
			<p class="px-2 py-1.5 text-slate-500 dark:text-slate-400">Nothing to pick yet.</p>
		{/each}
		{#if picked.size}
			<button
				type="button"
				class="mt-1 w-full rounded-lg px-2 py-1.5 text-left font-medium text-orange-700 hover:bg-slate-100 dark:text-orange-400 dark:hover:bg-slate-800"
				onclick={() => {
					value = undefined;
					open = false;
				}}
			>
				{all}
			</button>
		{/if}
	</div>
</div>
