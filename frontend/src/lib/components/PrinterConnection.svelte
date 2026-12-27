<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import { tick, untrack } from 'svelte';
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

	let editing = $state(false);
	let form = $state({
		kind: 'bambu' as ConnectionKind,
		host: '',
		serial: '',
		username: '',
		secret: '',
		enabled: true
	});
	let formEl = $state<HTMLFormElement>();
	/** Fills the form from a printer found on the network; its secret is still yours to type. */
	async function useFound(p: FoundPrinter) {
		form.kind = p.kind;
		form.host = p.host;
		// A code already typed was for another printer: it isn't sent to this one.
		form.secret = '';
		if (p.kind === 'bambu') form.serial = p.serial ?? '';
		await tick();
		formEl?.querySelector<HTMLInputElement>('[data-secret]')?.focus();
	}
	/**
	 * A secret saved for the kind of printer picked now, at the address it was
	 * saved for. The server keeps it only then: it isn't sent to a new address.
	 */
	const keepsSecret = $derived(
		!!connection?.has_secret &&
			connection.kind === form.kind &&
			connection.host.trim().toLowerCase() === form.host.trim().toLowerCase()
	);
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
			username: connection?.username ?? 'maker',
			secret: '',
			enabled: connection?.enabled ?? true
		};
		editing = true;
		error = null;
		opened = $state.snapshot(form);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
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
				// The way the printer is reached is said with every save, and
				// there is nothing here to choose it by yet: it stays as it is.
				helper_id: connection?.helper?.id ?? null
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
	 * Not on a hosted Rollcall: it connects to no printer, so it has nothing
	 * to trust, and the server refuses it.
	 */
	const newCertificate = $derived(
		connection?.kind === 'bambu' && !hosting.hosted ? (connection.new_certificate ?? null) : null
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

{#if editing && hosting.hosted}
	<!-- A hosted Rollcall connects to no printer itself: there is nothing to
	     fill in, and a connection saved before can only be removed. -->
	<div class="grid gap-3 py-2">
		<p class="text-sm text-slate-600 dark:text-slate-300">{HOSTED_PRINTERS}</p>
		<div class="flex flex-wrap items-center justify-end gap-2">
			{@render removeAndCancel()}
		</div>
	</div>
{:else if editing}
	<form bind:this={formEl} onsubmit={save} class="grid gap-3 py-2 sm:grid-cols-3">
		<div class="sm:col-span-3"><FindPrinters onpick={useFound} /></div>
		<div class="flex flex-wrap gap-2 sm:col-span-3" role="radiogroup" aria-label="Kind of printer">
			{#each CONNECTION_KINDS as k (k.kind)}
				<label
					class="pill-tab cursor-pointer has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-accent-600 dark:has-focus-visible:outline-accent-400 {form.kind ===
					k.kind
						? 'pill-tab-on'
						: ''}"
				>
					<input type="radio" class="sr-only" bind:group={form.kind} value={k.kind} />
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
				<strong>serial number</strong> under the device settings. The printer must be on the same network
				as Rollcall.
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
					placeholder="192.168.1.50"
					class="field w-full mt-1"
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
					autocomplete="off"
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
					placeholder="192.168.1.70"
					class="field w-full mt-1"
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
					autocomplete="off"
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
					autocomplete="off"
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
					placeholder="octopi.local or 192.168.1.80:5000"
					class="field w-full mt-1"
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
					autocomplete="off"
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
					placeholder="192.168.1.60 or voron.local"
					class="field w-full mt-1"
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
					autocomplete="off"
					bind:value={form.secret}
					placeholder={keepsSecret ? 'Saved; leave empty to keep it' : 'Optional'}
					class="field w-full mt-1"
				/>
			</div>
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
{:else if !connection && hosting.hosted}
	<p class="mb-2 text-sm text-slate-500 dark:text-slate-400">{HOSTED_PRINTERS}</p>
	{@render whatsLoaded()}
{:else if !connection}
	<p class="mb-2 text-sm text-slate-500 dark:text-slate-400">
		Connect a Bambu Lab, Klipper, Prusa or OctoPrint printer and Rollcall follows it over your
		network: each print it finishes, or stops partway, is logged from the spools in its slots. Bambu
		Lab printers mostly don't share a print's grams, so set up the slicer script for them too.
	</p>
	<button type="button" class="link-action" onclick={startEdit}>+ Connect this printer</button>
	{@render whatsLoaded()}
{:else}
	{#if status}
		<p class="flex items-center gap-2 text-sm" role="status">
			<span class="size-2.5 shrink-0 rounded-full {status.dot}" aria-hidden="true"></span>
			{status.text}
			<span class="text-xs text-slate-500 dark:text-slate-400">· {connection.host}</span>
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
	{:else if connection.kind === 'bambu' && connection.certificate && !hosting.hosted}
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
		<!-- A hosted Rollcall doesn't connect to it: the message above says so. -->
		{#if !hosting.hosted}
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
