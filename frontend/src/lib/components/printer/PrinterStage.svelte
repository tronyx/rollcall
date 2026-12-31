<script lang="ts">
	// The selected printer up close: its job, its drawing with the readouts
	// around it, and its slots. Clicking a slot shows what is in it. Only what
	// the printer reports is shown; nothing here changes the printer.
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import MachinePicture from '#lib/components/MachinePicture.svelte';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import SlotDetails from './SlotDetails.svelte';
	import SpoolRing from './SpoolRing.svelte';
	import type { AmsUnit, Printer, PrinterConnection, Spool, Tray } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import {
		activeTray,
		cardMode,
		duration,
		finishAt,
		isEmptyTray,
		modelLine,
		nozzleSizes,
		readouts,
		seenAgo,
		statusPill,
		trayLabel,
		trayName,
		type Readout
	} from '#lib/util/printerLive.ts';
	import { amsUnitLabel } from '#lib/util/printerSlots.ts';
	import { untrack } from 'svelte';

	let {
		printer: p,
		connection,
		spools
	}: {
		printer: Printer;
		/** Its connection, or null for a printer that isn't connected. */
		connection: PrinterConnection | null;
		/** For the spool picked in each slot. */
		spools: Spool[];
	} = $props();

	// A turned-off connection shows as none, as on the cards.
	const live = $derived(
		connection && connection.enabled !== false && connection.live.state !== 'off'
			? connection.live
			: null
	);
	const mode = $derived(cardMode(live));
	const busy = $derived(mode === 'printing' || mode === 'paused');
	const pill = $derived(statusPill(live));
	const t = $derived(live?.telemetry);
	const tiles = $derived(live && mode !== 'offline' ? readouts(live) : []);
	const leftTiles = $derived(tiles.filter((r) => r.key === 'nozzle' || r.key === 'chamber'));
	const rightTiles = $derived(tiles.filter((r) => r.key === 'filament' || r.key === 'bed'));
	const active = $derived(live ? activeTray(live) : null);
	const faults = $derived(live?.state === 'online' ? live.faults : []);

	// "seen 3 min ago" moves on while the page is open.
	let now = $state(new Date());
	$effect(() => {
		const timer = setInterval(() => (now = new Date()), 30_000);
		return () => clearInterval(timer);
	});
	// Offline, the notice below says when it was last seen.
	const seen = $derived(
		live?.state === 'offline' ? null : seenAgo(live?.last_seen_at ?? null, now)
	);
	const subtitle = $derived(
		[modelLine(p, connection?.kind ?? null), seen].filter(Boolean).join(' · ')
	);

	const icons: Record<Exclude<Readout['key'], 'filament'>, IconName> = {
		nozzle: 'flame',
		chamber: 'thermometer',
		bed: 'heat'
	};

	// The slots, by the unit they are in, in the printer's order.
	type Group = { key: string; label: string; ams: AmsUnit | null; trays: [Tray, number][] };
	const groups = $derived.by(() => {
		if (!live || mode === 'offline') return [];
		const out: Group[] = [];
		live.trays.forEach((tr, i) => {
			const key = tr.unit == null ? 'none' : String(tr.unit);
			let g = out.find((x) => x.key === key);
			if (!g) {
				const ams = tr.unit == null ? null : (live.ams.find((a) => a.unit === tr.unit) ?? null);
				const label =
					tr.unit == null
						? connection?.kind === 'bambu'
							? 'External'
							: 'Tools'
						: (ams?.label ?? amsUnitLabel(tr.unit));
				g = { key, label, ams, trays: [] };
				out.push(g);
			}
			g.trays.push([tr, i]);
		});
		return out;
	});

	// The slot whose details are open, by its slot number.
	let picked = $state<number | null>(null);
	// Another printer picked: its pop-up starts closed.
	$effect.pre(() => {
		void p.id;
		untrack(() => (picked = null));
	});
	const pickedAt = $derived(live ? live.trays.findIndex((x) => x.slot === picked) : -1);
	const pickedTray = $derived(live && pickedAt >= 0 ? live.trays[pickedAt] : null);
	const pickedSpool = $derived.by(() => {
		const id = connection?.slots.find((s) => s.slot === picked)?.spool_id;
		return id ? (spools.find((s) => s.id === id) ?? null) : null;
	});
	// The slot went away (the printer stopped reporting it): close its pop-up
	// for good, so it doesn't open again by itself when the slot comes back.
	$effect.pre(() => {
		if (picked != null && !pickedTray) picked = null;
	});
	const pickedUnit = $derived(
		pickedTray?.unit != null ? (live?.ams.find((a) => a.unit === pickedTray.unit) ?? null) : null
	);

	// Where the tiles sit beside the 16rem drawing, for the leader lines:
	// one tile in the middle, two above and below it.
	const rows = (n: number) => (n === 1 ? [128] : [73, 183]);
	const leaderTo = (y: number) => y + (128 - y) * 0.35;

	const build = $derived(
		p.build_x_mm && p.build_y_mm && p.build_z_mm
			? `${p.build_x_mm} × ${p.build_y_mm} × ${p.build_z_mm} mm`
			: null
	);
