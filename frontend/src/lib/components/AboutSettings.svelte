<script lang="ts">
	import { showChangelog } from '#lib/state/whatsNew.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { About, UpdateStatus } from '#lib/api/types.ts';
	import { session } from '#lib/state/session.svelte.ts';
	import { dateTime, dayOf } from '#lib/util/format.ts';
	import { howToUpdate, installName } from '#lib/util/howInstalled.ts';
	import { onMount } from 'svelte';

	let about = $state<About | null>(null);
	let updates = $state<UpdateStatus | null>(null);
	let failed = $state<string | null>(null);
	let checking = $state(false);

	const admin = $derived(!!session.user?.is_admin);
	const preview = $derived(about?.channel === 'preview');

	onMount(() => {
		api
			.about()
			.then((a) => (about = a))
			.catch(
				(e) => (failed = e instanceof ApiError ? e.message : 'Rollcall could not be reached.')
			);
		if (session.user?.is_admin) {
			// Shows what is known at once, then looks again on its own. The
			// server asks GitHub at most once a minute, however often About opens.
			api
				.updateStatus()
				.then((u) => (updates ??= u))
				.catch(() => {});
			checkNow(true);
		}
	});

	/** Looks for a newer Rollcall. On opening (`quiet`), a failed look keeps what was known. */
	async function checkNow(quiet = false) {
		checking = true;
		try {
			updates = await api.checkForUpdates();
		} catch (e) {
			if (!quiet) failed = e instanceof ApiError ? e.message : 'The check could not be started.';
		} finally {
			checking = false;
		}
	}

	// What the newest build or release means for this one, in a line.
	const verdict = $derived.by(() => {
		if (checking) return { kind: 'info' as const, text: 'Checking for updates…' };
		if (!updates) return null;
		if (!updates.checking)
			return { kind: 'info' as const, text: 'Update checks are off (UPDATE_CHECK=false).' };
		if (updates.error) return { kind: 'warning' as const, text: updates.error };
		if (!updates.checked_at) return { kind: 'info' as const, text: 'Not checked yet.' };
		if (updates.newer) {
			const n = updates.newer.changes;
			return {
				kind: 'info' as const,
				text: `A newer ${preview ? 'preview' : 'release'} is out with ${n} ${n === 1 ? 'change' : 'changes'}. ${howToUpdate(about?.details?.install)}`
			};
		}
		if (updates.release_newer && updates.latest_release) {
			return {
				kind: 'info' as const,
				text: `Rollcall ${updates.latest_release.version} is out. ${howToUpdate(about?.details?.install)}`
			};
		}
		return { kind: 'success' as const, text: 'This is the newest build.' };
	});

	function uptime(since: string | null): string {
		if (!since) return '';
		const s = Math.max(0, Math.floor((Date.now() - new Date(since).getTime()) / 1000));
		const d = Math.floor(s / 86400);
		const h = Math.floor((s % 86400) / 3600);
		const m = Math.floor((s % 3600) / 60);
		if (d) return `${d} d ${h} h`;
		if (h) return `${h} h ${m} min`;
		return `${m} min`;
	}

	const frontend = __FRONTEND_SOFTWARE__;
	const term = 'text-slate-600 dark:text-slate-300';
	const value = 'min-w-0 break-words font-medium';
</script>

<h2 class="mb-1 font-semibold">About Rollcall</h2>
<p class="mb-4 text-sm text-slate-600 dark:text-slate-300">
	Which Rollcall this is, where it came from and what it is built with.
</p>

