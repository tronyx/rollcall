<script lang="ts">
	import {
		api,
		errorText,
		kindLabel,
		KINDS,
		type Entry,
		type Kind,
		type NewEntry,
		type Suggestion
	} from '../api.ts';
	import Message from './Message.svelte';

	let {
		list,
		suggestions,
		local = false,
		onchange
	}: {
		list: Entry[];
		suggestions: Suggestion[];
		/** The connector is an app on this computer, behind Windows Firewall. */
		local?: boolean;
		onchange: () => unknown;
	} = $props();
	const uid = $props.id();

	/** The port each kind usually answers on; Bambu Lab's are fixed. */
	const PORTS: Record<Kind, number | null> = {
		bambu: null,
		moonraker: 7125,
		octoprint: 80,
		prusalink: 80
	};

	/** What the action under way is on: an entry's or a suggestion's id. */
	let busy = $state<string | null>(null);
	let listError = $state<string | null>(null);

	let kind = $state<Kind>('bambu');
	let host = $state('');
	let port = $state<number | null>(null);
	let name = $state('');
	let adding = $state(false);
	let addError = $state<string | null>(null);
	let added = $state<string | null>(null);

	let range = $state('');
	let scanning = $state(false);
	let scanError = $state<string | null>(null);
	let scanned = $state<string | null>(null);

	const title = (e: { kind: Kind; name?: string | null }) => e.name || kindLabel(e.kind);
	const listed = (id: string | null) => (id ? list.find((e) => e.id === id) : undefined);
	/** The port a suggestion uses and its kind's usual one, when they differ. */
	const oddPort = (s: Suggestion) => {
		const usual = PORTS[s.found.kind];
		const port = s.ports.length === 1 ? s.ports[0] : null;
		return usual !== null && port !== null && port !== usual ? { port, usual } : null;
	};

	async function act(id: string, run: () => Promise<unknown>) {
		busy = id;
		listError = null;
		try {
			await run();
			onchange();
		} catch (e) {
			listError = errorText(e);
		} finally {
			busy = null;
		}
	}

	function chooseKind() {
		port = PORTS[kind];
	}

	async function add(e: SubmitEvent) {
		e.preventDefault();
		adding = true;
		addError = null;
		added = null;
		try {
			const body: NewEntry = { kind, host: host.trim() };
			if (kind !== 'bambu' && port !== null) body.port = port;
			if (name.trim()) body.name = name.trim();
			const entry = await api.add(body);
			added = `Added ${title(entry)}.`;
			host = '';
			name = '';
			onchange();
		} catch (err) {
			addError = errorText(err);
		} finally {
			adding = false;
		}
	}

	async function scan(e: SubmitEvent) {
		e.preventDefault();
		scanning = true;
		scanError = null;
		scanned = null;
		try {
			const { found } = await api.scan(range.trim());
			scanned =
				found === 0
					? 'No printers answered.'
					: found === 1
						? 'Found 1 printer.'
						: `Found ${found} printers.`;
			onchange();
		} catch (err) {
			scanError = errorText(err);
		} finally {
			scanning = false;
		}
	}
</script>

