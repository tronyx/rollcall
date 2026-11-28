<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { barcodeDetector, barcodeInImage, bestCode, validCode } from '#lib/util/scan.ts';

	let {
		onfound,
		oncancel
	}: {
		/** A code read or typed, as digits. */
		onfound: (code: string) => void;
		oncancel: () => void;
	} = $props();

	let video: HTMLVideoElement | undefined = $state();
	let live = $state(false);
	let status = $state<string | null>('Starting the camera…');
	let typed = $state('');
	let typedError = $state<string | null>(null);
	let stream: MediaStream | null = null;
	let timer: ReturnType<typeof setTimeout> | null = null;
	let done = false;

	onMount(() => {
		start();
		return stop;
	});

	function stop() {
		done = true;
		if (timer) clearTimeout(timer);
		stream?.getTracks().forEach((t) => t.stop());
		stream = null;
	}

	async function start() {
		// The camera needs HTTPS (or localhost). Without it, a photo still works.
		if (!navigator.mediaDevices?.getUserMedia) {
			status = window.isSecureContext
				? 'This browser has no camera access. Take a photo of the barcode or type its numbers.'
				: 'The live camera needs Rollcall on HTTPS. Take a photo of the barcode or type its numbers.';
			return;
		}
		try {
			const [d, s] = await Promise.all([
				barcodeDetector(),
				navigator.mediaDevices.getUserMedia({
					video: { facingMode: 'environment', width: { ideal: 1280 } },
					audio: false
				})
			]);
			if (done) {
				s.getTracks().forEach((t) => t.stop());
				return;
			}
			stream = s;
			live = true;
			status = 'Point the camera at the barcode on the box.';
			await tick();
			if (!video) return;
			video.srcObject = s;
			await video.play().catch(() => {});
			const frame = async () => {
				if (done || !video) return;
				if (video.readyState >= 2) {
					try {
						const code = bestCode(await d.detect(video));
						if (code && !done) {
							navigator.vibrate?.(50);
							stop();
							onfound(code);
							return;
						}
					} catch {
						// A frame that couldn't be read; try the next one.
					}
				}
				timer = setTimeout(frame, 150);
			};
			frame();
		} catch (e) {
			live = false;
			status =
				e instanceof DOMException && e.name === 'NotAllowedError'
					? 'Camera access was turned down. Take a photo of the barcode or type its numbers.'
					: "The camera couldn't start. Take a photo of the barcode or type its numbers.";
		}
	}

	async function fromPhoto(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = '';
		if (!file) return;
		status = 'Looking for a barcode in the photo…';
		try {
			const code = await barcodeInImage(file);
			if (code) {
				stop();
				onfound(code);
			} else {
				status = 'No barcode found in that photo. Try closer, with the whole barcode in view.';
			}
		} catch {
			status = "That photo couldn't be read. Try another.";
		}
	}

	function submitTyped(e: SubmitEvent) {
		e.preventDefault();
		const compact = typed.replace(/[\s-]/g, '');
		const code = /^\d+$/.test(compact) ? compact : typed.trim();
		if (!validCode(code)) {
			typedError = /^\d+$/.test(compact)
				? 'Check the numbers: a UPC has 12 digits and an EAN 13 (or 8).'
				: 'Use the letters and digits printed under the barcode.';
			return;
		}
		stop();
		onfound(code);
	}

	const input =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
</script>

<div class="space-y-4 p-4">
	{#if live}
		<div class="relative overflow-hidden rounded-xl bg-black">
			<!-- svelte-ignore a11y_media_has_caption -->
			<video bind:this={video} playsinline muted class="aspect-[4/3] w-full object-cover"></video>
			<div
				class="pointer-events-none absolute inset-x-8 top-1/2 h-24 -translate-y-1/2 rounded-lg border-2 border-orange-500/80"
			></div>
		</div>
	{/if}
	{#if status}<p class="text-sm text-slate-600 dark:text-slate-300" role="status">{status}</p>{/if}

	<label
		class="flex cursor-pointer items-center justify-center gap-2 rounded-lg px-4 py-2.5 font-medium text-slate-700 ring-1 ring-slate-300 dark:text-slate-200 dark:ring-slate-700"
	>
		Take a photo of the barcode
		<input
			type="file"
			accept="image/*"
			capture="environment"
			class="sr-only"
			onchange={fromPhoto}
		/>
	</label>

	<form onsubmit={submitTyped} class="space-y-1">
		<label class="block text-xs font-medium text-slate-600 dark:text-slate-300" for="barcode-typed">
			Or type the numbers under the barcode
		</label>
		<div class="flex gap-2">
			<input
				id="barcode-typed"
				bind:value={typed}
				oninput={() => (typedError = null)}
				inputmode="numeric"
				autocomplete="off"
				placeholder="0 12345 67890 5 or 03760505A"
				class={input}
			/>
			<button
				type="submit"
				class="rounded-lg bg-orange-600 px-4 py-2 text-sm font-semibold whitespace-nowrap text-white disabled:opacity-60"
				disabled={!typed.trim()}
			>
				Look up
			</button>
		</div>
		{#if typedError}<p class="text-sm text-red-600" role="alert">{typedError}</p>{/if}
	</form>

	<button
		type="button"
		onclick={() => {
			stop();
			oncancel();
		}}
		class="w-full rounded-lg px-4 py-2.5 font-medium ring-1 ring-slate-300 dark:ring-slate-700"
	>
		Back
	</button>
</div>
