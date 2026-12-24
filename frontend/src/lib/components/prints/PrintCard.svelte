<script lang="ts">
	// One print: what it was and cost, its filaments, and what can be done
	// with it. Its open forms (delete, new project, time) are its own.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { resolve } from '$app/paths';
	import { api } from '#lib/api/client.ts';
	import type { Print } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import PhotosSection from '#lib/components/PhotosSection.svelte';
	import PrintSlotRow from '#lib/components/prints/PrintSlotRow.svelte';
	import type { PrintsView } from '#lib/state/printsView.svelte.ts';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import { dateTime, duration, grams, money, printedAt } from '#lib/util/format.ts';
	import Notice from '#lib/components/Notice.svelte';
	import {
		lotWarning,
		printCost,
		printLotMix,
		printTotal,
		skippedText,
		tempName
	} from '#lib/util/prints.ts';
	import { orderName, statusOf } from '#lib/util/orders.ts';
	import { FAILURE_REASONS, failureLabel } from '#lib/util/failure.ts';
	import Help from '#lib/components/Help.svelte';
	import { tick } from 'svelte';
	const uid = $props.id();

	let { view, print: p }: { view: PrintsView; print: Print } = $props();

	let confirmDelete = $state(false);
	// The name, which opens and folds the card: focus goes back to it when
	// the Mixed lots badge that was selected goes away with the fold.
	let nameButton = $state<HTMLButtonElement>();
	// Its photos, shown on asking. The count follows uploads and deletes
	// until the print is read again.
	let showPhotos = $state(false);
	let photoCount = $derived(p.photo_count);
	const open = $derived(view.isOpen(p));
	const details = $derived(`print-${p.id}`);
	// What the folded card shows: the filament it took, and its colors.
	const took = $derived(
		p.slots.reduce((g, s) => g + (s.status === 'logged' ? Number(s.grams ?? 0) : 0), 0)
	);
	const counted = $derived(view.orderOf(p));
	// Spools of one filament from different lots: as saved for the folded
	// card, and with the spools picked for its waiting slots when open.
	const savedLots = $derived(lotWarning(p.mixed_lot_filaments));
	// A slice not printed yet picks no spools here: it says what was saved.
	const pickedLots = $derived(
		!open
			? null
			: p.awaiting_print
				? savedLots
				: lotWarning(
						printLotMix(p, (s) => view.choicesFor(p, s).find((x) => x.id === view.spoolFor(p, s)))
					)
	);
	// An order that's shipped or done isn't among the open ones: it's shown
	// on its own, so the menu still says which order the print counted toward.
	const countedElsewhere = $derived(
		counted && !view.openOrders.some((o) => o.id === counted.order_id) ? counted : null
	);
	// Naming a new project for this print.
	let naming = $state(false);
	let newName = $state('');
	// The model menu is being used, which then lists every model.
	let choosingModel = $state(false);
	// The time is being changed, and the hours and minutes typed.
	let timing = $state(false);
	let hours = $state<number | null>(null);
	let minutes = $state<number | null>(null);

	// The time as its form opened, to tell whether it's been changed.
	let opened: unknown = null;
	unsaved(() => timing && changed({ hours, minutes }, opened), "the print's time");
	unsaved(() => naming && !!newName.trim(), 'the new project');

	function startTiming() {
		timing = true;
		const m = Math.round((p.duration_s ?? 0) / 60);
		hours = p.duration_s == null ? null : Math.floor(m / 60);
		minutes = p.duration_s == null ? null : m % 60;
		opened = { hours, minutes };
	}

	/** Saves how long the print ran; both fields empty clears it. */
	async function saveTime(e: SubmitEvent) {
		e.preventDefault();
		const empty = (v: number | null) => v === null || String(v).trim() === '';
		const s =
			empty(hours) && empty(minutes)
				? null
				: Math.round((Number(hours) || 0) * 3600 + (Number(minutes) || 0) * 60);
		if (await view.setPrint(p, { duration_s: s })) timing = false;
	}

	/**
	 * Saves how many pieces the print made; empty clears it. Something that
	 * isn't a count, or a save that fails, puts back what's saved.
	 */
	async function savePieces(input: HTMLInputElement) {
		const restore = () => (input.value = p.pieces == null ? '' : String(p.pieces));
		// Text that isn't a number reads as empty: it mustn't clear the count.
		if (input.validity.badInput) return restore();
		const raw = input.value.trim();
		const n = raw === '' ? null : Number(raw);
		if (n !== null && !(Number.isInteger(n) && n >= 1 && n <= 100000)) return restore();
		if (n === p.pieces) return;
		if (!(await view.setPrint(p, { pieces: n }))) restore();
	}

	async function addProject() {
		const name = newName.trim();
		if (!name) return;
		if (await view.addProject(p, name)) {
			naming = false;
			newName = '';
		}
	}
