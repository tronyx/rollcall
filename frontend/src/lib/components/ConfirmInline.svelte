<script lang="ts">
	import { autofocus } from '#lib/actions/focus.ts';

	// The one way Rollcall asks "are you sure" in place: what happens, a red
	// button that does it (focused, so Enter confirms), and a way back.
	let {
		message = '',
		confirm = 'Delete',
		cancel = 'Keep',
		busy = false,
		onconfirm,
		oncancel
	}: {
		/** What happens, in a few words. */
		message?: string;
		confirm?: string;
		cancel?: string;
		busy?: boolean;
		onconfirm: () => void;
		oncancel: () => void;
	} = $props();
</script>

<span
	class="inline-flex flex-wrap items-center gap-2 text-sm"
	role="group"
	aria-label={message || confirm}
>
	{#if message}<span class="text-slate-700 dark:text-slate-300">{message}</span>{/if}
	<button
		type="button"
		class="rounded-lg bg-red-700 px-3 py-1.5 font-semibold text-white hover:bg-red-800 disabled:opacity-50"
		disabled={busy}
		onclick={onconfirm}
		use:autofocus
	>
		{confirm}
	</button>
	<button
		type="button"
		class="rounded-lg px-3 py-1.5 font-medium ring-1 ring-slate-300 hover:bg-slate-50 dark:ring-line-strong dark:hover:bg-slate-800"
		onclick={oncancel}
	>
		{cancel}
	</button>
</span>
