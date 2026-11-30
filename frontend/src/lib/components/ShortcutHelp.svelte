<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { GO_TO, SHORTCUTS, typing } from '#lib/util/shortcuts.ts';

	let dialog = $state<HTMLDialogElement>();
	// After `g`, the next key picks a page for a moment.
	let going = false;
	let goTimer: ReturnType<typeof setTimeout> | undefined;

	function onkeydown(e: KeyboardEvent) {
		if (typing(e)) return;
		if (going) {
			going = false;
			clearTimeout(goTimer);
			const to = GO_TO[e.key as keyof typeof GO_TO];
			if (to) {
				e.preventDefault();
				goto(resolve(to));
			}
			return;
		}
		if (e.key === 'g') {
			going = true;
			goTimer = setTimeout(() => (going = false), 1500);
		} else if (e.key === '/') {
			const search = document.querySelector<HTMLElement>('[data-shortcut="search"]');
			if (search) {
				e.preventDefault();
				search.focus();
			}
		} else if (e.key === '?') {
			e.preventDefault();
			if (dialog?.open) dialog.close();
			else dialog?.showModal();
		}
	}
</script>

<svelte:window {onkeydown} />

<dialog
	bind:this={dialog}
	class="m-auto w-[min(28rem,calc(100%-2rem))] rounded-2xl bg-white p-0 text-slate-900 shadow-xl ring-1 ring-slate-200 backdrop:bg-black/40 dark:bg-slate-900 dark:text-slate-100 dark:ring-slate-800"
	aria-labelledby="shortcuts-title"
	closedby="any"
>
	<div
		class="flex items-center justify-between border-b border-slate-200 px-4 py-3 dark:border-slate-800"
	>
		<h2 id="shortcuts-title" class="font-semibold">Keyboard shortcuts</h2>
		<button
			type="button"
			class="flex size-11 items-center justify-center rounded-lg text-2xl leading-none text-slate-500 hover:bg-slate-100 dark:text-slate-400 dark:hover:bg-slate-800"
			aria-label="Close"
			onclick={() => dialog?.close()}
		>
			×
		</button>
	</div>
	<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 px-4 py-3 text-sm">
		{#each SHORTCUTS as s (s.keys)}
			<dt>
				{#each s.keys.split(' ') as k, i (i)}
					<kbd
						class="rounded border border-slate-300 bg-slate-50 px-1.5 py-0.5 font-mono text-xs dark:border-slate-700 dark:bg-slate-800"
					>
						{k}
					</kbd>{' '}
				{/each}
			</dt>
			<dd>
				{s.what}{#if s.where}{' '}<span class="text-slate-500 dark:text-slate-400">
						· {s.where}
					</span>{/if}
			</dd>
		{/each}
	</dl>
	<p class="px-4 pb-4 text-xs text-slate-500 dark:text-slate-400">
		Shortcuts don't fire while you type in a field.
	</p>
</dialog>