</script>

<li class="card">
	<div class="flex flex-wrap items-start justify-between gap-2">
		<div class="min-w-0 flex-1">
			<h2 class="font-semibold break-words">
				<button
					type="button"
					class="group -m-1 inline-flex max-w-full items-start gap-1.5 rounded-lg p-1 text-left hover:text-accent-700 dark:hover:text-accent-400"
					aria-expanded={open}
					aria-controls={details}
					bind:this={nameButton}
					onclick={() => view.toggle(p)}
				>
					<svg
						viewBox="0 0 20 20"
						fill="currentColor"
						aria-hidden="true"
						class="mt-0.5 size-4 shrink-0 text-slate-500 transition-transform dark:text-slate-400 group-hover:text-current {open
							? 'rotate-90'
							: ''}"
					>
						<path
							fill-rule="evenodd"
							d="M7.2 14.8a.75.75 0 0 1 0-1.06L10.94 10 7.2 6.26a.75.75 0 1 1 1.06-1.06l4.27 4.27a.75.75 0 0 1 0 1.06l-4.27 4.27a.75.75 0 0 1-1.06 0Z"
							clip-rule="evenodd"
						/>
					</svg>
					<span class="min-w-0 break-words">{p.name}</span>
				</button>
				{#if p.outcome === 'failed'}
					<span
						class="ml-1 inline-block rounded-full bg-slate-200 px-2 py-0.5 align-middle text-xs font-medium whitespace-nowrap text-slate-700 dark:bg-slate-700 dark:text-slate-200"
					>
						failed{p.failure_reason ? ` · ${failureLabel(p.failure_reason).toLowerCase()}` : ''}
					</span>
				{/if}
				{#if p.awaiting_print}
					<span
						class="ml-1 inline-block rounded-full bg-accent-100 px-2 py-0.5 align-middle text-xs font-medium whitespace-nowrap text-accent-900 dark:bg-accent-950 dark:text-accent-100"
					>
						sliced, not printed yet
					</span>
				{/if}
			</h2>
			{#if !open}
				<p
					class="mt-0.5 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs text-slate-500 dark:text-slate-400"
				>
					{#if p.slots.length}
						<span class="inline-flex items-center gap-0.5" aria-hidden="true">
							{#each p.slots as s (s.slot)}
								<ColorSwatch hex={s.spool?.color_hex ?? s.color_hex} size="xs" />
							{/each}
						</span>
					{/if}
					<span>{dateTime(printedAt(p))}</span>
					{#if p.printer_name}<span>· {p.printer_name}</span>{/if}
					{#if p.duration_s != null}<span>· {duration(p.duration_s)}</span>{/if}
					{#if took > 0}<span>· {grams(took)}</span>{/if}
					{#if printTotal(p)}
						{@const c = printTotal(p)!}
						<span class="font-medium text-slate-700 dark:text-slate-200">
							· {c.partial ? 'at least ' : ''}{money(c.amount, c.currency)}
						</span>
					{/if}
					{#if counted}
						<span
							class="rounded-full bg-slate-100 px-2 py-0.5 font-medium text-slate-700 dark:bg-slate-800 dark:text-slate-200"
						>
							For {orderName(counted)}
						</span>
					{/if}
					{#if p.mixed_lots && savedLots}
						<!-- Which lots: read out with the badge, and written out in the
						     opened card, which the badge opens, for a touch screen. -->
						<button
							type="button"
							class="rounded-full bg-amber-100 px-2 py-0.5 font-medium text-amber-800 hover:bg-amber-200 pointer-coarse:min-h-8 dark:bg-amber-950 dark:text-amber-200 dark:hover:bg-amber-900"
							title={savedLots}
							aria-expanded={false}
							aria-controls={details}
							aria-describedby="{uid}-lots"
							onclick={async () => {
								view.toggle(p);
								await tick();
								nameButton?.focus();
							}}
						>
							Mixed lots
						</button>
						<span id="{uid}-lots" class="sr-only">{savedLots}</span>
					{/if}
				</p>
			{:else}
				<p class="text-xs text-slate-500 dark:text-slate-400">
					{dateTime(printedAt(p))}
					{#if p.printer_name}· from {p.printer_name}{/if}
					{#if p.slicer}· {p.slicer}{/if}
					{#if p.printer_preset}· {p.printer_preset}{/if}
					{#if p.duration_s != null}· {duration(p.duration_s)}{/if}
					{#if skippedText(p)}· {skippedText(p)}{/if}

					{#if printCost(p)}
						{@const c = printCost(p)!}
						·
						<span title={c.partial ? 'Only the filament with a price' : undefined}>
							{c.partial ? 'at least ' : ''}{money(c.amount, c.currency)} filament
						</span>
					{/if}
					{#if p.power_cost != null && p.power_currency}
						·
						<span title="Electricity, from the printer's watts and your rate per kWh">
							{money(p.power_cost, p.power_currency)} power
						</span>
					{/if}
					{#if printTotal(p)}
						{@const c = printTotal(p)!}
						·
						<span class="font-medium text-slate-700 dark:text-slate-200">
							{c.partial ? 'at least ' : ''}{money(c.amount, c.currency)} total
						</span>
					{/if}
				</p>
			{/if}
		</div>
		<!-- Folded, its actions wait inside. -->
		{#if open && confirmDelete}
			<ConfirmInline
				message={p.awaiting_print
					? 'Remove this slice? It took no filament.'
					: 'Delete and put the filament back?'}
				busy={view.busy === p.id}
				onconfirm={() => view.remove(p)}
				oncancel={() => (confirmDelete = false)}
			/>
		{:else if open && p.awaiting_print}
			<div class="flex flex-wrap items-center gap-2">
				<button
					type="button"
					class="btn-primary px-3 py-1.5"
					disabled={view.busy !== null}
					title="Take its filament off the spools now."
					onclick={() => view.markPrinted(p)}
				>
					Printed it
				</button>
				<button
					type="button"
					class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
					onclick={() => (confirmDelete = true)}
				>
					Remove
				</button>
			</div>
		{:else if open}
			<div class="flex flex-wrap items-center gap-2">
				{#if view.ready(p).length > 1}
					<button
						type="button"
						class="btn-primary px-3 py-1.5"
						disabled={view.busy !== null}
						onclick={() => view.takeAll(p)}
					>
						Take all {grams(view.ready(p).reduce((g, s) => g + (view.gramsOf(p, s) ?? 0), 0))}
					</button>
				{/if}
				<button
					type="button"
					class="-my-1 rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
					onclick={() => (confirmDelete = true)}
				>
					Didn't print it…
				</button>
			</div>
		{/if}
	</div>

	{#if open}
		<div id={details}>
			{#if p.awaiting_print}
				<p class="mt-2 text-sm text-slate-600 dark:text-slate-400">
					When a connected printer reports it, or you tap Printed it, its filament comes off your
					spools. Slicing it again replaces it, and it goes after 7 days if it isn't printed.
				</p>
				{#if tempName(p.name)}
					<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
						The slicer gave it a temporary file name, so it can't be matched by name: the next print
						a connected printer reports within a day is taken as this one, under that print's name.
					</p>
				{/if}
			{/if}
			{#if pickedLots}
				<div class="mt-3" role="status">
					<Notice kind="warning">{pickedLots}</Notice>
				</div>
			{/if}
			<ul class="mt-3 divide-y divide-slate-200 dark:divide-line-soft">
				{#each p.slots as s (s.slot)}
					<PrintSlotRow {view} print={p} slot={s} />
				{/each}
			</ul>

			<!-- How many pieces the plate made, as you set them: an order linked
			     to some of them is charged only its share of the print. The
			     objects Rollcall found are only offered, never used by
			     themselves. Only for someone who sells, or a print an order
			     already counts. -->
			{#if prefs.orders || counted}
				<div class="mt-2 flex flex-wrap items-center gap-2 text-sm">
					<span class="flex items-center gap-2">
						<span class="flex items-center gap-1">
							<label for="{uid}-pieces" class="font-medium text-slate-600 dark:text-slate-300">
								Pieces on the plate
							</label>
							<Help id="print.pieces" label="Pieces on the plate" />
						</span>
						<input
							id="{uid}-pieces"
							type="number"
							inputmode="numeric"
							min="1"
							max="100000"
							step="1"
							placeholder="Not set"
							value={p.pieces ?? ''}
							disabled={view.busy === p.id}
							class="field w-24 py-1"
							onchange={(e) => savePieces(e.currentTarget)}
						/>
					</span>
					{#if p.pieces == null && p.objects != null}
						<span class="text-slate-500 dark:text-slate-400">
							{p.objects}
							{p.objects === 1 ? 'object' : 'objects'} on the plate
						</span>
						<button
							type="button"
							class="rounded-lg px-3 py-1 font-medium text-slate-700 ring-1 ring-line-strong hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:hover:bg-slate-800"
							disabled={view.busy === p.id}
							title="Count each object as a piece. For pairs, type half instead."
							onclick={() => view.setPrint(p, { pieces: p.objects })}
						>
							Use as pieces
						</button>
					{/if}
				</div>
			{/if}

			<div
				class="mt-2 flex flex-wrap items-center gap-2 border-t border-slate-200 pt-3 text-sm dark:border-line-soft"
			>
				{#if naming}
					<form
						class="flex min-w-0 flex-1 flex-wrap gap-2"
						onsubmit={(e) => {
							e.preventDefault();
							addProject();
						}}
					>
						<input
							class="field min-w-0 flex-1"
							aria-label="New project name"
							placeholder="New project name"
							bind:value={newName}
							maxlength="200"
							required
						/>
						<button type="submit" class="btn-primary px-3 py-1.5" disabled={view.busy === p.id}>
							Add
						</button>
						<button
							type="button"
							class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-line-strong"
							onclick={() => (naming = false)}
						>
							Cancel
						</button>
					</form>
				{:else}
					<select
						class="field min-w-0 flex-1 basis-full sm:max-w-60 sm:min-w-48 sm:basis-0"
						aria-label="Project for {p.name}"
						value={p.project_id ?? ''}
						disabled={view.busy === p.id}
						onchange={(e) => {
							const v = e.currentTarget.value;
							if (v === '+') {
								e.currentTarget.value = p.project_id ?? '';
								newName = '';
								naming = true;
							} else view.setPrint(p, { project_id: v || null });
						}}
					>
						<option value="">No project</option>
						{#each view.projects.filter((x) => !x.archived || x.id === p.project_id) as pj (pj.id)}
							<option value={pj.id}>{pj.name}</option>
						{/each}
						<option value="+">+ New project…</option>
					</select>
					{#if view.models.length || p.model_id}
						<select
							class="field min-w-0 flex-1 basis-full sm:max-w-60 sm:min-w-48 sm:basis-0"
							aria-label="Model for {p.name}"
							value={p.model_id ?? ''}
							disabled={view.busy === p.id}
							onpointerdown={() => (choosingModel = true)}
							onfocus={() => (choosingModel = true)}
							onchange={(e) => {
								const v = e.currentTarget.value || null;
								view.act(p.id, () => api.setPrintModel(p.id, v));
							}}
						>
							<option value="">No model</option>
							{#if p.model_id}
								<option value={p.model_id}>{p.model_name}</option>
							{/if}
							<!-- The other models are listed once the menu is reached for:
					     a long library on every print would slow the whole page. -->
							{#if choosingModel}
								{#each view.models as m (m.id)}
									{#if m.id !== p.model_id}<option value={m.id}>{m.name}</option>{/if}
								{/each}
							{/if}
						</select>
						{#if p.model_id}
							<a
								href={resolve('/models/[id]', { id: p.model_id })}
								class="self-center text-sm font-semibold text-accent-700 hover:underline dark:text-accent-400"
							>
								View model
							</a>
						{/if}
					{/if}
					{#if view.openOrders.length || counted}
						<select
							class="field min-w-0 flex-1 basis-full sm:max-w-60 sm:min-w-48 sm:basis-0"
							aria-label="Order for {p.name}"
							value={counted ? `${counted.order_id}:${counted.item_id}` : ''}
							disabled={view.busy === p.id}
							onchange={(e) => view.forOrder(p, e.currentTarget.value)}
						>
							<option value="">Not for an order</option>
							{#if countedElsewhere}
								<option value="{countedElsewhere.order_id}:{countedElsewhere.item_id}">
									For {orderName(countedElsewhere)}: {countedElsewhere.description} ({statusOf(
										countedElsewhere.status
									).label.toLowerCase()})
								</option>
							{/if}
							{#each view.openOrders as o (o.id)}
								<optgroup
									label="Order {orderName(o)}{o.customer_name ? ` · ${o.customer_name}` : ''}"
								>
									{#each o.items as i (i.id)}
										<option value="{o.id}:{i.id}">
											For {orderName(o)}: {i.description} ({i.printed} of {i.quantity})
										</option>
									{/each}
								</optgroup>
							{/each}
						</select>
						{#if counted}
							<a
								href={resolve('/shop/orders/[id]', { id: counted.order_id })}
								class="self-center text-sm font-semibold text-accent-700 hover:underline dark:text-accent-400"
							>
								View order
							</a>
						{/if}
					{/if}
					{#if !p.awaiting_print}
						<button
							type="button"
							class="rounded-lg px-3 py-1.5 font-medium text-slate-700 ring-1 ring-line-strong hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:hover:bg-slate-800"
							disabled={view.busy === p.id || p.slots.length >= 32}
							title="Add a filament this print used that isn't listed, then enter its grams and spool."
							onclick={() => view.act(p.id, () => api.addPrintSlot(p.id))}
						>
							+ Add filament
						</button>
						<button
							type="button"
							aria-pressed={p.outcome === 'failed'}
							class="rounded-lg px-3 py-1.5 font-medium ring-1 disabled:opacity-50 {p.outcome ===
							'failed'
								? 'bg-slate-700 text-white ring-slate-700 dark:bg-slate-600 dark:text-white dark:ring-line-strong'
								: 'text-slate-700 ring-line-strong hover:bg-slate-50 dark:text-slate-200 dark:hover:bg-slate-800'}"
							disabled={view.busy === p.id}
							title="A failed print still used its filament; Stats shows how much went to waste."
							onclick={() => view.setPrint(p, { failed: p.outcome !== 'failed' })}
						>
							{p.outcome === 'failed' ? '✕ Failed' : 'Mark failed'}
						</button>
						<button
							type="button"
							class="rounded-lg px-3 py-1.5 font-medium text-slate-700 ring-1 ring-line-strong hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:hover:bg-slate-800"
							disabled={view.busy === p.id}
							title="Log this print once more, taking the same filament from the same spools."
							onclick={() => view.printAgain(p)}
						>
							Print again
						</button>
						<button
							type="button"
							class="rounded-lg px-3 py-1.5 font-medium text-slate-700 ring-1 ring-line-strong hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:hover:bg-slate-800"
							disabled={view.busy === p.id}
							title="How long it ran, for what it cost in power."
							onclick={() => (timing ? (timing = false) : startTiming())}
						>
							{p.duration_s == null ? 'Add time' : 'Change time'}
						</button>
						<button
							type="button"
							aria-expanded={showPhotos}
							class="rounded-lg px-3 py-1.5 font-medium text-slate-700 ring-1 ring-line-strong hover:bg-slate-50 dark:text-slate-200 dark:hover:bg-slate-800"
							title="Photos of how it came out."
							onclick={() => (showPhotos = !showPhotos)}
						>
							{photoCount ? `Photos (${photoCount})` : 'Add photos'}
						</button>
					{/if}
				{/if}
			</div>
			{#if p.outcome === 'failed' && !p.awaiting_print}
				<!-- Nothing is picked for you: a reason is only what you say. -->
				<div class="mt-2 flex flex-wrap items-end gap-2">
					<div class="min-w-0 flex-1 basis-full sm:max-w-64 sm:basis-0">
						<span class="flex items-center gap-1">
							<label
								for="{uid}-failure"
								class="text-xs font-medium text-slate-600 dark:text-slate-300"
							>
								Why it failed
							</label>
							<Help id="print.failure" label="Why it failed" />
						</span>
						<select
							id="{uid}-failure"
							class="field mt-1 w-full"
							value={p.failure_reason ?? ''}
							disabled={view.busy === p.id}
							onchange={(e) =>
								view.setPrint(p, {
									failure_reason: (e.currentTarget.value || null) as Print['failure_reason']
								})}
						>
							<option value="">Not said</option>
							{#each FAILURE_REASONS as r (r.id)}
								<option value={r.id}>{r.label}</option>
							{/each}
						</select>
					</div>
					<label class="min-w-0 flex-[2] basis-full sm:basis-0">
						<span class="text-xs font-medium text-slate-600 dark:text-slate-300">Note</span>
						<input
							class="field mt-1 w-full"
							maxlength="500"
							placeholder="Like: came off at layer 3"
							value={p.failure_note ?? ''}
							disabled={view.busy === p.id}
							onchange={(e) =>
								view.setPrint(p, { failure_note: e.currentTarget.value.trim() || null })}
						/>
					</label>
				</div>
			{/if}
			{#if timing}
				<form class="mt-2 flex flex-wrap items-end gap-2" onsubmit={saveTime}>
					<label class="w-20">
						<span class="text-xs font-medium text-slate-600 dark:text-slate-300">Hours</span>
						<input
							type="number"
							inputmode="numeric"
							min="0"
							step="1"
							bind:value={hours}
							class="mt-1 w-full rounded-lg border border-line-strong bg-white px-2 py-1.5 text-sm dark:bg-slate-900"
						/>
					</label>
					<label class="w-20">
						<span class="text-xs font-medium text-slate-600 dark:text-slate-300">Minutes</span>
						<input
							type="number"
							inputmode="numeric"
							min="0"
							max="59"
							step="1"
							bind:value={minutes}
							class="mt-1 w-full rounded-lg border border-line-strong bg-white px-2 py-1.5 text-sm dark:bg-slate-900"
						/>
					</label>
					<button type="submit" disabled={view.busy === p.id} class="btn-primary px-3 py-1.5">
						Save
					</button>
					<button
						type="button"
						class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-line-strong"
						onclick={() => (timing = false)}
					>
						Cancel
					</button>
				</form>
			{/if}
			{#if showPhotos && !p.awaiting_print}
				<div class="mt-3">
					<PhotosSection
						owner={{ print_id: p.id }}
						title="Photos of this print"
						hint="How it came out: the first layer, a flaw, the finished piece."
						onchange={(photos) => (photoCount = photos.length)}
					/>
				</div>
			{/if}
		</div>
	{/if}
</li>
