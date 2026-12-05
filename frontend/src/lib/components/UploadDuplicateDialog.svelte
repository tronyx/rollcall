<script lang="ts" module>
	/** What to do with an upload that repeats a model you have. */
	export type DuplicateChoice =
		{ action: 'cancel' } | { action: 'replace'; id: string } | { action: 'keep'; name: string };
</script>

<script lang="ts">
	import { resolve } from '$app/paths';
	import type { UploadConflict } from '#lib/api/types.ts';

	let {
		conflict,
		files,
		onchoose
	}: {
		/** What the server found; the dialog is open while this is set. */
		conflict: UploadConflict | null;
		/** The names of the files being uploaded. */
		files: string[];
		onchoose: (choice: DuplicateChoice) => void;
	} = $props();

	let dialog = $state<HTMLDialogElement>();
	let name = $state('');
	let chosen = false;

	$effect(() => {
		if (conflict) {
			name = conflict.suggested_name;
			chosen = false;
			if (!dialog?.open) dialog?.showModal();
		} else if (dialog?.open) {
			dialog.close();
		}
	});

	function choose(c: DuplicateChoice) {
		chosen = true;
		onchoose(c);
	}

	const sameFile = $derived(conflict?.duplicates.some((d) => d.same_file) ?? false);
	const replaceable = $derived(conflict?.duplicates.filter((d) => !d.in_library_folder) ?? []);
	const what = $derived(files.length === 1 ? files[0] : `these ${files.length} files`);

	const button =
		'rounded-lg px-3 py-2 text-sm font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800';
	const primary =
		'rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-orange-800 disabled:opacity-50';
</script>

<dialog
	bind:this={dialog}
	class="m-auto w-[min(32rem,calc(100%-2rem))] rounded-2xl bg-white p-0 text-slate-900 shadow-xl ring-1 ring-slate-200 backdrop:bg-black/40 dark:bg-slate-900 dark:text-slate-100 dark:ring-slate-800"
	aria-labelledby="duplicate-title"
	closedby="any"
	onclose={() => {
		// Escape or a click outside is Cancel.
		if (conflict && !chosen) choose({ action: 'cancel' });
	}}
>
	{#if conflict}
		<div class="border-b border-slate-200 px-4 py-3 dark:border-slate-800">
			<h2 id="duplicate-title" class="font-semibold">
				{sameFile ? 'You already have this model' : 'A model with this name already exists'}
			</h2>
			<p class="mt-1 text-sm break-words text-slate-600 dark:text-slate-400">
				You're uploading {what}.
			</p>
		</div>
		<div class="space-y-4 px-4 py-4 text-sm">
			<ul class="space-y-2">
				{#each conflict.duplicates as d (d.id)}
					<li class="rounded-lg bg-slate-50 px-3 py-2 dark:bg-slate-800">
						<a
							href={resolve('/models/[id]', { id: d.id })}
							target="_blank"
							rel="noopener"
							class="font-semibold break-words text-orange-700 hover:underline dark:text-orange-400"
						>
							{d.name}
						</a>
						<span class="block text-slate-600 dark:text-slate-400">
							{#if d.same_file}
								Same file: {d.files.join(', ')}{d.same_name ? ', and the same name' : ''}
							{:else}
								Same name, different file
							{/if}
						</span>
					</li>
				{/each}
			</ul>

			<form
				class="space-y-2"
				onsubmit={(e) => {
					e.preventDefault();
					if (name.trim()) choose({ action: 'keep', name: name.trim() });
				}}
			>
				<label for="duplicate-name" class="block font-medium">Add it as a new model named</label>
				<div class="flex flex-wrap gap-2">
					<input
						id="duplicate-name"
						bind:value={name}
						required
						maxlength="200"
						class="min-w-0 flex-1 rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700"
					/>
					<button type="submit" class={primary} disabled={!name.trim()}>Add as new model</button>
				</div>
			</form>

			{#if replaceable.length}
				<div class="space-y-2">
					<p class="font-medium">Or put it in place of the one you have</p>
					<div class="flex flex-wrap gap-2">
						{#each replaceable as d (d.id)}
							<button
								type="button"
								class={button}
								onclick={() => choose({ action: 'replace', id: d.id })}
							>
								Replace {replaceable.length > 1 ? `“${d.name}”` : 'it'}
							</button>
						{/each}
					</div>
					<p class="text-xs text-slate-500 dark:text-slate-400">
						Replacing deletes its old files and keeps its name, picture, details, tags and prints.
					</p>
				</div>
			{/if}
			{#if conflict.duplicates.some((d) => d.in_library_folder)}
				<p class="text-xs text-slate-500 dark:text-slate-400">
					A model from your library folder can't be replaced here. Change its files in the folder
					and scan again.
				</p>
			{/if}
		</div>
		<div class="flex justify-end border-t border-slate-200 px-4 py-3 dark:border-slate-800">
			<button type="button" class={button} onclick={() => choose({ action: 'cancel' })}>
				Cancel this upload
			</button>
		</div>
	{/if}
</dialog>
