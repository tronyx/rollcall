<script lang="ts">
	// What's new: after an update, the changelog entries this browser hasn't
	// shown yet; from Settings › About Rollcall, the whole changelog. What was
	// shown is kept in this browser (localStorage), so each browser shows the
	// same entries once. The first time, nothing opens: everything there is
	// counted as seen, so nobody is shown the whole history.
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
	import { onMount } from 'svelte';

	let { load = loadChangelog }: { load?: () => Promise<string> } = $props();

	const CHANGELOG_URL = 'https://github.com/tronyx/rollcall/blob/main/CHANGELOG.md';

	let all = $state<Version[] | null>(null);
	let unseen = $state<Version[]>([]);
	let loading: Promise<void> | null = null;

	function ensureLoaded(): Promise<void> {
		loading ??= load()
			.then((markdown) => {
				all = parseChangelog(markdown);
			})
			.catch(() => {
				// Offline, say: nothing to show, and the next try loads again.
				loading = null;
			});
		return loading;
	}

	function save(ids: string[]) {
		try {
			localStorage.setItem(SEEN_KEY, JSON.stringify(ids));
		} catch {
			// Private windows may refuse; it just shows again next visit.
		}
	}

	function decide() {
		if (!all) return;
		let raw: string | null;
		try {
			raw = localStorage.getItem(SEEN_KEY);
		} catch {
			return;
		}
		let seen: Set<string> | null = null;
		try {
			const ids: unknown = raw === null ? null : JSON.parse(raw);
			if (Array.isArray(ids)) seen = new Set(ids.filter((id) => typeof id === 'string'));
		} catch {
			// Not ours any more: start again, as the first time.
		}
		if (!seen) {
			save(entryIds(all));
			return;
		}
		unseen = onlyUnseen(all, seen);
		if (unseen.length > 0 && !whatsNew.open) {
			whatsNew.mode = 'new';
			whatsNew.open = true;
		}
	}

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
								<li>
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
	{:else}
		<p class="text-sm text-slate-600 dark:text-slate-400">Loading the changelog…</p>
	{/if}
	<div class="mt-6 flex items-center justify-between gap-3">
		<a href={CHANGELOG_URL} target="_blank" rel="noopener noreferrer" class="link-action text-sm">
			on GitHub
		</a>
		<button type="button" class="btn-primary" onclick={() => (whatsNew.open = false)}>
			{whatsNew.mode === 'new' ? 'Got it' : 'Close'}
		</button>
	</div>
</Modal>
