<script lang="ts">
	// A dialog in the app's style: a sheet from the bottom on a phone, a
	// centred box with room. What is inside is made when it opens, so each
	// opening starts fresh.
	import type { Snippet } from 'svelte';

	let {
		open = $bindable(false),
		title,
		heading,
		width = 'xl',
		padded = true,
		onclose,
		canClose,
		children
	}: {
		open: boolean;
		title: string;
		/** The title with more in it than text, such as a code in its own type. */
		heading?: Snippet;
		/** How wide it gets with room. */
		width?: keyof typeof WIDTHS;
		/** False for content that brings its own padding. */
		padded?: boolean;
		/** After it closed, however it was closed (the button, Escape, or `open = false`). */
		onclose?: () => void;
		/** Asked before × or Escape closes it: false keeps it open, as for
		 * changes not saved. Not asked when `open` is set false. */
		canClose?: () => boolean;
		children: Snippet;
	} = $props();

	const WIDTHS = {
		lg: 'sm:max-w-lg',
		xl: 'sm:max-w-xl',
		'2xl': 'sm:max-w-2xl',
		'3xl': 'sm:max-w-3xl',
		'6xl': 'sm:max-w-6xl'
	};

	const max = $derived(WIDTHS[width]);
	const uid = $props.id();
	let dialog = $state<HTMLDialogElement>();

	$effect(() => {
		if (!dialog) return;
		if (open && !dialog.open) dialog.showModal();
		if (!open && dialog.open) dialog.close();
	});
</script>

<dialog
	bind:this={dialog}
	onclose={() => {
		open = false;
		onclose?.();
	}}
	oncancel={(e) => {
		if (canClose && !canClose()) e.preventDefault();
	}}
	class="{max} m-0 mt-auto max-h-[92dvh] w-full max-w-none overflow-x-hidden overflow-y-auto overscroll-contain rounded-t-2xl bg-slate-50 p-0 text-slate-900 shadow-2xl backdrop:bg-black/50 sm:m-auto sm:rounded-2xl dark:bg-slate-900 dark:text-slate-100"
	aria-labelledby="{uid}-title"
>
	<div
		class="sticky top-0 z-10 flex items-center justify-between gap-3 border-b border-slate-200 bg-slate-50/95 px-4 py-3 backdrop-blur dark:border-line-soft dark:bg-slate-900/95"
	>
		<h2 id="{uid}-title" class="min-w-0 text-lg font-semibold">
			{#if heading}{@render heading()}{:else}{title}{/if}
		</h2>
		<button
			type="button"
			onclick={() => {
				if (!canClose || canClose()) open = false;
			}}
			class="-my-1 flex size-11 shrink-0 items-center justify-center rounded-lg text-2xl leading-none text-slate-500 hover:bg-slate-100 dark:text-slate-400 dark:hover:bg-slate-800"
			aria-label="Close"
		>
			×
		</button>
	</div>
	{#if open}
		{#if padded}
			<div class="p-4">{@render children()}</div>
		{:else}
			{@render children()}
		{/if}
	{/if}
</dialog>
