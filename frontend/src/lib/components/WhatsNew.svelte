<script lang="ts">
	// What's new: after an update, the changelog entries this browser hasn't
	// shown yet; from Settings › About Rollcall, the whole changelog. What was
	// shown is kept in this browser (localStorage, or for the session when that
	// is full), so each browser shows the same entries once. The first time,
	// nothing opens: everything there is counted as seen, so nobody is shown
	// the whole history. It waits for a dialog that is already open to close.
	import Modal from '#lib/components/Modal.svelte';
	import ChangelogInline from '#lib/components/ChangelogInline.svelte';
	import { SEEN_KEY, whatsNew } from '#lib/state/whatsNew.svelte.ts';
	import {
		entryIds,
		loadChangelog,
		onlyUnseen,
		parseChangelog,
		type Version
	} from '#lib/util/changelog.ts';
	import { onDestroy, onMount } from 'svelte';

	let { load = loadChangelog }: { load?: () => Promise<string> } = $props();

	// Enough for years of changes; the oldest go first past it.
	const KEEP = 5000;

	let all = $state<Version[] | null>(null);
	let unseen = $state<Version[]>([]);
	let failed = $state(false);
	let loading: Promise<void> | null = null;
	let waiting: MutationObserver | null = null;

	function ensureLoaded(): Promise<void> {
		failed = false;
		loading ??= load()
			.then((markdown) => {
				all = parseChangelog(markdown);
			})
			.catch(() => {
				// Offline, say: nothing to show, and the next try loads again.
				failed = true;
				loading = null;
			});
		return loading;
	}

	function idsIn(raw: string | null): string[] | null {
		try {
			const ids: unknown = raw === null ? null : JSON.parse(raw);
			return Array.isArray(ids) ? ids.filter((id) => typeof id === 'string') : null;
		} catch {
			return null; // Not ours any more: start again, as the first time.
		}
	}

	/** Everything seen here, oldest first, or null the first time. Throws when refused. */
	function readSeen(): string[] | null {
		const kept = idsIn(localStorage.getItem(SEEN_KEY));
		let session: string[] | null = null;
		try {
			session = idsIn(sessionStorage.getItem(SEEN_KEY));
		} catch {
			// Refused too: what this tab saw still counts.
		}
		if (!kept && !session && whatsNew.seenHere.length === 0) return null;
		return [...new Set([...(kept ?? []), ...(session ?? []), ...whatsNew.seenHere])];
	}

	/** Adds to what was seen, so another build's or an older entry still counts. */
	function save(ids: string[]) {
		let before: string[];
		try {
			before = readSeen() ?? [];
		} catch {
			before = whatsNew.seenHere;
		}
		const merged = [...new Set([...before, ...ids])].slice(-KEEP);
		whatsNew.seenHere = merged;
		const value = JSON.stringify(merged);
		try {
			localStorage.setItem(SEEN_KEY, value);
		} catch {
			try {
				// Full, say: kept for this session instead.
				sessionStorage.setItem(SEEN_KEY, value);
			} catch {
				// Kept by this tab only (seenHere).
			}
		}
	}

	const busy = () => document.querySelector('dialog[open]') !== null;

	function show() {
		if (unseen.length === 0 || whatsNew.open) return;
		whatsNew.mode = 'new';
		whatsNew.open = true;
	}

	function decide() {
		if (!all) return;
		let seen: string[] | null;
		try {
			seen = readSeen();
		} catch {
			return; // Storage refused: it would open every time.
		}
		if (!seen) {
			save(entryIds(all));
			return;
		}
		unseen = onlyUnseen(all, new Set(seen));
		if (unseen.length === 0) return;
		if (!busy()) return show();
		// Another dialog is open: open once it closes.
		waiting = new MutationObserver(() => {
			if (busy()) return;
			waiting?.disconnect();
			waiting = null;
			show();
		});
		waiting.observe(document.body, {
			subtree: true,
			childList: true,
			attributes: true,
			attributeFilter: ['open']
		});
	}

	onDestroy(() => waiting?.disconnect());

	onMount(() => {
		ensureLoaded()
			.then(decide)
			.finally(() => (whatsNew.loaded = true));
	});

	// The whole changelog asked for before it had loaded.
	$effect(() => {
		if (whatsNew.open && !all) ensureLoaded();
	});

	function closed() {
		if (whatsNew.mode === 'new' && all) {
			save(entryIds(all));
			unseen = [];
		}
	}

	const showing = $derived(whatsNew.mode === 'new' ? unseen : all);
	// A develop build has unreleased changes; a release's Unreleased is empty.
	const githubUrl = $derived(
		`https://github.com/tronyx/rollcall/blob/${all?.[0]?.title === 'Unreleased' && all[0].groups.length > 0 ? 'develop' : 'main'}/CHANGELOG.md`
	);
</script>

<Modal
	bind:open={whatsNew.open}
	title={whatsNew.mode === 'new' ? "What's new" : 'Changelog'}
	width="3xl"
	onclose={closed}
>
	{#if showing}
		<div class="space-y-6">
			{#each showing as version, v (v)}
				<section>
					<h3 class="text-base font-semibold">{version.title}</h3>
					{#if whatsNew.mode === 'all'}
						{#each version.intro as line, i (i)}
							<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
								<ChangelogInline parts={line} />
							</p>
						{/each}
					{/if}
					{#each version.groups as group, g (g)}
						{#if group.title}
							<h4 class="mt-3 text-sm font-semibold text-slate-600 dark:text-slate-400">
								{group.title}
							</h4>
						{/if}
						<ul class="mt-1 list-disc space-y-2 pl-5 text-sm">
							{#each group.entries as entry, i (i)}
								<li class={entry.bullet ? undefined : '-ml-5 list-none'}>
									<ChangelogInline parts={entry.lines[0]} />
									{#if entry.lines.length > 1}
										<ul class="mt-1 list-[circle] space-y-1 pl-5">
											{#each entry.lines.slice(1) as line, j (j)}
												<li><ChangelogInline parts={line} /></li>
											{/each}
										</ul>
									{/if}
								</li>
							{/each}
						</ul>
					{/each}
				</section>
			{/each}
		</div>
	{:else if failed}
		<p class="text-sm text-slate-600 dark:text-slate-400">Couldn't load the changelog.</p>
		<button type="button" class="btn-outline mt-3" onclick={() => ensureLoaded()}>
			Try again
		</button>
	{:else}
		<p class="text-sm text-slate-600 dark:text-slate-400">Loading the changelog…</p>
	{/if}
	<div class="mt-6 flex items-center justify-between gap-3">
		<a href={githubUrl} target="_blank" rel="noopener noreferrer" class="link-action text-sm">
			on GitHub
		</a>
		<button type="button" class="btn-primary" onclick={() => (whatsNew.open = false)}>
			{whatsNew.mode === 'new' ? 'Got it' : 'Close'}
		</button>
	</div>
</Modal>