{#if failed}
	<Notice kind="error">{failed}</Notice>
{/if}

{#if about}
	<dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
		<dt class={term}>Version</dt>
		<dd class={value}>{about.version}</dd>

		<dt class={term}>Build</dt>
		<dd class={value}>
			{#if about.commit && about.commit_url}
				<a
					href={about.commit_url}
					target="_blank"
					rel="noopener noreferrer"
					class="link-action font-mono"
				>
					{about.commit}
				</a>
			{:else}
				Built by hand
			{/if}
		</dd>

		<dt class={term}>Channel</dt>
		<dd class={value}>
			{#if about.channel === 'release'}
				Releases (from main)
			{:else if about.channel === 'preview'}
				Previews (from develop)
			{:else}
				None
			{/if}
		</dd>

		{#if about.image_tags.length}
			<dt class={term}>Docker tags</dt>
			<dd class={value}>
				{#each about.image_tags as tag, i (tag)}
					{#if i},
					{/if}<code>:{tag}</code>
				{/each}
			</dd>
		{/if}
	</dl>

	{#if admin}
		<section class="mt-6" aria-labelledby="about-updates">
			<h3 id="about-updates" class="mb-2 text-sm font-semibold">Updates</h3>
			{#if verdict}
				<Notice kind={verdict.kind}>{verdict.text}</Notice>
			{/if}
			<dl class="mt-3 grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
				<dt class={term}>Newest release</dt>
				<dd class={value}>
					{#if updates?.latest_release}
						<a
							href={updates.latest_release.url}
							target="_blank"
							rel="noopener noreferrer"
							class="link-action"
						>
							{updates.latest_release.version}
						</a>{updates.latest_release.published_at
							? ` (${dayOf(updates.latest_release.published_at)})`
							: ''}
					{:else}
						Not known yet
					{/if}
				</dd>
				{#if updates?.newer}
					<dt class={term}>Newer build</dt>
					<dd class={value}>
						<a
							href={updates.newer.url}
							target="_blank"
							rel="noopener noreferrer"
							class="link-action"
						>
							{updates.newer.commit}
						</a>
					</dd>
				{/if}
				<dt class={term}>Last checked</dt>
				<dd class={value}>{updates?.checked_at ? dateTime(updates.checked_at) : 'Never'}</dd>
			</dl>
			<button
				type="button"
				class="btn-outline mt-3"
				onclick={() => checkNow()}
				disabled={checking || !updates?.checking}
			>
				{checking ? 'Checking…' : 'Check for updates'}
			</button>
		</section>
	{/if}

	<section class="mt-6" aria-labelledby="about-links">
		<h3 id="about-links" class="mb-2 text-sm font-semibold">Links</h3>
		<ul class="flex flex-wrap gap-x-5 gap-y-1 text-sm">
			<li>
				<a
					href="https://rollcallapp.dev"
					target="_blank"
					rel="noopener noreferrer"
					class="link-action"
				>
					Website
				</a>
			</li>
			<li>
				<a
					href={about.repository_url}
					target="_blank"
					rel="noopener noreferrer"
					class="link-action"
				>
					GitHub repository
				</a>
			</li>
			<li>
				<button type="button" onclick={showChangelog} class="link-action">Changelog</button>
			</li>
			<li>
				<a href={about.docs_url} target="_blank" rel="noopener noreferrer" class="link-action">
					Documentation
				</a>
			</li>
			<li>
				<a
					href="{about.repository_url}/issues"
					target="_blank"
					rel="noopener noreferrer"
					class="link-action"
				>
					Report a problem
				</a>
			</li>
		</ul>
		<p class="mt-2 text-sm text-slate-600 dark:text-slate-300">License: {about.license}</p>
	</section>

	<section class="mt-6" aria-labelledby="about-support">
		<h3 id="about-support" class="mb-2 text-sm font-semibold">Support Rollcall</h3>
		<p class="mb-2 text-sm text-slate-600 dark:text-slate-300">
			Rollcall is free. If it's useful to you and you'd like to give something back:
		</p>
		<ul class="flex flex-wrap gap-x-5 gap-y-1 text-sm">
			<li>
				<a
					href="https://github.com/sponsors/tronyx"
					target="_blank"
					rel="noopener noreferrer"
					class="link-action"
				>
					GitHub Sponsors
				</a>
			</li>
			<li>
				<a
					href="https://ko-fi.com/tronyx"
					target="_blank"
					rel="noopener noreferrer"
					class="link-action"
				>
					Ko-fi
				</a>
			</li>
		</ul>
	</section>

	{#if about.details}
		{@const d = about.details}
		<section class="mt-6" aria-labelledby="about-server">
			<h3 id="about-server" class="mb-2 text-sm font-semibold">Server</h3>
			<dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
				<dt class={term}>Installed</dt>
				<dd class={value}>{installName(d.install)}</dd>
				<dt class={term}>Platform</dt>
				<dd class={value}>{d.platform}</dd>
				<dt class={term}>Database</dt>
				<dd class={value}>{d.database}{d.database_version ? ` ${d.database_version}` : ''}</dd>
				{#if d.started_at}
					<dt class={term}>Running for</dt>
					<dd class={value} title={dateTime(d.started_at)}>{uptime(d.started_at)}</dd>
				{/if}
			</dl>
		</section>
	{/if}

	<section class="mt-6" aria-labelledby="about-software">
		<h3 id="about-software" class="mb-2 text-sm font-semibold">Built with</h3>
		<dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
			{#each [...(about.details?.software ?? []), ...frontend] as c (c.name)}
				<dt class={term}>{c.name}</dt>
				<dd class="{value} font-mono">{c.version}</dd>
			{/each}
		</dl>
	</section>
{:else if !failed}
	<p class="text-sm text-slate-600 dark:text-slate-300">Loading…</p>
{/if}
