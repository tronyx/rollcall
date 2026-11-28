<script lang="ts">
	import type { FieldKind } from '#lib/api/types.ts';

	/** One input for a custom field's value, as text ('' for none). */
	let {
		value = $bindable(),
		kind,
		choices = [],
		label,
		id,
		class: cls = '',
		anyLabel = '—'
	}: {
		value: string;
		kind: FieldKind;
		choices?: string[];
		label: string;
		id?: string;
		class?: string;
		/** What the empty choice says: "—" when editing, "Any" when filtering. */
		anyLabel?: string;
	} = $props();
</script>

{#if kind === 'choice'}
	<select {id} bind:value class={cls} aria-label={label}>
		<option value="">{anyLabel}</option>
		{#each choices as c (c)}<option value={c}>{c}</option>{/each}
	</select>
{:else if kind === 'boolean'}
	<select {id} bind:value class={cls} aria-label={label}>
		<option value="">{anyLabel}</option>
		<option value="true">Yes</option>
		<option value="false">No</option>
	</select>
{:else if kind === 'number'}
	<input {id} type="text" inputmode="decimal" bind:value class={cls} aria-label={label} />
{:else if kind === 'date'}
	<input {id} type="date" bind:value class={cls} aria-label={label} />
{:else}
	<input {id} type="text" maxlength="500" bind:value class={cls} aria-label={label} />
{/if}
