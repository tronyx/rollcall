<script lang="ts">
	import { onMount } from 'svelte';
	import { scanned } from '#lib/state/scan.svelte.ts';
	import { frameReader } from '#lib/util/camera.ts';

	let {
		class: className = '',
		autostart = false
	}: {
		class?: string;
		/** Open the scanner as soon as the page shows: the app's "Scan" shortcut. */
		autostart?: boolean;
	} = $props();

	let dialog = $state<HTMLDialogElement>();
	let video = $state<HTMLVideoElement>();
	let open = $state(false);
	let status = $state<string | null>(null);
	let stream: MediaStream | null = null;
	let running = false;

	// Cameras need HTTPS (or localhost).
	const available =
		typeof navigator !== 'undefined' &&
		!!navigator.mediaDevices?.getUserMedia &&
		(typeof window === 'undefined' || window.isSecureContext);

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
			stream = await navigator.mediaDevices.getUserMedia({
				video: { facingMode: 'environment', width: { ideal: 1280 } },
				audio: false
			});
			if (!video || !open) return stop();
			video.srcObject = stream;
			await video.play();
			status = 'Point it at a barcode or a Rollcall QR label.';
			const reader = await read;
			running = true;
			while (running && open) {
				const text = await reader(video).catch(() => null);
				if (text) {
					navigator.vibrate?.(60);
					stop();
					scanned.text = text;
					return;
				}
				await new Promise((r) => setTimeout(r, 120));
			}
		} catch (e) {
			const name = (e as { name?: string })?.name;
			status =
				name === 'NotAllowedError'
					? 'Rollcall needs permission to use the camera. Allow it for this site and try again.'
					: name === 'NotFoundError'
						? 'No camera found.'
						: "Couldn't start the camera.";
		}
	}

	function stop() {
		running = false;
		open = false;
		stream?.getTracks().forEach((t) => t.stop());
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
			class="pointer-events-none absolute inset-x-8 top-1/2 h-24 -translate-y-1/2 rounded-xl ring-2 ring-orange-400/90"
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
