<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { autofocus } from '#lib/actions/focus.ts';
	import { copyText } from '#lib/util/clipboard.ts';
	import { api, ApiError, BASE_PATH } from '#lib/api/client.ts';
	import type { Connector, PairingCode, User } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { codeClock, connectorAddress, onlyThisComputer } from '#lib/util/connectors.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { serverNow, syncServerClock, useServerClock } from '#lib/state/serverClock.ts';
	import { session, viewOnly } from '#lib/state/session.svelte.ts';
	import { onMount, tick } from 'svelte';
	import Help from './Help.svelte';

	const uid = $props.id();

	const REMOVE_QUESTION =
		'Remove this Rollcall Connector? Printers that connect through it are turned off until you choose another way to reach them.';

	// Adding, renaming and removing are an admin's. The list is for every
	// account that may connect a printer through a connector: the server says
	// which (403 for the others), and the card is left out for those.
	const admin = $derived(session.user?.is_admin ?? false);

	let connectors = $state<Connector[]>([]);
	/** The accounts slices can be logged under, for an admin; you first. */
	let accounts = $state<User[]>([]);
	/** `ok` once the list is here; `hidden` when this account may not use connectors. */
	let shown = $state<'loading' | 'ok' | 'hidden' | 'failed'>('loading');
	let name = $state('');
	/** The connector just added, with its pairing code: kept only on this page, until it's used or runs out. */
	let created = $state<(PairingCode & { name: string }) | null>(null);
	let notice = $state<string | null>(null);
	let copied = $state<string | null>(null);
	let renaming = $state<string | null>(null);
	let newName = $state('');
	let confirming = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let now = $state(serverNow());
	/**
	 * Whether the server's clock has been measured. The code runs out by
	 * that clock, so until it has, nothing here counts down or decides that
	 * the code ran out: a device whose own clock is ahead would throw the
	 * code away unseen.
	 */
	let synced = $state(false);
	let cardEl = $state<HTMLElement>();
	let headingEl = $state<HTMLElement>();
	let codeEl = $state<HTMLElement>();
	unsaved(() => !!name.trim(), 'the new Rollcall Connector');
	// The code is gone for good when the page is left.
	unsaved(() => !!created, 'the pairing code', "The pairing code won't be shown again.");

	// What the connector program is given to find this Rollcall: the page's own
	// address, with the base path Rollcall is served under.
	const address = connectorAddress(location.origin, BASE_PATH);
	const loopback = onlyThisComputer(location.hostname);

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	/** Seconds until the pairing code stops working, by the server's clock. */
	const left = $derived(
		created ? Math.ceil((Date.parse(created.expires_at) - now.getTime()) / 1000) : 0
	);
	/** Said once to a screen reader, which isn't told each second. */
	const soon = $derived(!!created && synced && left > 0 && left <= 60);

	/** The accounts to choose from. Without them the card works, but for that choice. */
	async function loadAccounts() {
		const users = await api.users().catch(() => null);
		if (!users) return;
		const me = session.user?.id;
		accounts = users
			// One chosen before it was made view-only still shows as chosen.
			.filter((u) => u.role !== 'viewer' || connectors.some((h) => h.slices_owner_id === u.id))
			.sort((a, b) => Number(b.id === me) - Number(a.id === me));
	}

	async function load() {
		connectors = await api.connectors();
		// Not waited for: the list is complete without it.
		if (admin && connectors.length) void loadAccounts();
		if (!created) return;
		const mine = connectors.find((h) => h.id === created?.id);
		if (mine?.paired) {
			// The connector traded its code for its key: the code is used up.
			notice = `${created.name} is paired.`;
			created = null;
		} else if (!mine) {
			// Removed somewhere else, or dropped by the server when its code ran out.
			notice = `The pairing code for ${created.name} no longer works. Add the Rollcall Connector again for a new one.`;
			created = null;
		}
	}

	/** Loads the list, and shows or leaves out the card by what the server says. */
	async function refresh() {
		try {
			await load();
			if (shown === 'failed') error = null;
			shown = 'ok';
		} catch (e) {
			if (e instanceof ApiError && e.status === 403) {
				// This account may not use connectors (any more).
				shown = 'hidden';
				created = null;
			} else if (shown !== 'ok') {
				shown = 'failed';
				error = message(e, 'Could not load the Rollcall Connectors.');
			}
		}
	}

	onMount(() => {
		// A view-only account never uses a connector: nothing to ask.
		if (viewOnly()) {
			shown = 'hidden';
			return;
		}
		void refresh();
		// A connector that paired, connected or was changed in another tab.
		const stop = onLiveChange(['connectors'], () => {
			if (shown === 'ok') void refresh();
		});
		// Who may use connectors follows settings that send this account no
		// update (an admin's switch for local network addresses): asked again
		// when the window is looked at again.
		const looked = () => {
			if (shown !== 'loading') void refresh();
		};
		window.addEventListener('focus', looked);
		return () => {
			stop();
			window.removeEventListener('focus', looked);
		};
	});

	// While a code is shown, count it down by the server's clock, which set
	// when it runs out. Keyed on the connector, so renaming it starts nothing again.
	const counting = $derived(created?.id ?? null);
	$effect(() => {
		if (!counting) return;
		const timer = setInterval(() => (now = serverNow()), 1000);
		const stop = useServerClock(() => {
			synced = true;
			now = serverNow();
		});
		return () => {
			clearInterval(timer);
			stop();
		};
	});

	// The code ran out: the server drops a connector that never paired.
	$effect(() => {
		if (!created || !synced || left > 0) return;
		notice = `The pairing code for ${created.name} ran out. Add the Rollcall Connector again for a new one.`;
		created = null;
		load().catch(() => {});
	});

	async function create(e: SubmitEvent) {
		e.preventDefault();
		const called = name.trim();
		if (!called) return;
		busy = true;
		error = null;
		try {
			// The server's clock is measured before the code is shown, so the
			// countdown starts right.
			const [code, measured] = await Promise.all([api.createConnector(called), syncServerClock()]);
			synced = measured;
			now = serverNow();
			created = { ...code, name: called };
			notice = null;
			copied = null;
			name = '';
			await tick();
			codeEl?.focus();
			await load().catch(() => {});
		} catch (err) {
			error = message(err, 'Could not add the Rollcall Connector.');
		} finally {
			busy = false;
		}
	}

	/** Puts focus back on a row's button once the page shows it again. */
	async function focusButton(what: 'rename' | 'remove', id: string) {
		await tick();
		[...(cardEl?.querySelectorAll<HTMLElement>(`[data-${what}]`) ?? [])]
			.find((b) => b.dataset[what] === id)
			?.focus();
	}

	function startRename(h: Connector) {
		renaming = h.id;
		newName = h.name;
		confirming = null;
	}

	function stopRename(id: string) {
		renaming = null;
		void focusButton('rename', id);
	}

	async function rename(e: SubmitEvent, id: string) {
		e.preventDefault();
		const called = newName.trim();
		if (!called) return;
		busy = true;
		error = null;
		try {
			const saved = await api.renameConnector(id, called);
			connectors = connectors.map((h) => (h.id === id ? saved : h));
			if (created?.id === id) created = { ...created, name: saved.name };
			stopRename(id);
		} catch (err) {
			error = message(err, 'Could not rename the Rollcall Connector.');
		} finally {
			busy = false;
		}
	}

	async function setSlicesOwner(h: Connector, select: HTMLSelectElement) {
		const owner = select.value || null;
		busy = true;
		error = null;
		try {
			const saved = await api.setSlicesOwner(h.id, owner);
			connectors = connectors.map((x) => (x.id === h.id ? saved : x));
		} catch (err) {
			select.value = h.slices_owner_id ?? '';
			error = message(err, 'Could not change whose slices it sends.');
		} finally {
			busy = false;
		}
	}

	async function remove(h: Connector) {
		busy = true;
		error = null;
		try {
			const { disabled } = await api.deleteConnector(h.id);
			connectors = connectors.filter((x) => x.id !== h.id);
			if (created?.id === h.id) created = null;
			confirming = null;
			const n = disabled.length;
			notice =
				`${h.name} is removed.` +
				(n
					? ` ${n === 1 ? '1 printer that connected through it is' : `${n} printers that connected through it are`} turned off. Choose another way to reach ${n === 1 ? 'it' : 'them'} under Printers › Connection.`
					: '');
			// The row went with its buttons: focus goes to the card's heading.
			await tick();
			headingEl?.focus();
		} catch (err) {
			error = message(err, 'Could not remove the Rollcall Connector.');
		} finally {
			busy = false;
		}
	}

	async function copy(what: string, text: string) {
		copied = (await copyText(text)) ? what : `${what}-failed`;
	}

	const code =
		'block min-w-0 flex-1 overflow-x-auto rounded bg-white px-2 py-1 text-xs whitespace-pre select-all dark:bg-slate-900';
	const pill = 'ml-1 rounded-full px-2 py-0.5 text-xs font-medium';
