<script lang="ts">
	// Starts a scan of the library folder, which the server does in the
	// background. `LibraryScanStatus` shows how it goes.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Job, LibraryScan } from '#lib/api/types.ts';
	import { libraryScan } from '#lib/state/libraryScan.svelte.ts';
	import { isRunning } from '#lib/util/jobs.ts';
	import { onMount } from 'svelte';

	let { class: extra = '' }: { class?: string } = $props();

	let starting = $state(false);
	const scanning = $derived(starting || isRunning(libraryScan.job));

	// A scan started before the page was opened (or reloaded) is still
	// running on the server: pick it up.
	onMount(async () => {
		if (libraryScan.job) return;
		try {
			const [newest] = await api.jobs('library_scan');
			if (newest && isRunning(newest) && !libraryScan.job) {
				libraryScan.job = newest as Job<LibraryScan>;
			}
		} catch {
			// The button still works.
		}
	});

	async function start() {
		starting = true;
		libraryScan.error = null;
		try {
			libraryScan.job = await api.scanLibrary();
		} catch (e) {
			libraryScan.error = e instanceof ApiError ? e.message : 'Could not scan the library folder.';
		} finally {
			starting = false;
		}
	}
</script>

<button type="button" data-write class={extra} disabled={scanning} onclick={start}>
	{scanning ? 'Scanning…' : 'Scan library folder'}
</button>
