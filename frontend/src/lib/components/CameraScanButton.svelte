<script lang="ts">
	import { onMount } from 'svelte';
	import { scanned } from '#lib/state/scan.svelte.ts';
	import {
		cameraAvailable,
		cameraError,
		frameReader,
		openRearCamera,
		stopCamera
	} from '#lib/util/camera.ts';

	let {
		class: className = '',
		autostart = false,
		keepOpen = false
	}: {
		class?: string;
		/** Open the scanner as soon as the page shows: the app's "Scan" shortcut. */
		autostart?: boolean;
		/**
		 * Keep reading after a code, for the next one (a stocktake). The same
		 * code read again within a few seconds is passed over.
		 */
		keepOpen?: boolean;
	} = $props();

	let dialog = $state<HTMLDialogElement>();
	let video = $state<HTMLVideoElement>();
	let open = $state(false);
	let status = $state<string | null>(null);
	let stream: MediaStream | null = null;
	let running = false;

	// Cameras need HTTPS (or localhost).
	const available = cameraAvailable();

	onMount(() => {
		if (autostart) start();
	});

	async function start() {
		open = true;
		status = 'Starting the camera…';
		dialog?.showModal();
		if (!available) {
			// Only a link that asks for the scanner gets here: there is no button.
			status = "The camera can't be used here. It needs an HTTPS address and a camera.";
			return;
		}
		try {
			const read = frameReader();
			stream = await openRearCamera();
			if (!video || !open) return stop();
			video.srcObject = stream;
			await video.play();
			status = 'Point it at a barcode or a Rollcall QR label.';
			const reader = await read;
			running = true;
			// The code read last and when, to pass over the same one read again.
			let lastText = '';
			let lastAt = 0;
			while (running && open) {
				const text = await reader(video).catch(() => null);
				if (text && keepOpen) {
					const now = Date.now();
					if (text !== lastText || now - lastAt > 3000) {
						navigator.vibrate?.(60);
						scanned.text = text;
						status = 'Read. Point it at the next one, or close this when done.';
					}
					lastText = text;
					lastAt = now;
				} else if (text) {
					navigator.vibrate?.(60);
					stop();
					scanned.text = text;
					return;
				}
				await new Promise((r) => setTimeout(r, 120));
			}
		} catch (e) {
			status = cameraError(e);
		}
	}

	function stop() {
		running = false;
		open = false;
		stopCamera(stream);
		stream = null;
		if (video) video.srcObject = null;
		if (dialog?.open) dialog.close();
	}
</script>

{#if available}
	<button
		type="button"
		class={className}
		onclick={start}
		title="Scan a barcode or QR label with the camera"
	>
		<svg
			viewBox="0 0 24 24"
			class="size-4"
			fill="none"
			stroke="currentColor"
			stroke-width="2"
			aria-hidden="true"
		>
			<path
				d="M3 7V5a2 2 0 0 1 2-2h2M17 3h2a2 2 0 0 1 2 2v2M21 17v2a2 2 0 0 1-2 2h-2M7 21H5a2 2 0 0 1-2-2v-2M7 8v8M10 8v8M14 8v8M17 8v8"
			/>
		</svg><span class="sr-only md:not-sr-only md:ml-1">Scan</span>
	</button>
{/if}

<dialog
	bind:this={dialog}
	onclose={stop}
	class="m-auto w-full max-w-lg rounded-2xl bg-black p-0 text-white shadow-2xl backdrop:bg-black/70"
	aria-label="Scan with the camera"
>
	<div class="relative">
		<video bind:this={video} playsinline muted class="aspect-[4/3] w-full bg-black object-cover"
		></video>
		<div
			class="pointer-events-none absolute inset-x-8 top-1/2 h-24 -translate-y-1/2 rounded-xl ring-2 ring-accent-400/90"
		></div>
	</div>
	<div class="flex items-center justify-between gap-3 p-3">
		<p class="text-sm text-slate-200" role="status">{status}</p>
		<button
			type="button"
			onclick={stop}
			class="shrink-0 rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-white/40"
		>
			Close
		</button>
	</div>
</dialog>