</script>

<div class="flex flex-wrap items-start justify-between gap-3">
	<div class="min-w-0">
		<h2 class="truncate text-xl font-bold">{p.name}</h2>
		{#if subtitle}
			<p class="text-sm text-slate-600 dark:text-slate-300">{subtitle}</p>
		{/if}
	</div>
	<span
		class="inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-xs font-medium whitespace-nowrap {pill.tone}"
	>
		<span class="size-2 rounded-full {pill.dot}" aria-hidden="true"></span>
		{pill.text}
	</span>
</div>

{#snippet faultList()}
	<ul class="mt-1 space-y-0.5 text-sm text-amber-800 dark:text-amber-200">
		{#each faults as fault (fault.code)}
			<li>{fault.text}</li>
		{/each}
	</ul>
{/snippet}

{#if busy && live && t}
	<div
		class="mt-4 grid grid-cols-1 items-center gap-x-5 gap-y-1.5 rounded-xl bg-raised bg-linear-135 from-accent-500/10 to-transparent to-60% px-4 py-3.5 ring-1 ring-line sm:grid-cols-[1fr_auto]"
	>
		<div class="min-w-0">
			<p class="truncate font-semibold">
				{live.job || (mode === 'paused' ? 'Paused' : 'Printing')}
			</p>
			{#if live.progress != null}
				<p class="font-mono text-3xl font-extrabold tracking-tight tabular-nums">
					{live.progress}%
				</p>
			{/if}
		</div>
		<div
			class="flex flex-wrap gap-x-4 text-sm text-slate-600 sm:justify-self-end dark:text-slate-400"
		>
			{#if t.elapsed_s != null}
				<span>
					Elapsed
					<b class="font-mono text-slate-900 tabular-nums dark:text-slate-100">
						{duration(t.elapsed_s)}
					</b>
				</span>
			{/if}
			{#if t.remaining_s != null}
				<span>
					Left
					<b class="font-mono text-slate-900 tabular-nums dark:text-slate-100">
						{duration(t.remaining_s)}
					</b>
				</span>
				<span>
					Done at
					<b class="font-mono text-slate-900 tabular-nums dark:text-slate-100">
						{finishAt(t.remaining_s, now)}
					</b>
				</span>
			{/if}
		</div>
		{#if live.progress != null}
			<div
				class="h-2 overflow-hidden rounded-full bg-line sm:col-span-2"
				role="progressbar"
				aria-label="Print progress"
				aria-valuemin={0}
				aria-valuemax={100}
				aria-valuenow={live.progress}
			>
				<div
					class="h-full rounded-full bg-linear-to-r from-accent-500 to-amber-500 motion-safe:transition-[width] motion-safe:duration-700"
					style="width: {Math.min(100, Math.max(0, live.progress))}%"
				></div>
			</div>
		{/if}
		<div class="text-xs text-slate-600 sm:col-span-2 dark:text-slate-400">
			<p>
				{#if mode === 'paused'}<span class="font-semibold">Paused</span>
					·{' '}{/if}{#if t.layer != null && t.layers != null}Layer
					<span class="font-mono tabular-nums">{t.layer} / {t.layers}</span>
					·{' '}{/if}{#if t.speed}Speed
					<b class="text-slate-900 dark:text-slate-100">{t.speed}</b> ·{' '}{/if}{faults.length ===
				0
					? 'No faults'
					: faults.length === 1
						? '1 fault'
						: `${faults.length} faults`}
			</p>
			{#if faults.length}{@render faultList()}{/if}
		</div>
	</div>
{:else if mode === 'offline' && live && live.state !== 'offline'}
	<p
		class="mt-4 rounded-xl border border-dashed border-line-strong px-4 py-3 text-sm text-slate-600 dark:text-slate-400"
	>
		Connecting…
	</p>
{:else if live?.state === 'offline' && (live.message || live.last_seen_at)}
	<p
		class="mt-4 rounded-xl border border-dashed border-line-strong px-4 py-3 text-sm text-slate-600 dark:text-slate-400"
	>
		{[live.message, live.last_seen_at ? `Last seen ${dateTime(live.last_seen_at)}.` : null]
			.filter(Boolean)
			.join(' ')}
	</p>
{:else if faults.length}
	<div class="mt-4 rounded-xl bg-raised px-4 py-3 ring-1 ring-line">
		<p class="text-xs text-slate-600 dark:text-slate-400">
			{faults.length === 1 ? '1 fault' : `${faults.length} faults`}
		</p>
		{@render faultList()}
	</div>
{/if}

{#snippet tile(r: Readout)}
	<div class="flex min-w-0 items-center gap-2.5 rounded-xl bg-raised px-3 py-2.5 ring-1 ring-line">
		<span
			class="grid size-8 shrink-0 place-items-center rounded-lg bg-card text-accent-600 dark:text-accent-400"
		>
			{#if r.key === 'filament'}
				{#if active}
					<SpoolRing
						color={isEmptyTray(active) ? null : (active.color_hex ?? '')}
						remain={active.remain_pct}
						size="sm"
						label={trayLabel(active, live?.trays.indexOf(active) ?? 0)}
					/>
				{/if}
			{:else}
				<MenuIcon name={icons[r.key]} class="size-4.5" />
			{/if}
		</span>
		<span class="min-w-0">
			<span class="block truncate text-xs text-slate-600 dark:text-slate-400">{r.label}</span>
			<span
				class="block truncate text-lg leading-tight font-bold {r.key === 'filament'
					? ''
					: 'font-mono tabular-nums'}"
			>
				{r.value}
				{#if r.target}
					<small class="font-mono text-xs font-semibold text-slate-600 dark:text-slate-400">
						/ {r.target}
					</small>
				{/if}
			</span>
		</span>
	</div>
{/snippet}

{#if !live}
	<div class="mt-4 grid items-center gap-4 sm:grid-cols-[14rem_1fr]">
		<div
			class="grid h-48 place-items-center rounded-full bg-radial from-accent-500/15 to-transparent to-68% sm:h-56"
		>
			<MachinePicture
				kind="printer"
				model={p.model}
				name={p.name}
				photoUrl={p.photo_url}
				sizeClass="size-40 sm:size-48"
				decorative
				maker
			/>
		</div>
		<div class="min-w-0 text-sm">
			<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
				<dt class="text-slate-600 dark:text-slate-400">
					{p.extra_nozzles?.length ? 'Nozzles' : 'Nozzle'}
				</dt>
				<dd class="font-mono tabular-nums">
					{nozzleSizes(p)} mm{p.hardened_nozzle ? ', hardened' : ''}
				</dd>
				{#if build}
					<dt class="text-slate-600 dark:text-slate-400">Build volume</dt>
					<dd class="font-mono tabular-nums">{build}</dd>
				{/if}
				{#if p.power_w}
					<dt class="text-slate-600 dark:text-slate-400">Power</dt>
					<dd class="font-mono tabular-nums">{p.power_w} W</dd>
				{/if}
			</dl>
			{#if p.loaded?.length}
				<p class="mt-3 stat-label">Loaded:</p>
				<div class="mt-1 flex flex-wrap gap-1.5">
					{#each p.loaded as l (l.slot)}
						<span
							class="inline-flex max-w-full min-w-0 items-center gap-1.5 rounded-full bg-slate-100 py-0.5 pr-2 pl-1 text-xs text-slate-700 dark:bg-slate-800 dark:text-slate-200"
						>
							{#if l.color_hex}<ColorSwatch hex={l.color_hex} size="xs" />{/if}
							<span class="truncate">{l.name}</span>
						</span>
					{/each}
				</div>
			{/if}
			<p class="mt-3 text-slate-600 dark:text-slate-400">
				Connect it below to see its job, temperatures and slots here.
			</p>
		</div>
	</div>
{:else if tiles.length}
	<div class="mt-4 grid grid-cols-2 gap-3 lg:grid-cols-[1fr_16rem_1fr] lg:items-center lg:gap-x-4">
		<div
			class="relative col-span-2 grid h-48 place-items-center rounded-full bg-radial from-accent-500/15 to-transparent to-68% lg:col-span-1 lg:col-start-2 lg:row-start-1 lg:h-64"
		>
			<!-- Dashed lines from the tiles to the drawing, with room for them only on a wide screen. -->
			<svg
				class="pointer-events-none absolute inset-y-0 -inset-x-4 hidden h-full w-[calc(100%+2rem)] lg:block"
				viewBox="0 0 288 256"
				aria-hidden="true"
			>
				{#each rows(leftTiles.length) as y, i (i)}
					{#if i < leftTiles.length}
						<path
							d="M0 {y} H40 L100 {leaderTo(y)}"
							class="fill-none stroke-line-strong"
							stroke-width="1.2"
							stroke-dasharray="3 4"
						/>
						<circle cx="100" cy={leaderTo(y)} r="3" class="fill-accent-500" />
					{/if}
				{/each}
				{#each rows(rightTiles.length) as y, i (i)}
					{#if i < rightTiles.length}
						<path
							d="M288 {y} H248 L188 {leaderTo(y)}"
							class="fill-none stroke-line-strong"
							stroke-width="1.2"
							stroke-dasharray="3 4"
						/>
						<circle cx="188" cy={leaderTo(y)} r="3" class="fill-accent-500" />
					{/if}
				{/each}
			</svg>
			<MachinePicture
				kind="printer"
				model={p.model}
				name={p.name}
				photoUrl={p.photo_url}
				sizeClass="size-36 lg:size-56"
				decorative
				maker
			/>
		</div>
		<div class="contents lg:col-start-1 lg:row-start-1 lg:flex lg:flex-col lg:gap-12">
			{#each leftTiles as r (r.key)}{@render tile(r)}{/each}
		</div>
		<div class="contents lg:col-start-3 lg:row-start-1 lg:flex lg:flex-col lg:gap-12">
			{#each rightTiles as r (r.key)}{@render tile(r)}{/each}
		</div>
	</div>
{/if}

{#if groups.length}
	<!-- Units side by side, each as wide as its slots, so many one-slot units
	     (AMS HT) fill a row instead of a column. -->
	<div class="mt-5 flex flex-wrap items-start gap-x-6 gap-y-5">
		{#each groups as g (g.key)}
			<div class="min-w-0 max-w-full" role="group" aria-label={g.label}>
				<div class="flex flex-wrap items-center justify-between gap-x-3 text-sm">
					<span>
						<b>{g.label}</b>
						<span class="text-slate-600 dark:text-slate-400">
							· {g.trays.length === 1 ? '1 slot' : `${g.trays.length} slots`}
						</span>
					</span>
					{#if g.ams && (g.ams.humidity_pct != null || g.ams.humidity_level != null || g.ams.temperature_c != null)}
						<span class="flex items-center gap-3 text-slate-600 dark:text-slate-400">
							{#if g.ams.humidity_pct != null}
								<span class="inline-flex items-center gap-1" title="Humidity">
									<MenuIcon name="droplet" class="size-3.5" />
									<span class="sr-only">Humidity</span>
									<b class="font-mono text-slate-900 tabular-nums dark:text-slate-100">
										{g.ams.humidity_pct}%
									</b>
								</span>
							{:else if g.ams.humidity_level != null}
								<!-- Units without a sensor in percent give a level, as amsAir words it. -->
								<span class="inline-flex items-center gap-1">
									<MenuIcon name="droplet" class="size-3.5" />
									<span>
										humidity level
										<b class="font-mono text-slate-900 tabular-nums dark:text-slate-100">
											{g.ams.humidity_level}
										</b>
										of 5
									</span>
								</span>
							{/if}
							{#if g.ams.temperature_c != null}
								<span class="inline-flex items-center gap-1" title="Temperature">
									<MenuIcon name="thermometer" class="size-3.5" />
									<span class="sr-only">Temperature</span>
									<b class="font-mono text-slate-900 tabular-nums dark:text-slate-100">
										{Math.round(g.ams.temperature_c)}°
									</b>
								</span>
							{/if}
						</span>
					{/if}
				</div>
				<div class="mt-2 flex flex-wrap gap-2">
					{#each g.trays as [tr, i] (tr.slot)}
						{@const on = active?.slot === tr.slot}
						<button
							type="button"
							class="flex w-19 min-w-0 flex-col items-center gap-1 rounded-xl bg-raised px-1.5 pt-2.5 pb-2 motion-safe:transition {on
								? 'ring-2 ring-accent-500'
								: 'ring-1 ring-line hover:ring-line-strong'}"
							aria-label={trayLabel(tr, i)}
							aria-current={on ? 'true' : undefined}
							onclick={() => (picked = tr.slot)}
						>
							<span
								class="text-xs font-bold {on
									? 'text-accent-600 dark:text-accent-400'
									: 'text-slate-600 dark:text-slate-400'}"
							>
								{tr.position != null ? tr.position + 1 : i + 1}
							</span>
							<SpoolRing
								color={isEmptyTray(tr) ? null : (tr.color_hex ?? '')}
								remain={tr.remain_pct}
								size="lg"
								label={trayLabel(tr, i)}
							/>
							<span class="max-w-full truncate text-xs font-semibold">
								{isEmptyTray(tr) ? 'Empty' : (tr.filament_type ?? 'Filament')}
							</span>
							{#if tr.remain_pct != null && !isEmptyTray(tr)}
								<span class="text-xs text-slate-600 tabular-nums dark:text-slate-400">
									{tr.remain_pct}%
								</span>
							{/if}
						</button>
					{/each}
				</div>
			</div>
		{/each}
	</div>
{/if}

<Modal
	open={pickedTray != null}
	title={pickedTray ? trayName(pickedTray, pickedAt) : ''}
	width="lg"
	onclose={() => (picked = null)}
>
	{#if pickedTray}
		<SlotDetails tray={pickedTray} index={pickedAt} unit={pickedUnit} spool={pickedSpool} />
	{/if}
</Modal>
