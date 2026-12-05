<script lang="ts">
	let {
		refill = $bindable(),
		onchange,
		label
	}: {
		/** True for a refill: filament without a spool of its own. */
		refill: boolean;
		onchange?: (refill: boolean) => void;
		label: string;
	} = $props();

	const options = [
		{ value: false, title: 'Spool' },
		{ value: true, title: 'Refill' }
	];
</script>

<fieldset class="col-span-2">
	<legend class={label}>Comes as</legend>
	<div class="mt-1 inline-flex rounded-lg p-0.5 ring-1 ring-slate-300 dark:ring-slate-700">
		{#each options as o (o.title)}
			<label
				class="cursor-pointer rounded-md px-4 py-1.5 text-sm font-medium has-checked:bg-orange-700 has-checked:text-white has-focus-visible:ring-2 has-focus-visible:ring-orange-500"
			>
				<input
					type="radio"
					name="spool-kind"
					class="sr-only"
					value={o.value}
					checked={refill === o.value}
					onchange={() => {
						refill = o.value;
						onchange?.(o.value);
					}}
				/>
				{o.title}
			</label>
		{/each}
	</div>
	{#if refill}
		<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
			Filament without a spool of its own, to put on a reusable spool.
		</p>
	{/if}
</fieldset>
