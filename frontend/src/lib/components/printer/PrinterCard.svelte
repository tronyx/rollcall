<script lang="ts">
	// One printer's card: its picture, what it's doing, its temperatures and
	// its slots. Only what the printer reports is shown.
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import MachinePicture from '#lib/components/MachinePicture.svelte';
	import ProgressRing from './ProgressRing.svelte';
	import SpoolRing from './SpoolRing.svelte';
	import type { ConnectionKind, Printer, PrinterLive } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import {
		activeTray,
		cardMode,
		duration,
		finishAt,
		isEmptyTray,
		modelLine as modelOf,
		nozzleSizes,
		readouts,
		statusPill,
		trayLabel
	} from '#lib/util/printerLive.ts';

	let {
		printer: p,
		live,
		kind,
		selected,
		itemCount,
		fitted,
		maintenanceDue,
		confirming = false,
		busy = false,
		onselect,
		ondetails,
		onedit,
		ondelete,
		onconfirm,
		oncancel
	}: {
		printer: Printer;
		/** What its connection reports, or null for a printer that isn't connected. */
		live: PrinterLive | null;
		kind: ConnectionKind | null;
		selected: boolean;
		/** Its equipment and accessories. */
		itemCount: number;
		/** What is on it now (nozzle, plate). */
		fitted: string[];
		/** How many maintenance tasks are due. */
		maintenanceDue: number;
		/** Asking whether to delete it. */
		confirming?: boolean;
		busy?: boolean;
		onselect: () => void;
		/** Opens its live view, connection and maintenance. */
		ondetails?: () => void;
		onedit: () => void;
		/** Asks to delete it; `onconfirm` deletes it. */
		ondelete: () => void;
		onconfirm?: () => void;
		oncancel?: () => void;
	} = $props();

	const mode = $derived(cardMode(live));
	const busyPrinting = $derived(mode === 'printing' || mode === 'paused');
	const t = $derived(live?.telemetry);
	// Temperatures; the filament shows as the slot rings.
	const temps = $derived(
		live && mode !== 'offline' ? readouts(live).filter((r) => r.key !== 'filament') : []
	);
	const active = $derived(live ? activeTray(live) : null);

	// How the last print ended, for a printer that is idle now.
	const ended: Record<string, { text: string; tone: string }> = {
		FINISH: { text: 'Finished', tone: 'ok' },
		// Klipper says complete, PrusaLink FINISHED and STOPPED.
		COMPLETE: { text: 'Finished', tone: 'ok' },
		FAILED: { text: 'Failed', tone: 'bad' },
		ERROR: { text: 'Error', tone: 'bad' },
		FINISHED: { text: 'Finished', tone: 'ok' },
		CANCELLED: { text: 'Cancelled', tone: 'line' },
		STOPPED: { text: 'Cancelled', tone: 'line' }
	};
	const last = $derived(
		mode === 'idle' && live?.job ? (ended[live.print_state?.toUpperCase() ?? ''] ?? null) : null
	);

	const tones: Record<string, string> = {
		ok: 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/60 dark:text-emerald-200',
		bad: 'bg-red-100 text-red-800 dark:bg-red-900/60 dark:text-red-200',
		line: 'text-slate-600 ring-1 ring-line-strong dark:text-slate-300'
	};

	const pill = $derived(statusPill(live));

	const nozzles = $derived(nozzleSizes(p));

	const modelLine = $derived(modelOf(p, kind));
</script>

<div
	class="flex h-full flex-col rounded-2xl bg-card text-sm shadow-sm motion-safe:transition motion-safe:hover:-translate-y-0.5 hover:shadow-md {selected
		? 'ring-2 ring-accent-500'
		: 'ring-1 ring-line'}"
