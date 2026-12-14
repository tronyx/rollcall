<script lang="ts">
	// A line of the changelog: text, bold, code and links, as Svelte markup,
	// so nothing in it is ever read as HTML.
	import type { Inline } from '#lib/util/changelog.ts';
	import ChangelogInline from './ChangelogInline.svelte';

	let { parts }: { parts: Inline[] } = $props();
</script>

{#each parts as part, i (i)}{#if part.kind === 'text'}{part.text}{:else if part.kind === 'bold'}<strong>
			<ChangelogInline parts={part.parts} />
		</strong>{:else if part.kind === 'code'}<code
			class="rounded bg-slate-200/70 px-1 text-[0.9em] dark:bg-slate-800"
		>
			{part.text}
		</code>{:else}<a href={part.href} target="_blank" rel="noopener noreferrer" class="link-action">
			<ChangelogInline parts={part.parts} />
		</a>{/if}{/each}