</script>

{#if shown === 'ok' || shown === 'failed'}
	<section class="card mt-4" bind:this={cardEl}>
		<h2 class="mb-1 font-semibold" tabindex="-1" bind:this={headingEl}>Rollcall Connectors</h2>
		<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
			A Rollcall Connector is a small program on your own network that connects out to Rollcall, so
			Rollcall can reach the printers there through it. Rollcall Connectors belong to this whole
			Rollcall, not to one account. <a
				class="link-action"
				href="https://docs.rollcallapp.dev/connector/"
				target="_blank"
				rel="noopener"
			>
				How to run a Rollcall Connector
			</a>. There is also
			<a
				class="link-action"
				href="https://docs.rollcallapp.dev/connector/#-on-windows"
				target="_blank"
				rel="noopener"
			>
				an app for Windows
			</a>.
		</p>

		<!-- Told to a screen reader once, in place of the clock that ticks. -->
		<p class="sr-only" role="status">{soon ? 'The pairing code runs out in 1 minute.' : ''}</p>

		{#if created}
			<div
				class="mb-4 space-y-2 rounded-lg p-3 text-sm {NOTICE_TINT}"
				tabindex="-1"
				bind:this={codeEl}
			>
				<div class="space-y-2" role="status">
					<p class="flex items-start gap-2">
						<NoticeIcon kind="success" class="mt-px" />
						<span>
							Enter these in the Rollcall Connector program for <strong>{created.name}</strong> now. The
							code won't be shown again.
						</span>
					</p>
					<p id="{uid}-address-label" class="text-xs font-semibold">Rollcall's address</p>
					<div class="flex gap-2" role="group" aria-labelledby="{uid}-address-label">
						<code class={code}>{address}</code>
						<button
							type="button"
							class="btn-outline shrink-0 self-start"
							onclick={() => copy('address', address)}
						>
							{copied === 'address'
								? 'Copied'
								: copied === 'address-failed'
									? 'Select it to copy'
									: 'Copy address'}
						</button>
					</div>
					{#if loopback}
						<p class="text-xs">
							This address only works on this computer. Use the address other devices on your
							network use for Rollcall.
						</p>
					{/if}
					<p id="{uid}-code-label" class="pt-1 text-xs font-semibold">Pairing code</p>
					<div class="flex gap-2" role="group" aria-labelledby="{uid}-code-label">
						<code class="{code} font-semibold tracking-wider">{created.code}</code>
						<button
							type="button"
							class="btn-outline shrink-0 self-start"
							onclick={() => copy('code', created?.code ?? '')}
						>
							{copied === 'code'
								? 'Copied'
								: copied === 'code-failed'
									? 'Select it to copy'
									: 'Copy code'}
						</button>
					</div>
				</div>
				<div class="flex flex-wrap items-center justify-between gap-2">
					<!-- It changes each second: a screen reader is told at a minute left, above. -->
					<p class="text-xs" aria-live="off">
						The code works once, for {synced ? `${codeClock(left)} more` : '10 minutes'}.
					</p>
					<button type="button" class="btn-outline" onclick={() => (created = null)}>Done</button>
				</div>
			</div>
		{:else if notice}
			<p class="mb-4 flex items-start gap-2 rounded-lg p-3 text-sm {NOTICE_TINT}" role="status">
				<NoticeIcon kind="info" class="mt-px" />
				<span>{notice}</span>
			</p>
		{/if}

		{#if connectors.length}
			<ul class="mb-4 divide-y divide-slate-200 text-sm dark:divide-line-soft">
				{#each connectors as h (h.id)}
					<li class="py-2">
						<div class="flex flex-wrap items-center justify-between gap-2">
							<div class="min-w-0">
								<div class="font-medium">
									<span>{h.name}</span>
									{#if !h.paired}
										<span
											class="{pill} bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-200"
										>
											Waiting for its pairing code
										</span>
									{:else if h.connected}
										<span
											class="{pill} bg-green-100 text-green-900 dark:bg-green-950 dark:text-green-200"
										>
											Connected
										</span>
									{:else}
										<span
											class="{pill} bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300"
										>
											Not connected
										</span>
									{/if}
								</div>
								{#if h.paired}
									<div class="text-xs text-slate-500 dark:text-slate-400">
										{[
											h.platform,
											h.version ? `Version ${h.version}` : null,
											h.last_seen_at ? `Last seen ${dateTime(h.last_seen_at)}` : 'Not seen yet'
										]
											.filter(Boolean)
											.join(' · ')}
									</div>
								{/if}
							</div>
							{#if admin && confirming === h.id}
								<ConfirmInline
									message={REMOVE_QUESTION}
									confirm="Remove"
									{busy}
									onconfirm={() => remove(h)}
									oncancel={() => {
										confirming = null;
										void focusButton('remove', h.id);
									}}
								/>
							{:else if admin && renaming !== h.id}
								<div class="flex gap-2">
									<button
										type="button"
										class="btn-outline"
										aria-label="Rename {h.name}"
										data-rename={h.id}
										onclick={() => startRename(h)}
									>
										Rename
									</button>
									<button
										type="button"
										class="btn-outline"
										aria-label="Remove {h.name}"
										data-remove={h.id}
										onclick={() => {
											confirming = h.id;
											renaming = null;
										}}
									>
										Remove
									</button>
								</div>
							{/if}
						</div>
						{#if admin && h.paired && accounts.length}
							<div class="mt-2 flex flex-wrap items-center gap-2">
								<span class="flex items-center gap-1">
									<label for="{uid}-slices-{h.id}" class="text-xs">Log its slices under</label>
									<Help id="connectors.slices" label="Log its slices under" />
								</span>
								<select
									id="{uid}-slices-{h.id}"
									class="field"
									value={h.slices_owner_id ?? ''}
									disabled={busy}
									onchange={(e) => setSlicesOwner(h, e.currentTarget)}
								>
									<option value="">Nobody</option>
									{#each accounts as u (u.id)}
										<option value={u.id}>
											{u.username}{u.id === session.user?.id
												? ' (you)'
												: u.role === 'viewer'
													? ' (view only)'
													: ''}
										</option>
									{/each}
								</select>
							</div>
						{/if}
						{#if admin && renaming === h.id}
							<form onsubmit={(e) => rename(e, h.id)} class="mt-2 flex flex-wrap gap-2">
								<input
									type="text"
									bind:value={newName}
									maxlength="200"
									aria-label="New name for {h.name}"
									class="field min-w-0 flex-1"
									use:autofocus
								/>
								<button type="submit" disabled={busy || !newName.trim()} class="btn-primary">
									Save
								</button>
								<button type="button" class="btn-outline" onclick={() => stopRename(h.id)}>
									Cancel
								</button>
							</form>
						{/if}
					</li>
				{/each}
			</ul>
		{:else if shown === 'ok'}
			<p class="mb-4 text-sm text-slate-500 dark:text-slate-400">No Rollcall Connectors yet.</p>
		{/if}

		{#if shown === 'ok'}
			{#if admin}
				<form onsubmit={create} class="space-y-2">
					<div>
						<span class="flex items-center gap-1">
							<label for="{uid}-connector-name" class="field-label">Name</label>
							<Help id="connectors.name" label="Name" />
						</span>
						<input
							id="{uid}-connector-name"
							type="text"
							bind:value={name}
							maxlength="200"
							placeholder="Garage"
							class="field mt-1 w-full"
						/>
					</div>
					<p class="text-xs text-slate-500 dark:text-slate-400">
						Rollcall makes a pairing code to enter in the Rollcall Connector program, with this
						Rollcall's address. The code works once, for 10 minutes. Remove a Rollcall Connector and
						it can't connect any more.
					</p>
					<button type="submit" disabled={busy || !name.trim()} class="btn-primary">
						Add a Rollcall Connector
					</button>
				</form>
			{:else}
				<p class="text-sm text-slate-600 dark:text-slate-300">
					Only an admin can add, rename or remove a Rollcall Connector.
				</p>
			{/if}
		{/if}

		{#if error}<p class="mt-3 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
		{#if shown === 'failed'}
			<button type="button" class="btn-outline mt-2" onclick={() => void refresh()}>
				Try again
			</button>
		{/if}
	</section>
{/if}
