<script lang="ts">
	// A page's heading as on the website: a small label in the theme's accent
	// over a big title.
	let { eyebrow, title }: { eyebrow: string; title: string } = $props();
</script>

<div class="min-w-0">
	<p class="eyebrow">{eyebrow}</p>
	<h1 class="mt-1 text-2xl font-extrabold tracking-tight break-words sm:text-3xl">{title}</h1>
</div>
