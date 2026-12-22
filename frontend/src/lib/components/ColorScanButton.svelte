<script lang="ts">
	// "Scan color": the back camera, a square in the middle and the color
	// under it, as you move. "Use this color" hands that color over. It's only
	// roughly the filament's color: the light and the camera change it.
	import { cameraAvailable, cameraError, openRearCamera, stopCamera } from '#lib/util/camera.ts';
	import { averageHex, centerSquare } from '#lib/util/colorSample.ts';
	import { onDestroy } from 'svelte';

	let {
		onpick,
		label = 'Scan color',
		class: className = ''
	}: {
		/** The color picked. It replaces the field's color (the first, with several). */
		onpick: (hex: string) => void;
		/** The button's text, such as "Scan color 1" when it replaces the first of several. */
		label?: string;
		class?: string;
	} = $props();

	let dialog = $state<HTMLDialogElement>();
	let video = $state<HTMLVideoElement>();
	let open = $state(false);
	let status = $state<string | null>(null);
	let hex = $state<string | null>(null);
	let stream: MediaStream | null = null;
	let timer: ReturnType<typeof setTimeout> | undefined;
	// Which opening is current: a camera that arrives for an older one, closed
	// before it came, is turned off rather than kept.
	let opening = 0;

	const available = cameraAvailable();
	// The part of the frame's shorter side the square takes: about the reticle.
	const PART = 0.08;

	async function start() {
		const mine = ++opening;
		open = true;
		hex = null;
		status = 'Starting the camera…';
		dialog?.showModal();
		try {
			const got = await openRearCamera();
			if (mine !== opening || !open || !video) {
				stopCamera(got);
				if (mine === opening) stop();
				return;
			}
			stream = got;
			video.srcObject = got;
			await video.play();
			if (mine !== opening) return;
			status = null;
			sample();
		} catch (e) {
			if (mine === opening) status = cameraError(e);
		}
	}

	// Made when the camera first opens, not with the form.
	let canvas: HTMLCanvasElement | null = null;
	let ctx: CanvasRenderingContext2D | null = null;

	function sample() {
		canvas ??= document.createElement('canvas');
		ctx ??= canvas.getContext('2d', { willReadFrequently: true });
		if (!open || !video) return;
		if (!ctx) {
			status = "Couldn't read the camera's picture.";
			return;
		}
		const sq = centerSquare(video.videoWidth, video.videoHeight, PART);
		if (sq) {
			canvas.width = canvas.height = sq.size;
			ctx.drawImage(video, sq.x, sq.y, sq.size, sq.size, 0, 0, sq.size, sq.size);
			hex = averageHex(ctx.getImageData(0, 0, sq.size, sq.size).data) ?? hex;
		}
		timer = setTimeout(sample, 150);
	}

	function stop() {
		opening++;
		open = false;
		clearTimeout(timer);
		stopCamera(stream);
		stream = null;
		if (video) video.srcObject = null;
		if (dialog?.open) dialog.close();
	}

	onDestroy(stop);

	function use() {
		if (!hex) return;
		const picked = hex;
		stop();
		onpick(picked);
	}
</script>

{#if available}
	<button type="button" class={className} onclick={start}>{label}</button>
{/if}

<dialog
	bind:this={dialog}
	onclose={stop}
	class="m-auto w-full max-w-lg rounded-2xl bg-black p-0 text-white shadow-2xl backdrop:bg-black/70"
	aria-label="Scan a color with the camera"
>
	<div class="relative">
		<video bind:this={video} playsinline muted class="aspect-[4/3] w-full bg-black object-cover"
		></video>
		<div
			class="pointer-events-none absolute top-1/2 left-1/2 size-8 -translate-x-1/2 -translate-y-1/2 rounded-md ring-2 ring-white shadow-[0_0_0_2px_rgba(0,0,0,0.6)]"
		></div>
	</div>
	<div class="space-y-2 p-3">
		<div class="flex items-center gap-3">
			<span
				class="size-8 shrink-0 rounded-md ring-1 ring-white/40"
				style:background-color={hex ?? 'transparent'}
			></span>
			<span class="font-mono text-sm" aria-live="off">{hex ?? '—'}</span>
			<span class="flex-1"></span>
			<button
				type="button"
				onclick={stop}
				class="shrink-0 rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-white/40"
			>
				Close
			</button>
			<button
				type="button"
				onclick={use}
				disabled={!hex}
				class="shrink-0 rounded-lg bg-accent-700 px-3 py-1.5 text-sm font-semibold disabled:opacity-50"
			>
				Use this color
			</button>
		</div>
		<p class="text-xs text-slate-300" role="status">
			{status ??
				'Put the filament in the square, in daylight if you can. The color is approximate: the light changes it.'}
		</p>
	</div>
</dialog>
