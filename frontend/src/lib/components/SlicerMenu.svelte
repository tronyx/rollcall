<script lang="ts">
	// "Open in Bambu Studio ▾": opens a model file in the slicer last used in
	// this browser, and the arrow lists the rest. The slicer fetches the file
	// through a link made for it, and making one is a change on the server.
	import { tick } from 'svelte';
	import { api, ApiError, serverUrl } from '#lib/api/client.ts';
	import type { ModelFile } from '#lib/api/types.ts';
	import {
		SLICERS,
		isMac,
		rememberSlicer,
		rememberedSlicer,
		slicerLink,
		type Slicer
	} from '#lib/util/openInSlicer.ts';

	let { file, onerror }: { file: ModelFile; onerror: (message: string | null) => void } = $props();

	const uid = $props.id();
	const storage = () => (typeof localStorage === 'undefined' ? null : localStorage);
	let last = $state(rememberedSlicer(storage()));
	let open = $state(false);
	let busy = $state(false);
	let root = $state<HTMLElement>();
	let trigger = $state<HTMLButtonElement>();
	let main = $state<HTMLButtonElement>();

	async function openIn(s: Slicer) {
		// Chosen from the list, or with the button: the focus goes back to
		// the button once it can take it, not to the top of the page.
		const focused = !!root?.contains(document.activeElement);
		open = false;
		onerror(null);
		if (s.download) {
			if (focused) main?.focus();
			window.location.href = serverUrl(`${file.url}?download=true`);
			return;
		}
		busy = true;
		try {
			const link = await api.modelFileOpenLink(file.id);
			const href = slicerLink(
				s.id,
				window.location.origin + serverUrl(link.url),
				isMac(navigator.userAgent)
			);
			if (!href) return;
			rememberSlicer(s.id, storage());
			last = s;
			window.location.href = href;
		} catch (e) {
			onerror(e instanceof ApiError ? e.message : 'Could not make a link for the slicer.');
		} finally {
			busy = false;
			if (focused) {
				await tick();
				main?.focus();
			}
		}
	}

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

<span class="relative inline-flex" bind:this={root} data-write>
	<button
		type="button"
		class="rounded-l-lg px-2.5 py-1 text-xs font-semibold text-orange-700 ring-1 ring-line-strong hover:bg-slate-50 disabled:opacity-50 dark:text-orange-400 dark:hover:bg-slate-800"
		disabled={busy}
		bind:this={main}
		onclick={() => openIn(last)}
	>
		{busy ? 'Opening…' : `Open in ${last.name}`}
	</button>
	<button
		type="button"
		class="-ml-px rounded-r-lg px-1.5 py-1 text-xs text-slate-600 ring-1 ring-line-strong hover:bg-slate-50 disabled:opacity-50 dark:text-slate-300 dark:hover:bg-slate-800"
		aria-label="Other slicers"
		bind:this={trigger}
		aria-expanded={open}
		aria-controls="slicers-{uid}"
		disabled={busy}
		onclick={() => (open = !open)}
	>
		<svg viewBox="0 0 20 20" class="size-3.5" fill="currentColor" aria-hidden="true">
			<path
				fill-rule="evenodd"
				d="M5.2 7.2a.75.75 0 0 1 1.06 0L10 10.94l3.74-3.74a.75.75 0 1 1 1.06 1.06l-4.27 4.27a.75.75 0 0 1-1.06 0L5.2 8.26a.75.75 0 0 1 0-1.06Z"
				clip-rule="evenodd"
			/>
		</svg>
	</button>
	<ul
		id="slicers-{uid}"
		hidden={!open}
		class="absolute top-full left-0 z-30 mt-1 w-72 rounded-xl bg-white p-1 text-left text-sm shadow-lg ring-1 ring-slate-200 dark:bg-overlay dark:ring-line-strong"
	>
		{#each SLICERS as s (s.id)}
			<li>
				<button
					type="button"
					class="flex w-full flex-col rounded-lg px-3 py-2 text-left hover:bg-slate-100 dark:hover:bg-slate-800"
					onclick={() => openIn(s)}
				>
					<span class="font-medium text-slate-800 dark:text-slate-100">
						{s.download ? `Download for ${s.name}` : `Open in ${s.name}`}
					</span>
					{#if s.note}
						<span class="text-xs text-slate-500 dark:text-slate-400">{s.note}</span>
					{/if}
				</button>
			</li>
		{/each}
	</ul>
</span>
