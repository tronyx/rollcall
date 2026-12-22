<script lang="ts">
	import type { Finish, MultiColor } from '#lib/api/types.ts';
	import { withScanned } from '#lib/util/colorSample.ts';
	import { FINISHES, MAX_COLORS, MULTI_COLORS } from '#lib/util/finish.ts';
	import { parseHexList } from '#lib/util/swatch.ts';
	import { untrack, type Snippet } from 'svelte';
	import ColorScanButton from './ColorScanButton.svelte';
	import ColorSwatch from './ColorSwatch.svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		colors = $bindable(),
		multi = $bindable(),
		finish = $bindable(),
		name = '',
		td = null,
		finishNote = '',
		colorHint
	}: {
		/** The filament's colors in order, as `#RRGGBB`. Empty when none is known. */
		colors: string[];
		/** How several colors sit together. Null draws them side by side. */
		multi: MultiColor | null;
		finish: Finish | null;
		/** The color's name and TD value, which the preview uses for clear and natural filament. */
		name?: string;
		td?: number | null;
		/** A line under the finish, such as where the choice came from. */
		finishNote?: string;
		/** Shown after the "Colors" title. */
		colorHint?: Snippet;
	} = $props();

	// The colors as hex codes, for typing and pasting.
	let text = $state('');
	let bad = $state(false);
	$effect(() => {
		const joined = colors.join(' ');
		untrack(() => {
			if (parseHexList(text)?.join(' ') !== joined) {
				text = joined;
				bad = false;
			}
		});
	});
	function typed() {
		const list = parseHexList(text);
		bad = list === null;
		if (list) colors = list.slice(0, MAX_COLORS);
	}

	function set(i: number, hex: string) {
		colors = colors.map((c, at) => (at === i ? hex.toUpperCase() : c));
	}
	function remove(i: number) {
		colors = colors.filter((_, at) => at !== i);
	}

	// The "add" button is a color input itself, so one tap opens the picker.
	// Its first value becomes a new color, and the rest of that visit to the
	// picker keeps changing the same one.
	let adding: number | null = null;
	function add(hex: string) {
		if (adding === null || adding >= colors.length) {
			adding = colors.length;
			colors = [...colors, hex.toUpperCase()];
		} else {
			set(adding, hex);
		}
	}
</script>

<fieldset class="col-span-2">
	<legend class="field-label">
		Colors
		{#if colorHint}{@render colorHint()}{/if}
	</legend>
	<div class="mt-1 flex flex-wrap items-center gap-3">
		<ColorSwatch
			of={{ color_name: name, td_value: td }}
			{colors}
			{multi}
			{finish}
			label="How it will show"
			size="md"
		/>
		{#each colors as c, i (i)}
			<span class="relative">
				<input
					type="color"
					value={c}
					oninput={(e) => set(i, e.currentTarget.value)}
					class="block size-11 cursor-pointer rounded-lg bg-transparent"
					aria-label="Color {i + 1}"
				/>
				<!-- A small badge, not a full-size touch button: the wider tap area
				     comes from its ::after, so it doesn't cover the color. -->
				<button
					type="button"
					class="absolute -top-2 -right-2 flex !size-5 !min-h-0 !min-w-0 items-center justify-center rounded-full bg-slate-700 p-0 text-xs leading-none text-white ring-2 ring-slate-50 after:absolute after:-inset-2.5 after:content-[''] hover:bg-red-700 dark:bg-slate-600 dark:ring-slate-900"
					aria-label="Remove color {i + 1}"
					onclick={() => remove(i)}
				>
					×
				</button>
			</span>
		{/each}
		{#if colors.length < MAX_COLORS}
			<label
				class="relative flex h-11 cursor-pointer items-center rounded-lg border border-dashed border-slate-400 px-3 text-sm font-medium text-slate-700 has-focus-visible:ring-2 has-focus-visible:ring-orange-500 dark:border-line-strong dark:text-slate-200"
			>
				{colors.length ? '+ Color' : 'Pick a color'}
				<input
					type="color"
					value="#888888"
					oninput={(e) => add(e.currentTarget.value)}
					onchange={() => (adding = null)}
					onblur={() => (adding = null)}
					class="absolute inset-0 size-full cursor-pointer opacity-0"
					aria-label={colors.length ? 'Add another color' : 'Pick the color'}
				/>
			</label>
		{/if}
		<ColorScanButton
			label={colors.length > 1 ? 'Scan color 1' : 'Scan color'}
			onpick={(hex) => (colors = withScanned(colors, hex))}
			class="h-11 rounded-lg border border-dashed border-slate-400 px-3 text-sm font-medium text-slate-700 dark:border-line-strong dark:text-slate-200"
		/>
	</div>
	<input
		type="text"
		bind:value={text}
		oninput={typed}
		placeholder="or type hex codes: #1A2B3C #FFD700"
		aria-label="Colors as hex codes, separated by spaces"
		aria-invalid={bad}
		autocomplete="off"
		spellcheck="false"
		class="field mt-1 w-full font-mono {bad ? '!ring-red-500' : ''}"
	/>
	{#if bad}
		<span class="mt-1 block text-xs text-red-700 dark:text-red-400">
			Hex codes look like #1A2B3C. Separate several with spaces.
		</span>
	{:else if colors.length === 0}
		<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
			No color set. Add more than one for dual-color and rainbow filament.
		</span>
	{/if}
</fieldset>
{#if colors.length > 1}
	<div class="col-span-2 sm:col-span-1">
		<span class="flex items-center gap-1">
			<label for="{uid}-filament-colorsAre" class="field-label">The colors are</label>
			<Help id="filament.colorsAre" label="The colors are" />
		</span>
		<select
			id="{uid}-filament-colorsAre"
			class="field mt-1 w-full"
			value={multi ?? 'coextruded'}
			onchange={(e) => (multi = e.currentTarget.value as MultiColor)}
		>
			{#each MULTI_COLORS as m (m.value)}
				<option value={m.value}>{m.label}</option>
			{/each}
		</select>
	</div>
{/if}
<div class="col-span-2 sm:col-span-1">
	<span class="flex items-center gap-1">
		<label for="{uid}-filament-finish" class="field-label">Finish</label>
		<Help id="filament.finish" label="Finish" />
	</span>
	<select
		id="{uid}-filament-finish"
		class="field mt-1 w-full"
		value={finish ?? ''}
		onchange={(e) => (finish = (e.currentTarget.value || null) as Finish | null)}
	>
		<option value="">Standard</option>
		{#each FINISHES as f (f.value)}<option value={f.value}>{f.label}</option>{/each}
	</select>
	{#if finishNote}
		<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">{finishNote}</span>
	{/if}
</div>
