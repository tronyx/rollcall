<script lang="ts">
	// Looks for printers on the network, for the connection form: it lists
	// what answered, and after those what each connected connector has on its
	// list. The one you pick fills in the form. It saves nothing. A hosted
	// Rollcall looks nowhere itself: there the list is the connectors' alone,
	// and there is no range to scan.
	import { onDestroy, tick } from 'svelte';
	import { api, ApiError, isAborted } from '#lib/api/client.ts';
	import type { DiscoveryResult, FoundPrinter } from '#lib/api/types.ts';
	import { CONNECTION_KINDS } from '#lib/util/printerSlots.ts';
	import { hosting } from '#lib/state/hosting.svelte.ts';
	import Notice from './Notice.svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		onpick
	}: {
		/** The printer picked to fill the form with. */
		onpick: (p: FoundPrinter) => void;
	} = $props();

	/** The search that is running. */
	let busy = $state<'listen' | 'scan' | null>(null);
	/** What the last search found, and which search it was. */
	let result = $state<(DiscoveryResult & { by: 'listen' | 'scan' }) | null>(null);
	/** Why the search by the button didn't run. */
	let error = $state<string | null>(null);
	let scanning = $state(false);
	let range = $state('');
	/** Why the scan didn't run. */
	let rangeError = $state<string | null>(null);
	/** The server doesn't let this person look for printers: what it said, shown in place of the buttons. */
	let refused = $state<string | null>(null);
	let refusedEl = $state<HTMLParagraphElement>();

	const kindLabel = (p: FoundPrinter) =>
		CONNECTION_KINDS.find((k) => k.kind === p.kind)?.label ?? p.kind;

	// The search that is running is dropped when the form closes, so the server
	// stops looking and the next search doesn't find it still busy.
	let asking: AbortController | null = null;
	onDestroy(() => asking?.abort());

	async function search(by: 'listen' | 'scan') {
		if (busy) return;
		if (by === 'scan' && !range.trim()) {
			rangeError = 'Enter the addresses to scan, such as 192.168.1.0/24.';
			return;
		}
		busy = by;
		error = null;
		rangeError = null;
		const mine = new AbortController();
		asking = mine;
		try {
			const found =
				by === 'scan'
					? await api.scanForPrinters({ range: range.trim() }, mine.signal)
					: await api.findPrinters(mine.signal);
			result = { ...found, by };
		} catch (err) {
			// The form closed: there is nowhere left to say anything.
			if (isAborted(err)) return;
			if (err instanceof ApiError && err.status === 403) {
				// The buttons go, so focus moves to what is said in their place.
				// The client never leaves a refusal without words (`errorMessage`).
				refused = err.message;
				await tick();
				refusedEl?.focus();
				return;
			}
			const message = err instanceof ApiError ? err.message : 'Could not look for printers.';
			if (by === 'scan') rangeError = message;
			else error = message;
		} finally {
			if (asking === mine) asking = null;
			busy = null;
		}
	}

	/** Enter in the range field scans, and doesn't save the form around it. */
	function onRangeKey(e: KeyboardEvent) {
		if (e.key !== 'Enter') return;
		e.preventDefault();
		void search('scan');
	}
</script>

{#if refused !== null}
	<p bind:this={refusedEl} tabindex="-1" class="text-sm text-slate-600 dark:text-slate-300">
		{refused}
	</p>
{:else}
	<div class="grid gap-2">
		<div class="flex flex-wrap items-center gap-x-3 gap-y-2">
			<span class="flex items-center gap-1">
				<button
					type="button"
					class="btn-outline"
					disabled={busy !== null}
					onclick={() => search('listen')}
				>
					{busy === 'listen' ? 'Looking for printers…' : 'Find printers'}
				</button>
				<Help id="conn.find" label="Find printers" />
			</span>
			{#if !scanning && !hosting.hosted}
				<button type="button" class="link-action" onclick={() => (scanning = true)}>
					Scan an address range
				</button>
			{/if}
		</div>
		{#if error}
			<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>
		{/if}

		{#if scanning}
			<div>
				<span class="flex items-center gap-1">
					<label for="{uid}-range" class="field-label">Address range</label>
					<Help id="conn.find.range" label="Address range" />
				</span>
				<div class="mt-1 flex flex-wrap items-center gap-2">
					<input
						id="{uid}-range"
						type="text"
						autocapitalize="off"
						autocomplete="off"
						spellcheck="false"
						bind:value={range}
						onkeydown={onRangeKey}
						placeholder="192.168.1.0/24"
						aria-invalid={rangeError ? 'true' : undefined}
						aria-describedby={rangeError ? `${uid}-range-error` : undefined}
						class="field min-w-0 flex-1 sm:max-w-xs"
					/>
					<button
						type="button"
						class="btn-outline"
						disabled={busy !== null}
						onclick={() => search('scan')}
					>
						{busy === 'scan' ? 'Scanning…' : 'Scan'}
					</button>
				</div>
				{#if rangeError}
					<p
						id="{uid}-range-error"
						class="mt-1 text-sm text-red-600 dark:text-red-400"
						role="alert"
					>
						{rangeError}
					</p>
				{/if}
			</div>
		{/if}

		{#if result}
			{#each result.notes as note, i (i)}
				<Notice kind="warning">{note}</Notice>
			{/each}
			{#if result.printers.length === 0}
				<p class="text-sm text-slate-600 dark:text-slate-300" role="status">
					{#if result.by === 'scan'}
						No printers answered at those addresses. Check the range, and that the printers are on.
					{:else if hosting.hosted}
						No printers are on your Rollcall Connectors’ lists.
					{:else}
						No printers answered. If Rollcall runs in Docker on its default network, it can’t hear
						printers announce themselves: scan an address range instead, or run the container with
						host networking. A firewall on the machine Rollcall runs on that blocks UDP ports 2021
						and 5353 does the same. A printer that is off or on another network doesn’t answer
						either.
					{/if}
				</p>
			{:else}
				<ul
					class="divide-y divide-slate-100 rounded-xl ring-1 ring-line dark:divide-line-soft"
					aria-label="Printers found"
				>
					{#each result.printers as p, i (i)}
						<li class="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-3 py-2">
							<span class="min-w-0 text-sm">
								<span class="block font-medium [overflow-wrap:anywhere]">
									{p.name ?? p.model ?? p.host}
								</span>
								<span
									class="block text-xs [overflow-wrap:anywhere] text-slate-500 dark:text-slate-400"
								>
									{[
										kindLabel(p),
										p.name ? p.model : null,
										p.name || p.model ? p.host : null,
										p.connector ? `through ${p.connector.name}` : null
									]
										.filter(Boolean)
										.join(' · ')}
								</span>
							</span>
							{#if p.set_up}
								<span class="text-sm text-slate-500 dark:text-slate-400">Already added</span>
							{:else}
								<button type="button" class="btn-outline" onclick={() => onpick(p)}>
									Use this printer
								</button>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		{/if}
	</div>
{/if}
