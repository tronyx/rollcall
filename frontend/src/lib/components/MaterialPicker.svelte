<script lang="ts">
	import type { Material } from '#lib/api/types.ts';
	import { materialCode } from '#lib/util/finish.ts';

	let {
		value = $bindable(),
		materials,
		input,
		ring = '',
		names = false,
		disabled = false
	}: {
		/** The material's code. One that isn't in the list yet is added when the filament is saved. */
		value: string;
		materials: Material[];
		/** Classes for the select and the text field. */
		input: string;
		/** Extra classes that mark the field, such as "check this". */
		ring?: string;
		/** List materials by display name instead of code. */
		names?: boolean;
		disabled?: boolean;
	} = $props();

	const ADD = '\u0000add';
	let typing = $state(false);
	let typed = $state('');
	let field: HTMLInputElement | undefined = $state();

	const known = $derived(materials.some((m) => m.code === value));
	const code = $derived(materialCode(typed));
	const existing = $derived(code ? materials.find((m) => m.code === code) : undefined);

	function picked(v: string) {
		if (v !== ADD) {
			value = v;
			return;
		}
		typing = true;
		typed = '';
		queueMicrotask(() => field?.focus());
	}

	function typedChanged() {
		// The field is required, so an empty or unusable code stops the form.
		field?.setCustomValidity(
			typed.trim() && !code ? 'Use letters, digits, + and -, such as PLA-WOOD.' : ''
		);
		if (code) value = code;
	}

	function backToList() {
		// A usable code that was typed stays picked, as "(new)" in the list.
		typing = false;
	}
</script>

{#if typing}
	<div class="flex items-center gap-2">
		<input
			bind:this={field}
			type="text"
			required
			maxlength="24"
			autocapitalize="characters"
			autocomplete="off"
			spellcheck="false"
			placeholder="e.g. PLA-WOOD, PEEK"
			aria-label="New material code"
			bind:value={typed}
			oninput={typedChanged}
			{disabled}
			class="{input} {ring} uppercase placeholder:normal-case"
		/>
		<button
			type="button"
			class="mt-1 shrink-0 rounded px-1 py-2 text-sm font-semibold text-orange-700 dark:text-orange-400"
			onclick={backToList}
			{disabled}
		>
			List
		</button>
	</div>
	<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
		{#if existing}
			{existing.display_name} is already in the list and will be used.
		{:else if code}
			{code} joins your materials when you save. Its defaults are in Settings.
		{:else}
			A short code, as on the box: letters, digits, + and -.
		{/if}
	</span>
{:else}
	<select
		required
		{value}
		onchange={(e) => picked(e.currentTarget.value)}
		{disabled}
		class="{input} {ring}"
	>
		{#if value && !known}<option {value}>{value} (new)</option>{/if}
		{#each materials as m (m.id)}
			<option value={m.code}>{names ? m.display_name : m.code}</option>
		{/each}
		<option value={ADD}>Add a material…</option>
	</select>
{/if}
