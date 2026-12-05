<script lang="ts">
	import type { CustomField } from '#lib/api/types.ts';
	import { LABEL_SIZES } from '#lib/util/label.ts';
	import {
		HEIGHT_MM,
		LABEL_FIELDS,
		MAX_LINES,
		WIDTH_MM,
		type LabelDesign,
		type TextSize
	} from '#lib/util/labelDesign.ts';

	let {
		design = $bindable(),
		customFields = []
	}: { design: LabelDesign; customFields?: CustomField[] } = $props();

	const fields = $derived([
		...LABEL_FIELDS,
		...customFields.map((f) => ({ id: `custom:${f.id}`, name: `${f.name} (custom field)` }))
	]);
	const sizes: { id: TextSize; name: string }[] = [
		{ id: 'xl', name: 'Huge' },
		{ id: 'lg', name: 'Large' },
		{ id: 'md', name: 'Normal' },
		{ id: 'sm', name: 'Small' }
	];

	function preset(id: string) {
		const s = LABEL_SIZES.find((x) => x.id === id);
		if (s) design = { ...design, width_mm: s.width_mm, height_mm: s.height_mm };
	}

	function move(i: number, by: number) {
		const lines = [...design.lines];
		const j = i + by;
		if (j < 0 || j >= lines.length) return;
		[lines[i], lines[j]] = [lines[j], lines[i]];
		design = { ...design, lines };
	}

	function remove(i: number) {
		design = { ...design, lines: design.lines.filter((_, k) => k !== i) };
	}

	function add() {
		if (design.lines.length >= MAX_LINES) return;
		design = { ...design, lines: [...design.lines, { field: 'brand', size: 'md', bold: false }] };
	}

	const control =
		'rounded-lg border-0 bg-white px-2 py-1.5 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const input =
		'w-full rounded-lg border-0 bg-white px-2 py-1.5 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'mb-1 block text-xs font-medium text-slate-600 dark:text-slate-400';
	const small =
		'rounded-md px-2 py-1 text-xs font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-40 dark:ring-slate-700 dark:hover:bg-slate-800';
</script>

<div class="space-y-4">
	<div class="grid gap-3 sm:grid-cols-4">
		<div>
			<label class={label} for="design-preset">Size</label>
			<select
				id="design-preset"
				class={input}
				value={LABEL_SIZES.find(
					(s) => s.width_mm === design.width_mm && s.height_mm === design.height_mm
				)?.id ?? ''}
				onchange={(e) => preset(e.currentTarget.value)}
			>
				{#each LABEL_SIZES as s (s.id)}<option value={s.id}>{s.name}</option>{/each}
				<option value="">Your own size</option>
			</select>
		</div>
		<div>
			<label class={label} for="design-w">Width (mm)</label>
			<input
				id="design-w"
				type="number"
				inputmode="decimal"
				min={WIDTH_MM.min}
				max={WIDTH_MM.max}
				step="0.5"
				class={input}
				bind:value={design.width_mm}
			/>
		</div>
		<div>
			<label class={label} for="design-h">Height (mm)</label>
			<input
				id="design-h"
				type="number"
				inputmode="decimal"
				min={HEIGHT_MM.min}
				max={HEIGHT_MM.max}
				step="0.5"
				class={input}
				bind:value={design.height_mm}
			/>
		</div>
		<div>
			<label class={label} for="design-qr">QR code</label>
			<select id="design-qr" class={input} bind:value={design.qr}>
				<option value="left">On the left</option>
				<option value="right">On the right</option>
				<option value="none">None</option>
			</select>
		</div>
	</div>

	<div>
		<span class={label}>Lines, top to bottom</span>
		<ol class="space-y-2">
			{#each design.lines as line, i (i)}
				<li class="flex flex-wrap items-center gap-2">
					<select
						class="{control} min-w-0 flex-1 basis-40"
						bind:value={line.field}
						aria-label="Line {i + 1} shows"
					>
						{#each fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
					</select>
					{#if line.field === 'text'}
						<input
							class="{control} min-w-0 flex-1 basis-40"
							bind:value={line.text}
							maxlength="80"
							placeholder="Text"
							aria-label="Line {i + 1} text"
						/>
					{/if}
					<select class={control} bind:value={line.size} aria-label="Line {i + 1} size">
						{#each sizes as s (s.id)}<option value={s.id}>{s.name}</option>{/each}
					</select>
					<label class="flex items-center gap-1 text-sm">
						<input type="checkbox" bind:checked={line.bold} class="size-4 accent-orange-600" />
						Bold
					</label>
					<span class="flex gap-1">
						<button
							type="button"
							class={small}
							disabled={i === 0}
							onclick={() => move(i, -1)}
							aria-label="Move line {i + 1} up"
						>
							↑
						</button>
						<button
							type="button"
							class={small}
							disabled={i === design.lines.length - 1}
							onclick={() => move(i, 1)}
							aria-label="Move line {i + 1} down"
						>
							↓
						</button>
						<button
							type="button"
							class={small}
							onclick={() => remove(i)}
							aria-label="Remove line {i + 1}"
						>
							✕
						</button>
					</span>
				</li>
			{/each}
		</ol>
		<button
			type="button"
			class="{small} mt-2"
			disabled={design.lines.length >= MAX_LINES}
			onclick={add}
		>
			+ Add a line
		</button>
	</div>

	<div class="grid gap-3 sm:grid-cols-2">
		<div>
			<label class={label} for="design-footer">Bottom corner</label>
			<select
				id="design-footer"
				class={input}
				value={design.footer ?? ''}
				onchange={(e) => (design = { ...design, footer: e.currentTarget.value || null })}
			>
				<option value="">Nothing</option>
				{#each fields.filter((f) => f.id !== 'text') as f (f.id)}<option value={f.id}>
						{f.name}
					</option>{/each}
			</select>
		</div>
		<label class="flex items-center gap-2 self-end py-2 text-sm">
			<input type="checkbox" bind:checked={design.swatch} class="size-4 accent-orange-600" />
			Color dot in the other corner
		</label>
	</div>
</div>