<section class="card space-y-6">
	<div>
		<h2 class="font-semibold">Printers</h2>
		<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
			Rollcall can reach only the printers on this list, and only through the ports each one needs.
		</p>
	</div>

	{#if listError}<Message kind="error">{listError}</Message>{/if}

	{#if list.length}
		<ul class="divide-y divide-line-soft text-sm">
			{#each list as entry (entry.id)}
				<li class="flex items-start justify-between gap-3 py-2">
					<div class="min-w-0">
						<p class="font-medium">{title(entry)}</p>
						<p class="text-slate-600 dark:text-slate-400">
							<span class="font-mono">{entry.host}</span>
							<span>· {kindLabel(entry.kind)}</span>
							{#if entry.model}<span>· {entry.model}</span>{/if}
						</p>
						<p class="text-xs text-slate-500 dark:text-slate-400">
							{entry.ports.length === 1 ? 'Port' : 'Ports'}
							{entry.ports.join(', ')}
						</p>
					</div>
					<button
						type="button"
						class="btn-outline shrink-0"
						aria-label="Remove {title(entry)}"
						disabled={busy !== null}
						onclick={() => act(entry.id, () => api.remove(entry.id))}
					>
						Remove
					</button>
				</li>
			{/each}
		</ul>
	{:else}
		<p class="text-sm text-slate-600 dark:text-slate-400">
			No printers yet. Add one from what the Rollcall Connector found, by its address, or scan your
			network.
		</p>
	{/if}

	{#if suggestions.length}
		<div>
			<h3 class="text-sm font-semibold">Found on your network</h3>
			<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
				Nothing found is added until you approve it.
			</p>
			<ul class="mt-2 divide-y divide-line-soft text-sm">
				{#each suggestions as s (s.id)}
					{@const moves = listed(s.moves)}
					<li class="flex items-start justify-between gap-3 py-2">
						{#if moves}
							<div class="min-w-0">
								<p class="font-medium">
									A device using the name {title(moves)} answered at {s.found.host}.
								</p>
								<p class="text-xs text-slate-500 dark:text-slate-400">
									Rollcall reaches it at {moves.host} until you move it. After the move, choose the printer
									again in Rollcall.
								</p>
								{#if moves.kind !== 'bambu'}
									<p class="text-xs text-amber-700 dark:text-amber-400">
										Move it only if this is that printer: Rollcall will send it the printer's API
										key.
									</p>
								{/if}
							</div>
							<button
								type="button"
								class="btn-outline shrink-0"
								aria-label="Move {title(moves)} to the device at {s.found.host}"
								disabled={busy !== null}
								onclick={() => act(s.id, () => api.move(moves.id, s.id))}
							>
								Move here
							</button>
						{:else}
							<div class="min-w-0">
								<p class="font-medium">{title(s.found)}</p>
								<p class="text-slate-600 dark:text-slate-400">
									<span class="font-mono">{s.found.host}</span>
									<span>· {kindLabel(s.found.kind)}</span>
									{#if s.found.model}<span>· {s.found.model}</span>{/if}
								</p>
								{#if s.via !== 'scan'}
									{@const odd = oddPort(s)}
									{#if s.sender}
										<p class="text-xs text-amber-700 dark:text-amber-400">
											Announced by <span class="font-mono">{s.sender}</span>, not by the address
											above. Check the address is your printer's before you add it.
										</p>
									{:else if s.via === 'mdns'}
										<p class="text-xs text-amber-700 dark:text-amber-400">
											Any device on your network can send this announcement. Check the address is
											your printer's before you add it.
										</p>
									{/if}
									{#if odd}
										<p class="text-xs text-amber-700 dark:text-amber-400">
											It uses port {odd.port}. {kindLabel(s.found.kind)} usually uses port {odd.usual}.
										</p>
									{/if}
								{/if}
							</div>
							<button
								type="button"
								class="btn-outline shrink-0"
								aria-label="Add {title(s.found)}"
								disabled={busy !== null}
								onclick={() => act(s.id, () => api.add({ suggestion: s.id }))}
							>
								Add
							</button>
						{/if}
					</li>
				{/each}
			</ul>
		</div>
	{:else if local && !list.length}
		<p class="text-sm text-slate-600 dark:text-slate-400">
			No printers found yet. Windows Firewall can keep this app from hearing them. You can scan a
			range or add a printer by its address below.
		</p>
	{/if}

	<form onsubmit={add} class="space-y-3">
		<h3 class="text-sm font-semibold">Add by address</h3>
		<div class="grid gap-3 sm:grid-cols-2">
			<div>
				<label for="{uid}-kind" class="field-label">Kind</label>
				<select id="{uid}-kind" bind:value={kind} onchange={chooseKind} class="field mt-1 w-full">
					{#each KINDS as k (k.kind)}
						<option value={k.kind}>{k.label}</option>
					{/each}
				</select>
			</div>
			<div>
				<label for="{uid}-host" class="field-label">Address</label>
				<input
					id="{uid}-host"
					type="text"
					bind:value={host}
					required
					spellcheck="false"
					placeholder="192.168.1.20"
					class="field mt-1 w-full font-mono"
				/>
			</div>
			{#if kind !== 'bambu'}
				<div>
					<label for="{uid}-port" class="field-label">Port</label>
					<input
						id="{uid}-port"
						type="number"
						bind:value={port}
						required
						min="1"
						max="65535"
						class="field mt-1 w-full"
					/>
				</div>
			{/if}
			<div>
				<label for="{uid}-name" class="field-label">Printer name</label>
				<input
					id="{uid}-name"
					type="text"
					bind:value={name}
					maxlength="64"
					placeholder="Optional"
					class="field mt-1 w-full"
				/>
			</div>
		</div>
		<p class="text-xs text-slate-500 dark:text-slate-400">
			Only addresses on your local network. A Bambu Lab printer uses ports 8883 and 990.
		</p>
		{#if addError}<Message kind="error">{addError}</Message>{/if}
		{#if added}<Message kind="success">{added}</Message>{/if}
		<button type="submit" disabled={adding} class="btn-outline">Add printer</button>
	</form>

	<form onsubmit={scan} class="space-y-3">
		<h3 class="text-sm font-semibold">Scan a range</h3>
		<div>
			<label for="{uid}-range" class="field-label">Range</label>
			<input
				id="{uid}-range"
				type="text"
				bind:value={range}
				aria-describedby="{uid}-range-help"
				required
				spellcheck="false"
				placeholder="192.168.1.0/24"
				class="field mt-1 w-full font-mono"
			/>
			<p id="{uid}-range-help" class="mt-1 text-xs text-slate-500 dark:text-slate-400">
				Such as 192.168.1.0/24, 192.168.1.20-192.168.1.40 or one address. At most 256 addresses.
				What answers like a printer is listed above for you to approve.
			</p>
		</div>
		{#if scanError}<Message kind="error">{scanError}</Message>{/if}
		{#if scanned}<Message kind="success">{scanned}</Message>{/if}
		<button type="submit" disabled={scanning} class="btn-outline">
			{scanning ? 'Scanning' : 'Scan'}
		</button>
	</form>
</section>
