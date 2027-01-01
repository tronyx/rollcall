<script lang="ts">
	// "Find it": a menu of places to shop for a filament, each opening the
	// store's own search (or the product page) in a new tab.
	import { api } from '#lib/api/client.ts';
	import type { MakerPage } from '#lib/api/types.ts';
	import { amazonDomain, shopLinks, type FindWhat } from '#lib/util/findIt.ts';

	let {
		what,
		filamentId,
		class: cls = 'btn-outline font-semibold text-slate-700 dark:text-slate-200',
		label = 'Find it'
	}: {
		what: FindWhat;
		/** To look up its page on its maker's site. */
		filamentId?: string;
		class?: string;
		label?: string;
	} = $props();

	const uid = $props.id();
	let open = $state(false);
	let root = $state<HTMLElement>();
	let trigger = $state<HTMLButtonElement>();
	// Asked for once the pointer or the focus reaches the button, so it's
	// usually there when the list opens. Without an answer, it's left out.
	let asked: string | undefined;
	let makerPage = $state<MakerPage | null>(null);
	function lookUp() {
		const id = filamentId;
		if (!id || asked === id) return;
		asked = id;
		makerPage = null;
		api
			.makerPage(id)
			.then((r) => {
				if (asked === id) makerPage = r.page;
			})
			.catch(() => {
				// Asked again the next time.
				if (asked === id) asked = undefined;
			});
	}

	// Read when opened, so a change in Settings counts without a reload.
	const links = $derived(open ? shopLinks({ ...what, makerPage }, amazonDomain()) : []);

	function outside(e: MouseEvent) {
		if (open && root && !root.contains(e.target as Node)) open = false;
	}
	// The list is a disclosure, not a menu: Escape closes it, and when the
	// focus was in it, gives the focus back to the button so it isn't lost.
	function key(e: KeyboardEvent) {
		if (!open || e.key !== 'Escape') return;
		open = false;
		if (root?.contains(document.activeElement)) trigger?.focus();
	}
</script>

<svelte:window onclick={outside} onkeydown={key} />

<span class="relative inline-block" bind:this={root}>
	<button
		type="button"
		class="{cls} inline-flex items-center gap-1.5"
		bind:this={trigger}
		aria-expanded={open}
		aria-controls="find-{uid}"
		title="Shop for this filament"
		onpointerenter={lookUp}
		onfocus={lookUp}
		onclick={() => {
			lookUp();
			open = !open;
		}}
	>
		<svg
			viewBox="0 0 24 24"
			class="size-4"
			fill="none"
			stroke="currentColor"
			stroke-width="2"
			aria-hidden="true"
		>
			<path d="M3 4h2l2.4 11.2a1 1 0 0 0 1 .8h9.2a1 1 0 0 0 1-.8L20 8H6.2" />
			<circle cx="9" cy="20" r="1.3" />
			<circle cx="17" cy="20" r="1.3" />
		</svg>
		{label}
	</button>
	<ul
		id="find-{uid}"
		hidden={!open}
		class="absolute right-0 z-30 mt-1 w-64 rounded-xl bg-white p-1 text-left text-sm shadow-lg ring-1 ring-slate-200 dark:bg-overlay dark:ring-line-strong"
	>
		{#each links as link (link.href)}
			<li>
				<a
					href={link.href}
					target="_blank"
					rel="noopener noreferrer"
					class="flex flex-col rounded-lg px-3 py-2 hover:bg-slate-100 dark:hover:bg-slate-800"
					onclick={() => {
						// The list hides with the focus in it: back to the button.
						trigger?.focus();
						open = false;
					}}
				>
					<span class="font-medium text-slate-800 dark:text-slate-100">{link.label}</span>
					{#if link.note}<span class="text-xs text-slate-500 dark:text-slate-400">
							{link.note}
						</span>{/if}
				</a>
			</li>
		{/each}
	</ul>
</span>
