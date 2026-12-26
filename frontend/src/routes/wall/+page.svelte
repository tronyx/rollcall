<script lang="ts">
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Dryer, Printer, PrinterConnection, Spool, Tray } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import WallDryer from '#lib/components/wall/WallDryer.svelte';
	import { hosting } from '#lib/state/hosting.svelte.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { serverNow, useServerClock } from '#lib/state/serverClock.ts';
	import { grams } from '#lib/util/format.ts';
	import { HOSTED_PRINTERS } from '#lib/util/hosted.ts';
	import { activity, slotTrays } from '#lib/util/printerSlots.ts';
	import { spoolLabel } from '#lib/util/prints.ts';
	import { onMount } from 'svelte';

	// A screen by the printers: what's loaded where, how much is left, what
	// each printer is doing, and what's in the dryers. It refreshes by itself.
	const POLL_MS = 15_000;

	let printers = $state<Printer[]>([]);
	let connections = $state<PrinterConnection[]>([]);
	let dryers = $state<Dryer[]>([]);
	let spools = $state<Spool[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let updated = $state<Date | null>(null);
	let fullscreen = $state(false);
	// The clock the dryers' countdowns go by: the server's, so a tablet whose
	// own clock is off still counts right.
	let now = $state(serverNow());

	// Up to this many loaded and drying spools are asked for one by one; a wall
	// of more than that reads the whole inventory in one go instead. Room for
	// four 4-slot printers and a couple of dryers.
	const ONE_BY_ONE = 24;

	/**
	 * The spools in the printers' slots and in the dryers, which are all this
	 * page shows of the inventory.
	 */
	async function loaded(of: PrinterConnection[], drying: Dryer[]): Promise<Spool[]> {
		const ids = [
			...new Set([
				...of
					.filter((c) => c.enabled)
					.flatMap((c) => c.slots.map((sl) => sl.spool_id))
					.filter((id): id is string => !!id),
				...drying.flatMap((d) => d.drying.map((run) => run.spool_id))
			])
		];
		if (ids.length > ONE_BY_ONE) return api.spools({ include_empty: true });
		// One that is gone (deleted, or no longer shared) just doesn't show.
		const found = await Promise.all(ids.map((id) => api.spool(id).catch(() => null)));
		return found.filter((s): s is Spool => s !== null);
	}

	async function load() {
		try {
			const [p, c, d] = await Promise.all([api.printers(), api.printerConnections(), api.dryers()]);
			const sp = await loaded(c, d);
			[printers, connections, dryers, spools] = [p, c, d, sp];
			error = null;
			updated = new Date();
			now = serverNow();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the wall.';
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		load();
		const t = setInterval(load, POLL_MS);
		// Between loads, so a dryer's time left counts down by the minute.
		const tick = setInterval(() => (now = serverNow()), 10_000);
		const stopClock = useServerClock(() => (now = serverNow()));
		// Starting and ending a dry are changes to spools.
		const stop = onLiveChange(
			['spools', 'printers', 'printer-connections', 'prints', 'dryers'],
			load
		);
		// Keep the screen on while it's showing, where the browser allows it.
		let lock: WakeLockSentinel | null = null;
		const wake = async () => {
			try {
				if (document.visibilityState === 'visible')
					lock = await navigator.wakeLock?.request('screen');
			} catch {
				// Not allowed here; the screen may sleep.
			}
		};
		wake();
		document.addEventListener('visibilitychange', wake);
		const onFull = () => (fullscreen = !!document.fullscreenElement);
		document.addEventListener('fullscreenchange', onFull);
		return () => {
			clearInterval(t);
			clearInterval(tick);
			stopClock();
			stop();
			lock?.release().catch(() => {});
			document.removeEventListener('visibilitychange', wake);
			document.removeEventListener('fullscreenchange', onFull);
		};
	});

	function toggleFullscreen() {
		if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
		else document.documentElement.requestFullscreen?.().catch(() => {});
	}

	const shown = $derived(
		connections
			.filter((c) => c.enabled)
			.map((c) => ({
				c,
				printer: printers.find((p) => p.id === c.printer_id),
				trays: slotTrays(c)
			}))
			.filter((x) => x.printer)
			.sort((a, b) => a.printer!.name.localeCompare(b.printer!.name))
	);

	function spoolFor(c: PrinterConnection, t: Tray): Spool | undefined {
		const id = c.slots.find((s) => s.slot === t.slot)?.spool_id;
		return id ? spools.find((s) => s.id === id) : undefined;
	}

	function pct(s: Spool): number {
		return Math.max(0, Math.min(100, s.remaining_pct));
	}

	const stateDot: Record<string, string> = {
		online: 'bg-emerald-500',
		connecting: 'bg-amber-400',
		offline: 'bg-red-500',
		off: 'bg-slate-500'
	};
</script>

<svelte:head>
	<title>Wall · Rollcall</title>
</svelte:head>

<div class="min-h-dvh bg-slate-950 p-4 text-slate-100 sm:p-6">
	<header class="mb-5 flex flex-wrap items-center justify-between gap-3">
		<div class="flex items-center gap-3">
			<a
				href={resolve('/equipment')}
				class="inline-flex items-center justify-center rounded-lg px-2 py-1 text-sm font-medium text-slate-400 hover:text-white pointer-coarse:min-h-11 pointer-coarse:min-w-11"
				aria-label="Back to printers"
			>
				←
			</a>
			<h1 class="text-xl font-bold tracking-tight sm:text-2xl">
				{dryers.length ? 'Printers and dryers' : 'Printers'}
			</h1>
		</div>
		<div class="flex items-center gap-3 text-sm text-slate-400">
			{#if updated}
				<span class="tabular-nums" title="Refreshes every {POLL_MS / 1000} seconds">
					{updated.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })}
				</span>
			{/if}
			<button
				type="button"
				onclick={toggleFullscreen}
				class="rounded-lg px-3 py-1.5 font-medium text-slate-200 ring-1 ring-slate-700 hover:bg-slate-800"
			>
				{fullscreen ? 'Exit full screen' : 'Full screen'}
			</button>
		</div>
	</header>

	{#if error}
		<p class="mb-4 rounded-lg bg-red-950 px-3 py-2 text-sm text-red-100" role="alert">{error}</p>
	{/if}

	{#if loading}
		<p class="py-16 text-center text-slate-400">Loading…</p>
	{:else if !shown.length}
		<div class="mx-auto max-w-md text-center {dryers.length ? 'py-6' : 'py-16'}">
			<p class="text-lg font-medium">No connected printers yet.</p>
			{#if hosting.hosted}
				<p class="mt-2 text-slate-400">{HOSTED_PRINTERS}</p>
			{:else}
				<p class="mt-2 text-slate-400" data-write>
					Connect a Bambu Lab, Klipper or Prusa printer on the
					<a href={resolve('/equipment')} class="tap-pad font-semibold text-accent-400">
						Printers page
					</a>, and its slots show here.
				</p>
			{/if}
		</div>
	{:else}
		<div class="grid gap-4 {shown.length > 1 ? 'xl:grid-cols-2' : ''}">
			{#each shown as { c, printer, trays } (c.printer_id)}
				{@const doing = activity(c.live)}
				<section class="rounded-2xl bg-slate-900 p-4 ring-1 ring-slate-800 sm:p-5">
					<div class="mb-3 flex flex-wrap items-baseline justify-between gap-2">
						<h2 class="flex items-center gap-2 text-lg font-semibold sm:text-xl">
							<span
								class="size-2.5 rounded-full {stateDot[c.live.state] ?? 'bg-slate-500'}"
								aria-hidden="true"
							></span>
							{printer!.name}
						</h2>
						<p class="text-sm text-slate-300">
							{c.live.state === 'online'
								? doing.text
								: c.live.state === 'offline'
									? 'Not connected'
									: 'Connecting…'}
						</p>
					</div>
					{#if doing.printing && c.live.progress != null}
						<div
							class="mb-4 h-1.5 rounded-full bg-slate-800"
							role="progressbar"
							aria-label="Print progress"
							aria-valuenow={c.live.progress}
							aria-valuemin="0"
							aria-valuemax="100"
						>
							<div
								class="h-1.5 rounded-full {doing.paused ? 'bg-amber-400' : 'bg-accent-500'}"
								style="width: {c.live.progress}%"
							></div>
						</div>
					{/if}
					{#if !trays.length}
						<p class="text-sm text-slate-400">The printer hasn't reported its slots yet.</p>
					{:else}
						<ul
							class="grid grid-cols-2 gap-3 sm:grid-cols-4 {shown.length > 1
								? ''
								: 'lg:grid-cols-6'}"
						>
							{#each trays as t (t.slot)}
								{@const s = spoolFor(c, t)}
								<li class="flex min-w-0 flex-col rounded-xl bg-slate-800/70 p-3">
									<div class="mb-2 flex items-center gap-2">
										<ColorSwatch
											of={s ?? { color_hex: t.color_hex }}
											size="custom"
											class="size-8"
											surface="dark"
										/>
										<span class="text-xs leading-tight text-slate-400">{t.label}</span>
									</div>
									{#if s}
										<a
											href={resolve('/spools/[id]', { id: s.id })}
											class="line-clamp-2 text-sm leading-snug font-medium hover:underline"
										>
											{spoolLabel(s)}
										</a>
										<p
											class="mt-auto pt-2 text-2xl font-semibold tabular-nums {s.is_low_stock
												? 'text-red-400'
												: ''}"
										>
											{grams(s.remaining_weight_g)}
										</p>
										<div class="mt-1 h-1.5 rounded-full bg-slate-700" aria-hidden="true">
											<div
												class="h-1.5 rounded-full {s.is_low_stock
													? 'bg-red-500'
													: 'bg-emerald-500'}"
												style="width: {pct(s)}%"
											></div>
										</div>
										<div class="mt-2 flex min-h-5 flex-wrap gap-1 text-[11px] font-medium">
											{#if s.is_low_stock}
												<span class="rounded-full bg-red-950 px-2 py-0.5 text-red-200">low</span>
											{/if}
											{#if s.needs_drying}
												<span class="rounded-full bg-sky-950 px-2 py-0.5 text-sky-200">
													needs drying
												</span>
											{/if}
											{#if s.is_abrasive && !printer!.hardened_nozzle}
												<span class="rounded-full bg-amber-950 px-2 py-0.5 text-amber-200">
													abrasive · no hardened nozzle
												</span>
											{/if}
										</div>
									{:else}
										<p class="text-sm text-slate-300">
											{[t.name, t.filament_type].filter(Boolean).join(' · ') || 'Empty'}
										</p>
										<p class="mt-auto pt-2 text-xs text-slate-400">No Rollcall spool picked</p>
									{/if}
								</li>
							{/each}
						</ul>
					{/if}
				</section>
			{/each}
		</div>
	{/if}

	{#if !loading && dryers.length}
		<section class="mt-8" aria-labelledby="wall-dryers">
			<h2 id="wall-dryers" class="mb-3 text-lg font-semibold text-slate-300 sm:text-xl">Dryers</h2>
			<div class="grid gap-4 {dryers.length > 1 ? 'xl:grid-cols-2' : ''}">
				{#each dryers as d (d.id)}
					<WallDryer dryer={d} {spools} {now} wide={dryers.length === 1} />
				{/each}
			</div>
		</section>
	{/if}
</div>
