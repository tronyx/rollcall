<script lang="ts">
	import { notSignIn, secretField } from '#lib/autofill.ts';
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import { onMount, tick, untrack } from 'svelte';
	import { resolve } from '$app/paths';
	import {
		activity,
		amsAir,
		amsUnitLabel,
		CONNECTION_KINDS,
		slotTrays
	} from '#lib/util/printerSlots.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		ConnectionKind,
		FoundPrinter,
		Connector,
		PrintSlot,
		Printer,
		PrinterConnection,
		Spool,
		Tray
	} from '#lib/api/types.ts';
	import { sortByName, spoolChoices } from '#lib/util/prints.ts';
	import SpoolPicker from '#lib/components/SpoolPicker.svelte';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import { slotChoices } from '#lib/util/shelf.ts';
	import { loadPrinters } from '#lib/state/printers.svelte.ts';
	import { hosting } from '#lib/state/hosting.svelte.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { viewOnly } from '#lib/state/session.svelte.ts';
	import { HOSTED_PRINTERS } from '#lib/util/hosted.ts';
	import Help from './Help.svelte';
	import FindPrinters from './FindPrinters.svelte';
	const uid = $props.id();

	let {
		printer,
		connection,
		spools,
		onchange,
		onslots
	}: {
		printer: Printer;
		connection: PrinterConnection | null;
		spools: Spool[];
		/** After the connection or a slot changed. */
		onchange: (c: PrinterConnection | null) => void;
		/** After a spool was loaded by hand into a printer that isn't connected. */
		onslots?: () => void | Promise<void>;
	} = $props();

	// A printer that isn't connected: its slots, loaded by hand.
	const handSlots = $derived(slotChoices(printer, null));
	const loadedIn = (slot: number) => printer.loaded?.find((l) => l.slot === slot)?.spool_id;
	function handChoices(current: string | undefined): Spool[] {
		const list = spools.filter((s) => s.status !== 'empty' && s.status !== 'archived');
		const cur = current ? spools.find((s) => s.id === current) : undefined;
		return sortByName(cur && !list.includes(cur) ? [cur, ...list] : list);
	}
	async function loadByHand(slot: number, spoolId: string | null) {
		error = null;
		try {
			await api.setPrinterSlot(printer.id, slot, spoolId);
			await loadPrinters(true);
			await onslots?.();
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not change the slot.';
		}
	}

	/** The form's way to the printer when it is Rollcall itself; a connector's id is the other kind. */
	const DIRECT = 'direct';
	/** No way chosen yet: a printer whose connector was removed, or several connectors on a hosted Rollcall. */
	const UNCHOSEN = '';

	/**
	 * The connectors a printer can connect through, as the server lists them
	 * for this account: null until it has said, none for an account that
	 * isn't shown them. One that isn't paired yet connects nothing.
	 */
	let connectors = $state<Connector[] | null>(null);
	async function loadConnectors() {
		// A view-only account connects no printer, through a connector or not.
		if (viewOnly()) {
			connectors = [];
			return;
		}
		try {
			const list = await api.connectors();
			connectors = Array.isArray(list) ? list.filter((h) => h.paired) : [];
		} catch (err) {
			// Refused: this account may not use connectors (any more). Anything
			// else leaves what was known.
			if (err instanceof ApiError && err.status === 403) connectors = [];
			else connectors ??= [];
		}
	}
	onMount(() => {
		// A hosted Rollcall offers a connection only when there is a connector
		// to go through, so there it is asked at once. Elsewhere the form
		// asks when it opens: a printer's card by itself needs no connectors.
		if (hosting.hosted) void loadConnectors();
		// A connector that was added, paired, renamed or removed, or that came or went.
		return onLiveChange(['connectors'], () => {
			if (connectors !== null) void loadConnectors();
		});
	});
	/**
	 * The connectors to choose from. The one the connection has is among them
	 * also for an account that is no longer shown the connectors: it can keep
	 * that connector, to turn the connection off.
	 */
	const connectorChoices = $derived.by(() => {
		const list = (connectors ?? []).map((h) => ({
			id: h.id,
			label: h.connected ? h.name : `${h.name} (not connected)`
		}));
		const own = connection?.connector;
		if (own && !list.some((h) => h.id === own.id)) list.push({ id: own.id, label: own.name });
		return list;
	});
	/**
	 * The connector this connection went through was removed, and nobody has
	 * said since how the printer is reached. The form asks, with nothing
	 * chosen, and the server turns the connection on only once it is said.
	 */
	const lostConnector = $derived(!!connection?.connector_removed);
	/** A hosted Rollcall connects to no printer itself: with no connector there is no way to one. */
	const noWay = $derived(hosting.hosted && connectorChoices.length === 0);
	/** There is something to choose: a connector to go through, or a way to say anew. */
	const choosesWay = $derived(connectorChoices.length > 0 || lostConnector);
	/**
	 * Whether Rollcall follows this printer: not on a hosted Rollcall unless
	 * the connection goes through a connector.
	 */
	const followed = $derived(!hosting.hosted || !!connection?.connector);

	let editing = $state(false);
	let form = $state({
		kind: 'bambu' as ConnectionKind,
		host: '',
		serial: '',
		username: '',
		secret: '',
		enabled: true,
		/** [`DIRECT`], a connector's id, or [`UNCHOSEN`]. */
		way: DIRECT
	});
	/** The connection goes through a connector: its printer is one on that connector's list. */
	const through = $derived(form.way !== DIRECT && form.way !== UNCHOSEN);
	let formEl = $state<HTMLFormElement>();
	/** In an address field that isn't typed in: the connector's list has the address. */
	const FROM_LIST = 'Choose it with Find printers';
	/**
	 * Fills the form from a printer that was found; its secret is still yours
	 * to type. One from a connector's list goes through that connector, and one
	 * Rollcall found itself is reached directly.
	 */
	async function useFound(p: FoundPrinter) {
		// The way first: choosing it may put back what the form had for it,
		// which this printer then takes the place of.
		if (p.connector) chooseWay(p.connector.id);
		else if (!hosting.hosted) chooseWay(DIRECT);
		form.kind = p.kind;
		form.host = p.host;
		// A code already typed was for another printer: it isn't sent to this one.
		form.secret = '';
		if (p.kind === 'bambu') form.serial = p.serial ?? '';
		await tick();
		formEl?.querySelector<HTMLInputElement>('[data-secret]')?.focus();
	}
	/** A printer as the form names it: its address, with the kind and serial number that go with it. */
	interface Named {
		host: string;
		kind: ConnectionKind;
		serial: string;
	}
	/**
	 * The printer the form had for the other kind of way, while this edit
	 * lasts: what was typed for a direct connection, and what a connector is to
	 * reach. Each is put back when its kind of way is chosen again.
	 */
	let directPrinter: Named | null = null;
	let connectorPrinter: Named | null = null;
	/**
	 * Chooses how the printer is reached. An address that came from a
	 * connector's list, or was saved for a connector to reach, is one on that
	 * connector's network: it is never carried into a direct connection. Typed
	 * there, it is an address like any other, which the server checks. Nor
	 * does a typed address stay in the field under a connector, where it can't
	 * be changed and may not be on the connector's list.
	 *
	 * Neither is thrown away: the arrow keys pass through Directly on the
	 * way from one connector to another, and that must not cost the address.
	 * Between connectors, and from nothing chosen to a connector, it stays.
	 *
	 * The kind and the serial number are the printer's, so they come back
	 * with its address. A secret typed meanwhile was for the printer at the
	 * address that goes: whenever the swap empties or changes the address,
	 * it isn't left in the form to be sent to another one.
	 */
	function chooseWay(way: string) {
		const wasDirect = form.way === DIRECT;
		const direct = way === DIRECT;
		if (direct !== wasDirect) {
			const leaving: Named = { host: form.host, kind: form.kind, serial: form.serial };
			const back = direct ? directPrinter : connectorPrinter;
			if (direct) connectorPrinter = leaving;
			else directPrinter = leaving;
			if (back?.host.trim()) {
				form.host = back.host;
				form.kind = back.kind;
				form.serial = back.serial;
			} else {
				form.host = '';
			}
			if (form.host.trim() !== leaving.host.trim()) form.secret = '';
		}
		form.way = way;
	}
	/** The way the form opens with. */
	function firstWay(): string {
		if (connection?.connector) return connection.connector.id;
		if (lostConnector) return UNCHOSEN;
		if (!hosting.hosted) return DIRECT;
		// On a hosted Rollcall a new printer goes through the connector, when there is only the one.
		return !connection && connectorChoices.length === 1 ? connectorChoices[0].id : UNCHOSEN;
	}
	/**
	 * The side the connection is on stays as it was saved: a connector's network,
	 * or Rollcall's own. Another connector is the same side. A connection whose
	 * connector was removed was a connector's, and still is while nothing is chosen.
	 */
	const sameSide = $derived(
		(!!connection?.connector || lostConnector) ===
			(through || (lostConnector && form.way === UNCHOSEN))
	);
	/**
	 * A secret saved for the kind of printer picked now, at the address it was
	 * saved for, on the side it was saved for. The server keeps it only then:
	 * it isn't sent to a new address, nor to the same address from the other
	 * side, where it must be entered again.
	 */
	const keepsSecret = $derived(
		!!connection?.has_secret &&
			sameSide &&
			connection.kind === form.kind &&
			connection.host.trim().toLowerCase() === form.host.trim().toLowerCase()
	);
	/**
	 * The saved secret is forgotten because the way crosses between a connector
	 * and Directly: the form says why it asks again, until one is typed.
	 */
	const forgetsSecret = $derived(!!connection?.has_secret && !sameSide && !form.secret.trim());
	let busy = $state(false);
	let error = $state<string | null>(null);
	let confirmRemove = $state(false);

	// The connection form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => editing && changed(form, opened), 'the connection');

	function startEdit() {
		form = {
			kind: connection?.kind ?? 'bambu',
			host: connection?.host ?? '',
			serial: connection?.serial ?? '',
			// PrusaLink's usual user name, for a connection that isn't one
			// yet. One saved without a user name keeps none: a save that
			// changes nothing must send what is stored.
			username: connection?.kind === 'prusalink' ? (connection.username ?? '') : 'maker',
			secret: '',
			// A printer that lost its connector was turned off by that: if it was
			// on before, choosing how it is reached is what turns it on again.
			// One its owner had turned off stays off. Nothing is sent before a
			// way is chosen.
			enabled: lostConnector ? !!connection?.enabled_before_removal : (connection?.enabled ?? true),
			way: firstWay()
		};
		directPrinter = null;
		connectorPrinter = null;
		if (!hosting.hosted) void loadConnectors();
		editing = true;
		error = null;
		opened = $state.snapshot(form);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (form.way === UNCHOSEN) {
			error = 'Choose how Rollcall reaches this printer.';
			// To what is missing: the first of the ways to choose from.
			formEl?.querySelector<HTMLInputElement>('[data-way]')?.focus();
			return;
		}
		// An address a connector reaches isn't typed, so the field can't ask for it itself.
		if (through && !form.host.trim()) {
			error = "Choose the printer from the Rollcall Connector's list: press Find printers.";
			return;
		}
		busy = true;
		error = null;
		try {
			const c = await api.saveConnection(printer.id, {
				kind: form.kind,
				host: form.host.trim(),
				serial: form.kind === 'bambu' ? form.serial.trim() || null : null,
				username: form.kind === 'prusalink' ? form.username.trim() || null : null,
				secret: form.secret.trim() || null,
				enabled: form.enabled,
				// The way the printer is reached is said with every save. Directly
				// is said in so many words: for a printer whose connector was removed,
				// no connector alone is what it was left with, not a choice.
				connector_id: through ? form.way : null,
				direct: form.way === DIRECT
			});
			editing = false;
			onchange(c);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the connection.';
		} finally {
			busy = false;
		}
	}

	async function remove() {
		busy = true;
		error = null;
		try {
			await api.deleteConnection(printer.id);
			confirmRemove = false;
			editing = false;
			onchange(null);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not remove the connection.';
		} finally {
			busy = false;
		}
	}

	/** The start of a certificate's key, in fours, to compare with another by eye. */
	const shortKey = (hex: string) => hex.slice(0, 16).replace(/(.{4})(?=.)/g, '$1 ');
	/** What the printer says while it's refused for its certificate: the block below says it. */
	const CERTIFICATE_CHANGED = "The printer's certificate has changed";
	/**
	 * A Bambu Lab printer that showed another certificate than the trusted one.
	 * Not for a printer a hosted Rollcall doesn't follow: it connects to none
	 * itself, so it has nothing to trust there, and the server refuses it.
	 */
	const newCertificate = $derived(
		connection?.kind === 'bambu' && followed ? (connection.new_certificate ?? null) : null
	);
	/** Which printer's key a confirmation or a failure is about: neither outlives it. */
	interface Asked {
		printer: string;
		certificate: string;
	}
	const isShown = (a: Asked | null) =>
		!!a && a.printer === printer.id && a.certificate === newCertificate;
	/** The key the confirmation is open for: the one that was on the page when it was asked. */
	let asking = $state<Asked | null>(null);
	/**
	 * Trusting that key failed. `changed` is the server's 409: the printer has
	 * shown yet another key since, so there is nothing to press until it shows.
	 */
	let failed = $state<(Asked & { message: string; changed: boolean }) | null>(null);
	const failure = $derived(isShown(failed) ? failed : null);
	let headingEl = $state<HTMLHeadingElement>();
	let certificateEl = $state<HTMLDivElement>();
	let trustButton = $state<HTMLButtonElement>();
	let failedEl = $state<HTMLParagraphElement>();

	// Another key, or another printer, while the confirmation is open: it
	// closes, so the key that gets trusted is one that was looked at.
	$effect(() => {
		const shown = isShown(asking);
		untrack(() => {
			if (!asking || shown) return;
			const within = certificateEl?.contains(document.activeElement);
			asking = null;
			if (within) void tick().then(() => trustButton?.focus());
		});
	});

	function askToTrust() {
		if (!newCertificate) return;
		failed = null;
		asking = { printer: printer.id, certificate: newCertificate };
	}

	async function cancelTrust() {
		asking = null;
		await tick();
		trustButton?.focus();
	}

	async function trustCertificate() {
		const asked = asking;
		if (!asked) return;
		busy = true;
		failed = null;
		try {
			const c = await api.trustCertificate(asked.printer, asked.certificate);
			asking = null;
			// The page may show another printer by now: it reads this one's again by itself.
			if (printer.id !== asked.printer) return;
			onchange(c);
			// The block goes with its buttons: focus goes to the section's heading.
			await tick();
			headingEl?.focus();
		} catch (err) {
			const changed = err instanceof ApiError && err.status === 409;
			const message = err instanceof ApiError ? err.message : 'Could not trust the certificate.';
			asking = null;
			failed = { ...asked, message, changed };
			// What is said takes the button's place after a 409; otherwise the button is back.
			await tick();
			(changed ? failedEl : trustButton)?.focus();
		} finally {
			busy = false;
		}
	}

	async function setSlot(slot: number, spoolId: string) {
		if (!connection) return;
		error = null;
		try {
			const slots = await api.setPrinterSlot(printer.id, slot, spoolId || null);
			onchange({ ...connection, slots });
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not change the slot.';
		}
	}

	const trays = $derived(connection ? slotTrays(connection) : []);
	/** More than one AMS: the slots are shown under their unit. */
	const multiUnit = $derived(new Set(trays.map((t) => t.unit).filter((u) => u != null)).size > 1);

	/** An AMS unit's name and what the printer says about the air in it. */
	function unitOf(unit: number): { label: string; air: string } {
		const a = connection?.live.ams?.find((x) => x.unit === unit);
		return { label: a?.label ?? amsUnitLabel(unit), air: a ? amsAir(a) : '' };
	}

	function choices(t: Tray, current: string | undefined): Spool[] {
		const slot = {
			filament_type: t.filament_type,
			color_hex: t.color_hex,
			profile_filament_id: null
		} as unknown as PrintSlot;
		const list = spoolChoices(slot, spools);
		const cur = current ? spools.find((s) => s.id === current) : undefined;
		return sortByName(cur && !list.includes(cur) ? [cur, ...list] : list);
	}

	const status = $derived.by(() => {
		const l = connection?.live;
		if (!connection || !l) return null;
		if (!connection.enabled) return { dot: 'bg-slate-400', text: 'Turned off' };
		switch (l.state) {
			case 'online': {
				return { dot: 'bg-emerald-500', text: `Connected · ${activity(l).text}` };
			}
			case 'connecting':
				return { dot: 'bg-amber-400', text: 'Connecting…' };
			case 'offline':
				return { dot: 'bg-red-500', text: 'Not connected' };
			default:
				return { dot: 'bg-slate-400', text: 'Starting…' };
		}
	});