>
	<button
		type="button"
		class="flex min-w-0 flex-1 flex-col rounded-t-2xl p-4 text-left {selected
			? 'bg-accent-50 dark:bg-accent-950/40'
			: 'hover:bg-slate-50 dark:hover:bg-slate-800/60'}"
		aria-pressed={selected}
		onclick={onselect}
	>
		<span class="flex gap-3">
			<span
				class="relative grid size-23 shrink-0 place-items-center rounded-2xl bg-radial-[at_50%_60%] from-accent-500/15 to-transparent to-70%"
			>
				<span
					class="motion-safe:transition {live?.state === 'offline' ? 'opacity-60 grayscale' : ''}"
				>
					<MachinePicture
						kind="printer"
						model={p.model}
						name={p.name}
						photoUrl={p.photo_url}
						size={busyPrinting ? 68 : 80}
						decorative
					/>
				</span>
				{#if busyPrinting}
					<span class="absolute -inset-1">
						<!-- The job panel's bar says the same, when it shows. -->
						<ProgressRing
							percent={live?.progress ?? null}
							size={100}
							stroke={4}
							decorative={live?.progress != null}
						/>
					</span>
				{/if}
			</span>
			<span class="min-w-0 flex-1">
				<span class="block truncate text-lg leading-snug font-semibold">{p.name}</span>
				{#if modelLine}
					<span class="block truncate text-sm text-slate-600 dark:text-slate-300">
						{modelLine}
					</span>
				{/if}
				<span class="mt-2 flex flex-wrap gap-1.5">
					<span
						class="inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-xs font-medium whitespace-nowrap {pill.tone}"
					>
						<span class="size-2 rounded-full {pill.dot}" aria-hidden="true"></span>
						{pill.text}
					</span>
					{#if maintenanceDue}
						<span
							class="inline-block rounded-full bg-amber-100 px-2 py-0.5 text-xs font-semibold whitespace-nowrap text-amber-900 dark:bg-amber-950 dark:text-amber-100"
						>
							{maintenanceDue === 1 ? '1 task due' : `${maintenanceDue} tasks due`}
						</span>
					{/if}
					{#if p.is_default}
						<span
							class="inline-block rounded-full bg-accent-100 px-2 py-0.5 text-xs font-medium whitespace-nowrap text-accent-800 dark:bg-accent-900/60 dark:text-accent-200"
						>
							default
						</span>
					{/if}
				</span>
			</span>
		</span>

		{#if busyPrinting && live && t}
			<span class="mt-3 block rounded-xl bg-raised px-3 py-2.5">
				<span class="flex items-baseline justify-between gap-2">
					<span class="truncate font-semibold">
						{live.job || (mode === 'paused' ? 'Paused' : 'Printing')}
					</span>
					{#if live.progress != null}
						<span class="font-mono font-bold tabular-nums">{live.progress}%</span>
					{/if}
				</span>
				{#if live.progress != null}
					<span
						class="my-1.5 block h-1.5 overflow-hidden rounded-full bg-line"
						role="progressbar"
						aria-label="Print progress"
						aria-valuemin={0}
						aria-valuemax={100}
						aria-valuenow={live.progress}
					>
						<span
							class="block h-full rounded-full bg-linear-to-r from-accent-500 to-amber-500 motion-safe:transition-[width] motion-safe:duration-700"
							style="width: {Math.min(100, Math.max(0, live.progress))}%"
						></span>
					</span>
				{/if}
				<span
					class="flex flex-wrap items-baseline justify-between gap-x-2 text-xs text-slate-600 dark:text-slate-400"
				>
					<span>
						{#if mode === 'paused'}<span class="font-semibold">
								Paused
							</span>{#if t.layer != null && t.layers != null}{' · '}{/if}{/if}{#if t.layer != null && t.layers != null}Layer
							<span class="tabular-nums">{t.layer} / {t.layers}</span>{/if}
					</span>
					{#if t.remaining_s != null}
						<span>
							<span class="tabular-nums">{duration(t.remaining_s)}</span> left · done
							<span class="tabular-nums">{finishAt(t.remaining_s, new Date())}</span>
						</span>
					{/if}
				</span>
			</span>
		{:else if last && live}
			<span class="mt-3 block rounded-xl border border-dashed border-line-strong px-3 py-2.5">
				<span class="block text-xs text-slate-600 dark:text-slate-400">Last print</span>
				<span class="mt-0.5 flex items-center justify-between gap-2">
					<span class="truncate font-semibold">{live.job}</span>
					<span
						class="inline-block rounded-full px-2 py-0.5 text-xs font-medium whitespace-nowrap {tones[
							last.tone
						]}"
					>
						{last.text}
					</span>
				</span>
			</span>
		{:else if mode === 'offline' && live && live.state !== 'offline'}
			<span
				class="mt-3 block rounded-xl border border-dashed border-line-strong px-3 py-2.5 text-xs text-slate-600 dark:text-slate-400"
			>
				Connecting…
			</span>
		{:else if live?.state === 'offline' && (live.message || live.last_seen_at)}
			<span
				class="mt-3 block rounded-xl border border-dashed border-line-strong px-3 py-2.5 text-xs text-slate-600 dark:text-slate-400"
			>
				{live?.message ?? ''}{live?.message && live?.last_seen_at ? ' ' : ''}{live?.last_seen_at
					? `Last seen ${dateTime(live.last_seen_at)}.`
					: ''}
			</span>
		{/if}

		{#if temps.length}
			<span class="mt-2.5 flex flex-wrap gap-1.5">
				{#each temps as r (r.key)}
					<span class="inline-flex items-center gap-1 rounded-lg bg-raised px-2 py-0.5 text-xs">
						{r.label}
						<b class="font-mono font-semibold tabular-nums">{r.value}</b>
						{#if r.target}
							<span class="font-mono text-slate-600 tabular-nums dark:text-slate-400">
								/{r.target}
							</span>
						{/if}
					</span>
				{/each}
			</span>
		{/if}

		{#if live && mode !== 'offline' && live.trays.length}
			<span class="mt-3 flex flex-wrap items-center gap-2">
				{#each live.trays as s, i (s.slot)}
					<SpoolRing
						color={isEmptyTray(s) ? null : (s.color_hex ?? '')}
						remain={s.remain_pct}
						size="sm"
						active={active?.slot === s.slot}
						label={trayLabel(s, i)}
					/>
				{/each}
			</span>
		{:else if p.loaded?.length}
			<span class="mt-3 block">
				<span class="stat-label">Loaded:</span>
				<span class="mt-1 flex flex-wrap gap-1.5">
					{#each p.loaded as l (l.slot)}
						<span
							class="inline-flex max-w-full min-w-0 items-center gap-1.5 rounded-full bg-slate-100 py-0.5 pr-2 pl-1 text-xs text-slate-700 dark:bg-slate-800 dark:text-slate-200"
						>
							{#if l.color_hex}<ColorSwatch hex={l.color_hex} size="xs" />{/if}
							<span class="truncate">{l.name}</span>
						</span>
					{/each}
				</span>
			</span>
		{/if}

		<span class="mt-3 block text-xs text-slate-600 dark:text-slate-400">
			<span class="font-mono tabular-nums">{nozzles} mm</span>{p.hardened_nozzle ? ' hardened' : ''}
			{p.extra_nozzles?.length ? 'nozzles' : 'nozzle'}{#if p.power_w}
				· <span class="font-mono tabular-nums">{p.power_w} W</span>{/if} ·
			<span class="whitespace-nowrap">
				<span class="font-mono tabular-nums">{itemCount}</span>
				{itemCount === 1 ? 'item' : 'items'}
			</span>{p.notes ? ` · ${p.notes}` : ''}
		</span>
		{#if fitted.length}
			<span class="mt-1 block text-xs text-slate-600 dark:text-slate-300">
				On it now: {fitted.join(', ')}
			</span>
		{/if}
	</button>
	<div
		class="flex flex-wrap items-center justify-end gap-1 border-t border-slate-100 px-2 py-1 dark:border-line-soft"
	>
		{#if confirming}
			<ConfirmInline
				message="Delete {p.name}? Its items stay, for any printer. Its tuned settings go."
				{busy}
				onconfirm={() => onconfirm?.()}
				oncancel={() => oncancel?.()}
			/>
		{:else}
			{#if ondetails}
				<button
					type="button"
					class="mr-auto inline-flex items-center gap-1.5 rounded px-3 py-2 font-semibold text-accent-700 hover:text-accent-800 pointer-coarse:min-h-11 dark:text-accent-400 dark:hover:text-accent-300"
					aria-label="View details of {p.name}"
					onclick={ondetails}
				>
					View details
				</button>
			{/if}
			<button
				type="button"
				data-write
				class="link-action rounded px-3 py-2 pointer-coarse:min-h-11"
				aria-label="Edit {p.name}"
				onclick={onedit}
			>
				Edit
			</button>
			<button
				type="button"
				data-write
				class="rounded px-3 py-2 text-sm text-slate-600 hover:text-red-600 pointer-coarse:min-h-11 dark:text-slate-400 dark:hover:text-red-400"
				aria-label="Delete {p.name}"
				onclick={ondelete}
			>
				Delete
			</button>
		{/if}
	</div>
</div>
