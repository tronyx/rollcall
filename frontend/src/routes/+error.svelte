<script lang="ts">
	import { page } from '$app/state';
	import NotFound from '#lib/components/NotFound.svelte';
</script>

<!-- An address Rollcall has no page for, or a page that broke while loading. -->
<svelte:head>
	<title>{page.status === 404 ? 'Page not found' : 'Something went wrong'} · Rollcall</title>
</svelte:head>

{#if page.status === 404}
	<NotFound>Rollcall has no page at this address. The link may be old or mistyped.</NotFound>
{:else}
	<NotFound title="Something went wrong">
		This page couldn't be shown. Try it again, or go back to your spools.
	</NotFound>
{/if}
