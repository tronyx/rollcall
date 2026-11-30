<script lang="ts">
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		ConnectionKind,
		PrintSlot,
		Printer,
		PrinterConnection,
		Spool,
		Tray
	} from '#lib/api/types.ts';
	import { spoolChoices, spoolLabel } from '#lib/util/prints.ts';
	import { contrastText } from '#lib/util/format.ts';

	let {
		printer,
		connection,
		spools,
		onchange
	}: {
		printer: Printer;
		connection: PrinterConnection | null;
		spools: Spool[];
		/** After the connection or a slot changed. */
		onchange: (c: PrinterConnection | null) => void;
	} = $props();

	let editing = $state(false);
	let form = $state({
		kind: 'bambu' as ConnectionKind,
		host: '',
		serial: '',
		username: '',
		secret: '',
		enabled: true
	});
	const KINDS: { kind: ConnectionKind; label: string }[] = [
		{ kind: 'bambu', label: 'Bambu Lab' },
		{ kind: 'moonraker', label: 'Klipper (Moonraker)' },
		{ kind: 'prusalink', label: 'Prusa (PrusaLink)' }
	];
	/** A secret saved for the kind of printer picked now. */
	const keepsSecret = $derived(!!connection?.has_secret && connection.kind === form.kind);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let confirmRemove = $state(false);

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
				enabled: form.enabled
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

	/** The printer's slots: the ones it reports, and any with a spool it doesn't report now. */
	const trays = $derived.by((): Tray[] => {
		if (!connection) return [];
		const out = [...connection.live.trays];
		for (const s of connection.slots) {
			if (!out.some((t) => t.slot === s.slot)) {
				out.push({
					slot: s.slot,
					label:
						connection.kind !== 'bambu'
							? `Tool T${s.slot}`
							: s.slot < 128
								? `AMS ${Math.floor(s.slot / 4) + 1} slot ${(s.slot % 4) + 1}`
								: s.slot < 254
									? `AMS HT ${s.slot - 127}`
									: 'External spool',
					filament_type: null,
					color_hex: null,
					name: null
				});
			}
		}
		return out.sort((a, b) => a.slot - b.slot);
	});

	function choices(t: Tray, current: string | undefined): Spool[] {
		const slot = {
			filament_type: t.filament_type,
			color_hex: t.color_hex,
			profile_filament_id: null
		} as unknown as PrintSlot;
		const list = spoolChoices(slot, spools);
		const cur = current ? spools.find((s) => s.id === current) : undefined;
		return cur && !list.includes(cur) ? [cur, ...list] : list;
	}

	const status = $derived.by(() => {
		const l = connection?.live;
		if (!connection || !l) return null;
		if (!connection.enabled) return { dot: 'bg-slate-400', text: 'Turned off' };
		switch (l.state) {
			case 'online': {
				// Bambu says RUNNING and PAUSE, Klipper printing and paused.
				const s = l.print_state?.toUpperCase();
				const paused = s === 'PAUSE' || s === 'PAUSED';
				const doing =
					s && (paused || ['PREPARE', 'RUNNING', 'PRINTING'].includes(s)) && l.job
						? `${paused ? 'Paused on' : 'Printing'} ${l.job}${l.progress != null ? `, ${l.progress}%` : ''}`
						: 'Idle';
				return { dot: 'bg-emerald-500', text: `Connected · ${doing}` };
			}
			case 'connecting':
				return { dot: 'bg-amber-400', text: 'Connecting…' };
			case 'offline':
				return { dot: 'bg-red-500', text: 'Not connected' };
			default:
				return { dot: 'bg-slate-400', text: 'Starting…' };
		}
	});

	const input =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const link = 'text-sm font-semibold text-orange-700 dark:text-orange-400';
</script>

