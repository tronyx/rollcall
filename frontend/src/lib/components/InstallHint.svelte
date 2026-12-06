<script lang="ts">
	// How to put Rollcall on this device as an app, said the way this browser
	// does it. Nothing where the browser can't.
	import { install, installApp } from '#lib/state/install.svelte.ts';

	let busy = $state(false);

	async function add() {
		busy = true;
		try {
			await installApp();
		} finally {
			busy = false;
		}
	}
</script>

{#if install.hint !== 'none'}
	<section aria-labelledby="install-title">
		<h3 id="install-title" class="mb-2 text-xs font-medium text-slate-600 dark:text-slate-300">
			Install as an app
		</h3>
		<div class="flex flex-wrap items-center gap-3 rounded-xl p-3 ring-1 ring-line-strong">
			<p class="min-w-0 flex-1 basis-56 text-sm text-slate-600 dark:text-slate-300">
				{#if install.hint === 'installed'}
					Rollcall is installed on this device. You're using the app now.
				{:else if install.hint === 'insecure'}
					Browsers only install apps from a secure address. Open Rollcall at an
					<span class="font-medium whitespace-nowrap">https://</span> address to install it.
				{:else if install.hint === 'prompt'}
					Rollcall opens in its own window from your home screen or desktop, without the browser's
					bars.
				{:else if install.hint === 'ios'}
					On an iPhone or iPad: tap <span class="font-medium">Share</span>, then
					<span class="font-medium">Add to Home Screen</span>.
				{:else}
					Look for <span class="font-medium">Install</span> or
					<span class="font-medium">Add to Home Screen</span> in your browser's menu.
				{/if}
			</p>
			{#if install.hint === 'prompt'}
				<button
					type="button"
					onclick={add}
					disabled={busy}
					class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white hover:bg-orange-800 disabled:opacity-50"
				>
					Install Rollcall
				</button>
			{/if}
		</div>
	</section>
{/if}
