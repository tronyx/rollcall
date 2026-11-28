<script lang="ts">
	let { text, onclose }: { text: string; onclose?: () => void } = $props();
</script>

<div
	class="fixed inset-x-4 bottom-4 z-50 mx-auto flex max-w-sm items-center gap-3 rounded-xl bg-slate-900 px-4 py-3 text-sm text-white shadow-lg dark:bg-slate-100 dark:text-slate-900"
	role="status"
>
	<span class="flex-1">{text}</span>
	{#if onclose}
		<button type="button" class="font-semibold underline" onclick={onclose}>Close</button>
	{/if}
</div>