<div class="mb-1 flex items-center justify-between gap-2">
	<h2 class="font-semibold">🔌 Log prints from {printer.name}</h2>
	{#if connection && !editing}
		<button type="button" class={link} onclick={startEdit}>Edit</button>
	{/if}
</div>

{#if editing}
	<form onsubmit={save} class="grid gap-3 py-2 sm:grid-cols-3">
		<div class="flex flex-wrap gap-2 sm:col-span-3" role="radiogroup" aria-label="Kind of printer">
			{#each KINDS as k (k.kind)}
				<label
					class="cursor-pointer rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 {form.kind ===
					k.kind
						? 'bg-orange-700 text-white ring-orange-700'
						: 'ring-slate-300 dark:ring-slate-700'}"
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
			<label>
				<span class={label}>IP address *</span>
				<input
					type="text"
					bind:value={form.host}
					placeholder="192.168.1.50"
					class="{input} mt-1"
					required
				/>
			</label>
			<label>
				<span class={label}>Serial number *</span>
				<input
					type="text"
					bind:value={form.serial}
					placeholder="01P00A123456789"
					class="{input} mt-1"
					required
				/>
			</label>
			<label>
				<span class={label}>Access code {keepsSecret ? '' : '*'}</span>
				<input
					type="password"
					autocomplete="off"
					bind:value={form.secret}
					placeholder={keepsSecret ? 'Saved; leave empty to keep it' : '12345678'}
					class="{input} mt-1"
					required={!keepsSecret}
				/>
			</label>
		{:else if form.kind === 'prusalink'}
			<p class="text-sm text-slate-600 sm:col-span-3 dark:text-slate-300">
				A Prusa printer with PrusaLink on: MK4, MK3.9, CORE One, XL or MINI, or an MK3 with a
				Raspberry Pi. On the printer, find its <strong>IP address</strong> and the PrusaLink
				<strong>user name and password</strong> under Settings › Network › PrusaLink. For an older PrusaLink
				that uses an API key, leave the user name empty and enter the key as the password.
			</p>
			<label>
				<span class={label}>IP address *</span>
				<input
					type="text"
					bind:value={form.host}
					placeholder="192.168.1.70"
					class="{input} mt-1"
					required
				/>
			</label>
			<label>
				<span class={label}>User name</span>
				<input
					type="text"
					autocomplete="off"
					bind:value={form.username}
					placeholder="maker"
					class="{input} mt-1"
				/>
			</label>
			<label>
				<span class={label}>Password {keepsSecret ? '' : '*'}</span>
				<input
					type="password"
					autocomplete="off"
					bind:value={form.secret}
					placeholder={keepsSecret ? 'Saved; leave empty to keep it' : ''}
					class="{input} mt-1"
					required={!keepsSecret}
				/>
			</label>
		{:else}
			<p class="text-sm text-slate-600 sm:col-span-3 dark:text-slate-300">
				A Klipper printer running Moonraker, as with Mainsail or Fluidd. Use the address you open
				Mainsail or Fluidd at. Moonraker's own port, 7125, is used unless you add another, like
				<code>voron.local:80</code>. If Moonraker asks for an <strong>API key</strong>, copy it from
				the Mainsail or Fluidd settings; leave it empty if Rollcall's address is in
				<code>trusted_clients</code>.
			</p>
			<label class="sm:col-span-2">
				<span class={label}>Address *</span>
				<input
					type="text"
					bind:value={form.host}
					placeholder="192.168.1.60 or voron.local"
					class="{input} mt-1"
					required
				/>
			</label>
			<label>
				<span class={label}>API key</span>
				<input
					type="password"
					autocomplete="off"
					bind:value={form.secret}
					placeholder={keepsSecret ? 'Saved; leave empty to keep it' : 'Optional'}
					class="{input} mt-1"
				/>
			</label>
		{/if}
		<label class="flex items-center gap-2 text-sm sm:col-span-3">
			<input type="checkbox" bind:checked={form.enabled} class="size-4 accent-orange-600" />
			Connected: log each print by itself
		</label>
		<div class="flex flex-wrap items-center justify-end gap-2 sm:col-span-3">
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
						class="mr-auto text-sm text-slate-500 dark:text-slate-400 hover:text-red-600"
						onclick={() => (confirmRemove = true)}
					>
						Remove…
					</button>
				{/if}
			{/if}
			<button
				type="button"
				onclick={() => (editing = false)}
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
			>
				Cancel
			</button>
			<button
				type="submit"
				disabled={busy}
				class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
			>
				{connection ? 'Save' : 'Connect'}
			</button>
		</div>
	</form>
{:else if !connection}
	<p class="mb-2 text-sm text-slate-500 dark:text-slate-400">
		Connect a Bambu Lab, Klipper or Prusa printer and Rollcall follows it over your network: each
		print it finishes, or stops partway, comes off the right spool by itself, with no slicer script.
	</p>
	<button type="button" class={link} onclick={startEdit}>+ Connect this printer</button>
{:else}
	{#if status}
		<p class="flex items-center gap-2 text-sm" role="status">
			<span class="size-2.5 shrink-0 rounded-full {status.dot}" aria-hidden="true"></span>
			{status.text}
			<span class="text-xs text-slate-500 dark:text-slate-400">· {connection.host}</span>
		</p>
	{/if}
	{#if connection.live.message}
		<p class="mt-1 text-sm text-amber-700 dark:text-amber-400">{connection.live.message}</p>
	{/if}
	<h3 class="mt-4 mb-1 text-sm font-semibold">Spools in the printer</h3>
	<p class="mb-2 text-xs text-slate-500 dark:text-slate-400">
		Pick the spool in each slot, so a print comes off the right one. A slot without a spool falls
		back to the slicer preset, or waits under Needs a spool on the prints page.
	</p>
	{#if trays.length === 0}
		<p class="text-sm text-slate-500 dark:text-slate-400">
			{connection.live.state === 'online'
				? "The printer hasn't reported any filament."
				: connection.kind !== 'bambu'
					? 'The tools show once the printer is connected.'
					: 'The slots show once the printer is connected.'}
		</p>
	{:else}
		<ul class="divide-y divide-slate-100 dark:divide-slate-800">
			{#each trays as t (t.slot)}
				{@const current = connection.slots.find((s) => s.slot === t.slot)?.spool_id}
				<li class="flex flex-wrap items-center gap-3 py-2 text-sm">
					<span
						class="flex h-7 min-w-14 items-center justify-center rounded-md px-1.5 text-xs font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
						style:background-color={t.color_hex ?? 'transparent'}
						style:color={t.color_hex ? contrastText(t.color_hex) : undefined}
					>
						{t.filament_type ?? '—'}
					</span>
					<span class="w-32 shrink-0">
						{t.label}
						{#if t.name}<span class="block text-xs text-slate-500 dark:text-slate-400">
								{t.name}
							</span>{/if}
					</span>
					<select
						class="{input} min-w-0 flex-1"
						aria-label="Spool in {t.label}"
						value={current ?? ''}
						onchange={(e) => setSlot(t.slot, (e.currentTarget as HTMLSelectElement).value)}
					>
						<option value="">No spool picked</option>
						{#each choices(t, current) as s (s.id)}
							<option value={s.id}>{spoolLabel(s)}{s.is_abrasive ? ' (abrasive)' : ''}</option>
						{/each}
					</select>
					{#if current && !printer.hardened_nozzle && spools.find((s) => s.id === current)?.is_abrasive}
						<p
							class="basis-full rounded-lg bg-amber-50 px-3 py-1.5 text-xs text-amber-900 ring-1 ring-amber-200 dark:bg-amber-950 dark:text-amber-100 dark:ring-amber-900"
							role="alert"
						>
							⚠️ This filament is abrasive and wears out a brass nozzle. Use a hardened nozzle, and
							tick Hardened nozzle when you edit {printer.name}.
						</p>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