</script>

<div class="mb-1 flex items-center justify-between gap-2">
	<h2 bind:this={headingEl} tabindex="-1" class="font-semibold">Log prints from {printer.name}</h2>
	{#if connection && !editing}
		<button type="button" class="link-action" onclick={startEdit}>Edit</button>
	{/if}
</div>

<!-- The slots of a printer that isn't connected, loaded by hand. -->
{#snippet whatsLoaded()}
	<h3 class="mt-4 text-sm font-semibold">What's loaded</h3>
	<p class="text-xs text-slate-500 dark:text-slate-400">
		Filament only comes off a spool that's loaded in a printer. {handSlots.length === 1
			? 'Edit the printer to give it more filament slots, such as 4 for an AMS.'
			: 'Edit the printer to change how many filament slots it has.'}
	</p>
	<ul class="mt-1 divide-y divide-slate-100 dark:divide-line-soft">
		{#each handSlots as t (t.slot)}
			{@const current = loadedIn(t.slot)}
			<li class="flex flex-wrap items-center gap-3 py-2 text-sm">
				<span class="w-24 shrink-0">{t.label}</span>
				<SpoolPicker
					class="min-w-0 flex-1"
					label="Spool in {t.label}"
					spools={handChoices(current)}
					value={current}
					none="Nothing loaded"
					onpick={(id) => loadByHand(t.slot, id)}
				/>
			</li>
		{/each}
	</ul>
{/snippet}

{#snippet removeAndCancel()}
	{#if connection}
		{#if confirmRemove}
			<ConfirmInline
				message="Prints already logged stay."
				confirm="Remove connection"
				{busy}
				onconfirm={remove}
				oncancel={() => (confirmRemove = false)}
			/>
		{:else}
			<button
				type="button"
				class="mr-auto rounded-lg bg-red-700 px-4 py-2 text-sm font-semibold text-white hover:bg-red-800"
				onclick={() => (confirmRemove = true)}
			>
				Remove connection…
			</button>
		{/if}
	{/if}
	<button
		type="button"
		onclick={() => (editing = false)}
		class="btn-outline px-4 py-2 font-semibold"
	>
		Cancel
	</button>
{/snippet}

<!-- On a hosted Rollcall with no connector: how printers connect there, and where a connector is added. -->
{#snippet hostedWithoutConnector(tone: string)}
	<p class="text-sm {tone}">
		<span>{HOSTED_PRINTERS}</span>
		An admin adds a Rollcall Connector in
		<a href={resolve('/settings') + '#spoolman'} class="link-action">
			Settings › Apps and printers
		</a>.
	</p>
{/snippet}

<!-- One way to the printer, in the Connect through choice. -->
{#snippet wayChoice(way: string, label: string)}
	<label
		class="pill-tab cursor-pointer has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-accent-600 dark:has-focus-visible:outline-accent-400 {form.way ===
		way
			? 'pill-tab-on'
			: ''}"
	>
		<input
			type="radio"
			class="sr-only"
			name="{uid}-way"
			data-way
			checked={form.way === way}
			onchange={() => chooseWay(way)}
		/>
		{label}
	</label>
{/snippet}

{#if editing && noWay}
	<!-- A hosted Rollcall connects to no printer itself: without a connector
	     there is nothing to fill in, and a connection saved before can only
	     be removed. -->
	<div class="grid gap-3 py-2">
		{@render hostedWithoutConnector('text-slate-600 dark:text-slate-300')}
		<div class="flex flex-wrap items-center justify-end gap-2">
			{@render removeAndCancel()}
		</div>
	</div>
{:else if editing}
	<form bind:this={formEl} onsubmit={save} class="grid gap-3 py-2 sm:grid-cols-3">
		{#if choosesWay}
			<div class="sm:col-span-3">
				{#if lostConnector}
					<p class="mb-2 text-sm text-slate-600 dark:text-slate-300">
						The Rollcall Connector this printer connected through was removed.
						<strong id="{uid}-way-question" class="font-semibold">
							How should Rollcall reach this printer?
						</strong>
					</p>
				{/if}
				<span class="flex items-center gap-1">
					<span id="{uid}-way" class="field-label">Connect through</span>
					<Help id="conn.through" label="Connect through" />
				</span>
				<div
					class="mt-1 flex flex-wrap gap-2"
					role="radiogroup"
					aria-labelledby="{uid}-way"
					aria-describedby={lostConnector ? `${uid}-way-question` : undefined}
				>
					<!-- A hosted Rollcall connects to no printer itself. -->
					{#if !hosting.hosted}{@render wayChoice(DIRECT, 'Directly')}{/if}
					{#each connectorChoices as h (h.id)}
						{@render wayChoice(h.id, h.label)}
					{/each}
				</div>
				{#if through}
					<p id="{uid}-from-list" class="mt-2 text-xs text-slate-500 dark:text-slate-400">
						The Rollcall Connector connects to the printer on its own network, so the kind of
						printer and its address come from the Rollcall Connector’s list. Choose the printer with
						Find printers.
					</p>
				{/if}
			</div>
		{/if}
		<div class="sm:col-span-3"><FindPrinters onpick={useFound} /></div>
		<div
			class="flex flex-wrap gap-2 sm:col-span-3"
			role="radiogroup"
			aria-label="Kind of printer"
			aria-describedby={through ? `${uid}-from-list` : undefined}
		>
			{#each CONNECTION_KINDS as k (k.kind)}
				<label
					class="pill-tab has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-accent-600 dark:has-focus-visible:outline-accent-400 {form.kind ===
					k.kind
						? 'pill-tab-on'
						: ''} {through ? 'cursor-not-allowed opacity-60' : 'cursor-pointer'}"
				>
					<input
						type="radio"
						class="sr-only"
						bind:group={form.kind}
						value={k.kind}
						disabled={through}
					/>
					{k.label}
				</label>
			{/each}
		</div>
		{#if form.kind === 'bambu'}
			<p class="text-sm text-slate-600 sm:col-span-3 dark:text-slate-300">
				A Bambu Lab printer on your network. On the printer's screen, find its <strong>
					IP address
				</strong>
				and <strong>access code</strong> under the network (WLAN) settings, and its
				<strong>serial number</strong> under the device settings. The printer must be on the same
				network as {through ? 'the Rollcall Connector' : 'Rollcall'}.
			</p>
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-conn-bambu-host" class="field-label">IP address *</label>
					<Help id="conn.bambu.host" label="IP address" />
				</span>
				<input
					id="{uid}-conn-bambu-host"
					type="text"
					bind:value={form.host}
					placeholder={through ? FROM_LIST : '192.168.1.50'}
					readonly={through}
					class="field w-full mt-1 read-only:cursor-default"
					required
				/>
			</div>
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-conn-bambu-serial" class="field-label">Serial number *</label>
					<Help id="conn.bambu.serial" label="Serial number" />
				</span>
				<input
					id="{uid}-conn-bambu-serial"
					type="text"
					bind:value={form.serial}
					placeholder="01P00A123456789"
					class="field w-full mt-1"
					required
				/>
			</div>
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-conn-bambu-code" class="field-label">
						Access code {keepsSecret ? '' : '*'}
					</label>
					<Help id="conn.bambu.code" label="Access code" />
				</span>
				<input
					id="{uid}-conn-bambu-code"
					type="password"
					data-secret
					aria-describedby={forgetsSecret ? `${uid}-secret-again` : undefined}
					{...secretField}
					bind:value={form.secret}
					placeholder={keepsSecret ? 'Saved; leave empty to keep it' : '12345678'}
					class="field w-full mt-1"
					required={!keepsSecret}
				/>
			</div>
		{:else if form.kind === 'prusalink'}
			<p class="text-sm text-slate-600 sm:col-span-3 dark:text-slate-300">
				A Prusa printer with PrusaLink on: MK4, MK3.9, CORE One, XL or MINI, or an MK3 with a
				Raspberry Pi. On the printer, find its <strong>IP address</strong> and the PrusaLink
				<strong>user name and password</strong> under Settings › Network › PrusaLink. For an older PrusaLink
				that uses an API key, leave the user name empty and enter the key as the password.
			</p>
			<label>
				<span class="field-label">IP address *</span>
				<input
					type="text"
					bind:value={form.host}
					placeholder={through ? FROM_LIST : '192.168.1.70'}
					readonly={through}
					class="field w-full mt-1 read-only:cursor-default"
					required
				/>
			</label>
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-conn-prusa-user" class="field-label">User name</label>
					<Help id="conn.prusa.user" label="User name" />
				</span>
				<input
					id="{uid}-conn-prusa-user"
					type="text"
					{...notSignIn}
					bind:value={form.username}
					placeholder="maker"
					class="field w-full mt-1"
				/>
			</div>
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-conn-prusa-password" class="field-label">
						Password {keepsSecret ? '' : '*'}
					</label>
					<Help id="conn.prusa.password" label="Password" />
				</span>
				<input
					id="{uid}-conn-prusa-password"
					type="password"
					data-secret
					aria-describedby={forgetsSecret ? `${uid}-secret-again` : undefined}
					{...secretField}
					bind:value={form.secret}
					placeholder={keepsSecret ? 'Saved; leave empty to keep it' : ''}
					class="field w-full mt-1"
					required={!keepsSecret}
				/>
			</div>
		{:else if form.kind === 'octoprint'}
			<p class="text-sm text-slate-600 sm:col-span-3 dark:text-slate-300">
				Any printer run by OctoPrint. Use the address you open OctoPrint at; add the port if it
				isn't 80, like <code>192.168.1.80:5000</code>. In OctoPrint, open
				<strong>Settings › Application Keys</strong>, make a key for Rollcall and paste it here.
				Rollcall works out the grams from OctoPrint's own analysis of the file and the spool you
				pick for each tool below; a print it can't work out waits for its grams on the Prints page.
			</p>
			<div class="sm:col-span-2">
				<span class="flex items-center gap-1">
					<label for="{uid}-conn-octoprint-address" class="field-label">Address *</label>
					<Help id="conn.octoprint.address" label="Address" />
				</span>
				<input
					id="{uid}-conn-octoprint-address"
					type="text"
					bind:value={form.host}
					placeholder={through ? FROM_LIST : 'octopi.local or 192.168.1.80:5000'}
					readonly={through}
					class="field w-full mt-1 read-only:cursor-default"
					required
				/>
			</div>
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-conn-octoprint-key" class="field-label">
						API key {keepsSecret ? '' : '*'}
					</label>
					<Help id="conn.octoprint.key" label="API key" />
				</span>
				<input
					id="{uid}-conn-octoprint-key"
					type="password"
					data-secret
					aria-describedby={forgetsSecret ? `${uid}-secret-again` : undefined}
					{...secretField}
					bind:value={form.secret}
					placeholder={keepsSecret ? 'Saved; leave empty to keep it' : ''}
					class="field w-full mt-1"
					required={!keepsSecret}
				/>
			</div>
		{:else}
			<p class="text-sm text-slate-600 sm:col-span-3 dark:text-slate-300">
				A Klipper printer running Moonraker, as with Mainsail or Fluidd. Use the address you open
				Mainsail or Fluidd at. Moonraker's own port, 7125, is used unless you add another, like
				<code>voron.local:80</code>. If Moonraker asks for an <strong>API key</strong>, copy it from
				the Mainsail or Fluidd settings; leave it empty if Rollcall's address is in
				<code>trusted_clients</code>. A Snapmaker U1 connects the same way, at its own address.
			</p>
			<div class="sm:col-span-2">
				<span class="flex items-center gap-1">
					<label for="{uid}-conn-klipper-address" class="field-label">Address *</label>
					<Help id="conn.klipper.address" label="Address" />
				</span>
				<input
					id="{uid}-conn-klipper-address"
					type="text"
					bind:value={form.host}
					placeholder={through ? FROM_LIST : '192.168.1.60 or voron.local'}
					readonly={through}
					class="field w-full mt-1 read-only:cursor-default"
					required
				/>
			</div>
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-conn-klipper-key" class="field-label">API key</label>
					<Help id="conn.klipper.key" label="API key" />
				</span>
				<input
					id="{uid}-conn-klipper-key"
					type="password"
					data-secret
					aria-describedby={forgetsSecret ? `${uid}-secret-again` : undefined}
					{...secretField}
					bind:value={form.secret}
					placeholder={keepsSecret ? 'Saved; leave empty to keep it' : 'Optional'}
					class="field w-full mt-1"
				/>
			</div>
		{/if}
		{#if forgetsSecret}
			<p id="{uid}-secret-again" class="text-xs text-slate-500 sm:col-span-3 dark:text-slate-400">
				Moving between a Rollcall Connector and Directly forgets the saved one, because the same
				address can be another device on the other network.
				<!-- Moonraker's API key is optional. -->
				{form.kind === 'moonraker' ? 'Enter it again if the printer needs one.' : 'Enter it again.'}
			</p>
		{/if}
		<span class="flex items-center gap-1 sm:col-span-3">
			<label class="flex items-center gap-2 text-sm">
				<input type="checkbox" bind:checked={form.enabled} class="size-4 accent-accent-600" />
				Connected: log each print by itself
			</label>
			<Help id="conn.enabled" label="Connected" />
		</span>
		<div class="flex flex-wrap items-center justify-end gap-2 sm:col-span-3">
			{@render removeAndCancel()}
			<button type="submit" disabled={busy} class="btn-primary">
				{connection ? 'Save' : 'Connect'}
			</button>
		</div>
	</form>
{:else if !connection && hosting.hosted && connectors === null}
	<!-- Whether there is a connector to connect through isn't known yet. -->
	{@render whatsLoaded()}
{:else if !connection && noWay}
	<div class="mb-2">{@render hostedWithoutConnector('text-slate-500 dark:text-slate-400')}</div>
	{@render whatsLoaded()}
{:else if !connection}
	<p class="mb-2 text-sm text-slate-500 dark:text-slate-400">
		Connect a Bambu Lab, Klipper, Prusa or OctoPrint printer and Rollcall follows it {hosting.hosted
			? 'through a Rollcall Connector on your network'
			: 'over your network'}: each print it finishes, or stops partway, is logged from the spools in
		its slots. Bambu Lab printers mostly don't share a print's grams, so set up the slicer script
		for them too.
	</p>
	<button type="button" class="link-action" onclick={startEdit}>+ Connect this printer</button>
	{@render whatsLoaded()}
{:else}
	{#if status}
		<p class="flex items-center gap-2 text-sm" role="status">
			<span class="size-2.5 shrink-0 rounded-full {status.dot}" aria-hidden="true"></span>
			{status.text}
			<span class="text-xs text-slate-500 dark:text-slate-400">
				· {connection.host}{connection.connector ? ` · through ${connection.connector.name}` : ''}
			</span>
		</p>
	{/if}
	{#if lostConnector}
		<p class="mt-1 text-sm text-amber-700 dark:text-amber-400">
			The Rollcall Connector this printer connected through was removed. Edit the connection to
			choose how Rollcall reaches the printer.
		</p>
	{/if}
	{#if connection.live.message && !(newCertificate && connection.live.message.startsWith(CERTIFICATE_CHANGED))}
		<p class="mt-1 text-sm text-amber-700 dark:text-amber-400">{connection.live.message}</p>
	{/if}
	{#if newCertificate}
		<div
			bind:this={certificateEl}
			class="mt-2 flex items-start gap-2 rounded-lg px-3 py-2 text-sm {NOTICE_TINT}"
			role="group"
			aria-labelledby="{uid}-certificate"
		>
			<NoticeIcon kind="warning" class="mt-px" />
			<div class="min-w-0 flex-1">
				<div class="flex items-start gap-1">
					<!-- Only what is said is the alert: the buttons are outside it, so
					     pressing one doesn't have it all read out again. -->
					<div class="min-w-0 flex-1" role="alert">
						<h3 id="{uid}-certificate" class="font-semibold">{CERTIFICATE_CHANGED}</h3>
						<p class="mt-1">
							If you reset the printer or replaced its mainboard, trust the new certificate. For
							another printer in its place, enter that printer's serial number and access code
							instead. If nothing changed, something on your network may be pretending to be the
							printer.
						</p>
						<dl class="mt-2 flex flex-wrap gap-x-6 gap-y-1">
							{#if connection.certificate}
								<div>
									<dt class="text-xs">Trusted key</dt>
									<dd class="font-mono whitespace-nowrap">{shortKey(connection.certificate)}</dd>
								</div>
							{/if}
							<div>
								<dt class="text-xs">New key</dt>
								<dd class="font-mono whitespace-nowrap">{shortKey(newCertificate)}</dd>
							</div>
						</dl>
					</div>
					<Help id="conn.certificate" label="Certificate" />
				</div>
				<div class="mt-2 flex flex-wrap items-center gap-x-3 gap-y-2">
					{#if failure?.changed}
						<p bind:this={failedEl} tabindex="-1" class="font-medium" role="alert">
							{failure.message}
						</p>
					{:else}
						{#if asking}
							<ConfirmInline
								message="Only trust it if you reset this printer or replaced its mainboard."
								confirm="Yes, trust it"
								cancel="Cancel"
								{busy}
								onconfirm={trustCertificate}
								oncancel={cancelTrust}
							/>
						{:else}
							<button
								bind:this={trustButton}
								type="button"
								class="btn-outline px-3 py-1.5 font-semibold"
								onclick={askToTrust}
							>
								Trust the new certificate
							</button>
						{/if}
						{#if failure}
							<p class="font-medium" role="alert">{failure.message}</p>
						{/if}
					{/if}
				</div>
			</div>
		</div>
	{:else if connection.kind === 'bambu' && connection.certificate && followed}
		<p class="mt-1 flex items-center gap-1 text-xs text-slate-500 dark:text-slate-400">
			<span>
				Certificate key:
				<span class="font-mono">{shortKey(connection.certificate)}…</span>
			</span>
			<Help id="conn.certificate" label="Certificate key" />
		</p>
	{/if}
	{#if connection.live.state === 'online'}
		{#each connection.live.faults ?? [] as fault (fault.code)}
			<Notice kind="warning" class="mt-2 text-sm">{fault.text}</Notice>
		{/each}
	{/if}
	<h3 class="mt-4 mb-1 text-sm font-semibold">Spools in the printer</h3>
	<p class="mb-2 text-xs text-slate-500 dark:text-slate-400">
		Pick the spool in each slot, so a print comes off the right one. A slot without a spool falls
		back to the slicer preset, or waits under Needs a spool on the prints page.
	</p>
	{#if trays.length === 0}
		<!-- A hosted Rollcall doesn't connect to it without a connector: the message above says so. -->
		{#if followed}
			<p class="text-sm text-slate-500 dark:text-slate-400">
				{connection.live.state === 'online'
					? "The printer hasn't reported any filament."
					: connection.kind !== 'bambu'
						? 'The tools show once the printer is connected.'
						: 'The slots show once the printer is connected.'}
			</p>
		{/if}
	{:else}
		<ul class="divide-y divide-slate-100 dark:divide-line-soft">
			{#each trays as t, i (t.slot)}
				{@const current = connection.slots.find((s) => s.slot === t.slot)?.spool_id}
				{@const unit = t.unit != null && trays[i - 1]?.unit !== t.unit ? unitOf(t.unit) : null}
				<!-- A unit of one slot, like an AMS HT, is named by its slot: no
				     heading above it, and its air goes in the slot's row. -->
				{@const alone = t.unit != null && trays.filter((x) => x.unit === t.unit).length === 1}
				{#if unit && !alone && (multiUnit || unit.air)}
					<li class="flex flex-wrap items-baseline gap-x-2 pt-3 pb-1 text-xs">
						<span class="font-semibold tracking-wide text-slate-700 uppercase dark:text-slate-200">
							{unit.label}
						</span>
						{#if unit.air}
							<span class="text-slate-600 dark:text-slate-300">{unit.air}</span>
						{/if}
					</li>
				{/if}
				<li class="flex flex-wrap items-center gap-3 py-2 text-sm">
					<span class="flex min-w-16 items-center gap-1.5 text-xs font-semibold">
						<ColorSwatch hex={t.color_hex} size="sm" />
						{t.filament_type ?? '—'}
					</span>
					<span class="w-32 shrink-0">
						{t.label}
						{#if t.name}<span class="block text-xs text-slate-500 dark:text-slate-400">
								{t.name}
							</span>{/if}
						{#if alone && t.unit != null && unitOf(t.unit).air}
							<span class="block text-xs text-slate-500 dark:text-slate-400">
								{unitOf(t.unit).air}
							</span>
						{/if}
						{#if t.remain_pct != null}
							<span
								class="block text-xs text-slate-500 dark:text-slate-400"
								title="What the AMS says is left on this spool. Rollcall's own weight for the spool is the one that counts."
							>
								AMS: {t.remain_pct}% left
							</span>
						{/if}
						{#if t.tag}
							<span
								class="block text-xs text-slate-500 dark:text-slate-400"
								title="This spool has an RFID tag. Pick its spool once, and Rollcall puts it in the right slot by itself after that."
							>
								<MenuIcon name="tag" class="mr-0.5 inline size-3 align-[-1px]" />{current &&
								spools.find((s) => s.id === current)?.printer_tag === t.tag
									? 'Matched by RFID'
									: 'RFID: pick once'}
							</span>
						{/if}
					</span>
					<SpoolPicker
						class="min-w-0 flex-1"
						label="Spool in {t.label}"
						spools={choices(t, current)}
						value={current}
						none="No spool picked"
						onpick={(id) => setSlot(t.slot, id ?? '')}
					/>
					{#if current && !printer.hardened_nozzle && spools.find((s) => s.id === current)?.is_abrasive}
						<Notice kind="warning" class="basis-full text-xs">
							This filament is abrasive and wears out a brass nozzle. Use a hardened nozzle, and
							tick Hardened nozzle when you edit {printer.name}.
						</Notice>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
