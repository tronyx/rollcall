<script lang="ts">
	// The picture in a printer's or dryer's form: the drawing of its model, or
	// your own picture, by upload or from a link. Each change is saved at once,
	// apart from the form's Save, so it sits in the form without a form of its own.
	import MachinePicture from '#lib/components/MachinePicture.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { MachineOwner } from '#lib/api/types.ts';
	import type { Kind } from '#lib/drawings/catalog.ts';
	import { photoProblem } from '#lib/util/photos.ts';

	let {
		kind,
		id,
		model = null,
		name = '',
		photoUrl = null,
		onchange
	}: {
		kind: Kind;
		/** The printer's or dryer's id; null while it's new and not saved yet. */
		id: string | null;
		model?: string | null;
		name?: string;
		/** Its picture as the list has it: `/api/photos/{id}/file`, or null. */
		photoUrl?: string | null;
		/** After the picture changes, so the list can read it again. */
		onchange?: () => void;
	} = $props();

	// What this field changed the picture to, until the list catches up.
	let changedTo = $state<string | null | undefined>(undefined);
	const current = $derived(changedTo === undefined ? photoUrl : changedTo);
	/** The photo's id, from its address. */
	const photoId = $derived(current?.match(/\/api\/photos\/([^/]+)\/file$/)?.[1] ?? null);

	let link = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	const owner = (): MachineOwner => (kind === 'printer' ? { printer_id: id! } : { dryer_id: id! });

	async function run(work: () => Promise<string | null>, failed: string) {
		busy = true;
		error = null;
		try {
			changedTo = await work();
			onchange?.();
			return true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : failed;
			return false;
		} finally {
			busy = false;
		}
	}

	async function upload(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = '';
		if (!file) return;
		const problem = photoProblem(file);
		if (problem) {
			error = problem;
			return;
		}
		await run(async () => (await api.uploadPhoto(owner(), file)).url, 'Could not upload it.');
	}

	async function fromLink() {
		const url = link.trim();
		if (!url) return;
		const ok = await run(
			async () => (await api.photoFromUrl(owner(), url)).url,
			'Could not get a picture from that link.'
		);
		if (ok) link = '';
	}

	async function remove() {
		const photo = photoId;
		if (!photo) return;
		await run(async () => {
			await api.deletePhoto(photo);
			return null;
		}, 'Could not remove the picture.');
	}
</script>

<div class="col-span-2 flex flex-wrap items-start gap-3">
	<MachinePicture {kind} {model} {name} photoUrl={current} size={96} />
	<div class="min-w-0 flex-1 space-y-2">
		<span class="field-label">Picture</span>
		{#if id === null}
			<p class="text-xs text-slate-500 dark:text-slate-400">
				You can add your own picture after you save the {kind}. Until then, the drawing of its model
				shows.
			</p>
		{:else}
			<div class="flex flex-wrap items-center gap-2">
				<label
					class="cursor-pointer rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-slate-300 focus-within:ring-2 focus-within:ring-orange-500 dark:ring-line-strong pointer-coarse:min-h-11"
				>
					<input
						type="file"
						accept="image/jpeg,image/png,image/webp,image/gif,image/avif"
						class="sr-only"
						disabled={busy}
						onchange={upload}
					/>
					Upload
				</label>
				{#if photoId}
					<button
						type="button"
						disabled={busy}
						onclick={remove}
						class="rounded-lg px-3 py-1.5 text-sm font-semibold text-red-700 ring-1 ring-slate-300 dark:text-red-400 dark:ring-line-strong pointer-coarse:min-h-11"
					>
						Remove
					</button>
				{/if}
			</div>
			<div class="flex flex-wrap gap-2">
				<input
					type="url"
					bind:value={link}
					aria-label="Link to a picture or product page"
					placeholder="https://…"
					class="field min-w-0 flex-1"
					onkeydown={(e) => {
						// Enter fetches the picture, not Save on the form around it.
						if (e.key === 'Enter') {
							e.preventDefault();
							fromLink();
						}
					}}
				/>
				<button
					type="button"
					disabled={busy || !link.trim()}
					onclick={fromLink}
					class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-slate-300 dark:ring-line-strong pointer-coarse:min-h-11"
				>
					From a link
				</button>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				A link to a picture, or to a product page that has one.
				{current ? 'A new picture replaces this one.' : 'Without one, the drawing shows.'}
			</p>
			{#if busy}<p class="text-xs text-slate-500 dark:text-slate-400">Saving the picture…</p>{/if}
			{#if error}<p role="alert" class="text-sm text-red-700 dark:text-red-400">{error}</p>{/if}
		{/if}
	</div>
</div>
