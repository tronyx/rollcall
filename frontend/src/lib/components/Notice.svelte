<script lang="ts">
	import type { Snippet } from 'svelte';
	import NoticeIcon, { NOTICE_TINT, type NoticeKind } from './NoticeIcon.svelte';

	let {
		kind = 'info',
		href,
		onclick,
		pressed,
		class: extra = '',
		children
	}: {
		/** Which icon it gets: info, success, warning or error. */
		kind?: NoticeKind;
		/** Makes the whole notice a link. */
		href?: string;
		/** Makes the whole notice a button. */
		onclick?: () => void;
		/** For a button that toggles something. */
		pressed?: boolean;
		class?: string;
		children: Snippet;
	} = $props();

	const base = `flex items-start gap-2 rounded-lg px-3 py-2 text-left text-sm ${NOTICE_TINT}`;
	const active = 'w-full font-medium hover:bg-orange-100 dark:hover:bg-orange-900';
</script>

{#snippet body()}
	<NoticeIcon {kind} class="mt-px" />
	<div class="min-w-0 flex-1">{@render children()}</div>
{/snippet}

{#if href}
	<a {href} class="{base} {active} {extra}">{@render body()}</a>
{:else if onclick}
	<button type="button" {onclick} aria-pressed={pressed} class="{base} {active} {extra}">
		{@render body()}
	</button>
{:else}
	<div class="{base} {extra}" role={kind === 'error' ? 'alert' : 'status'}>{@render body()}</div>
{/if}
