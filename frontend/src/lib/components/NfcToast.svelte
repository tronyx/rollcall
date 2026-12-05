<script lang="ts">
	let { text, onclose }: { text: string | null; onclose?: () => void } = $props();
</script>

<!-- Always on the page, empty until there's something to say: a screen reader
     only announces a status region that was there before its text arrived. -->
<div
	class="pointer-events-none fixed inset-x-4 bottom-4 z-50 mx-auto max-w-sm"
	role="status"
	aria-live="polite"
>
	{#if text}
		<div
			class="pointer-events-auto flex items-center gap-3 rounded-xl bg-slate-900 px-4 py-3 text-sm text-white shadow-lg dark:bg-slate-100 dark:text-slate-900"
		>
			<span class="flex-1">{text}</span>
			{#if onclose}
				<button type="button" class="font-semibold underline" onclick={onclose}>Close</button>
			{/if}
		</div>
	{/if}
</div>
