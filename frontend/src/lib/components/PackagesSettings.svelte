<script lang="ts">
	// The boxes and mailers this shop sends orders in, for the file it
	// uploads at Pirate Ship.
	import { changed as differs, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Package } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { sizeText } from '#lib/util/parcels.ts';
	import { onMount } from 'svelte';

	type Typed = number | null;

	let packages = $state<Package[] | null>(null);
	/** The one being changed, or 'new'. */
	let editing = $state<string | null>(null);
	let form = $state(blank());
	let busy = $state(false);
	let error = $state<string | null>(null);
	let deleting = $state<string | null>(null);

	function blank() {
		return {
			name: '',
			length_in: null as Typed,
			width_in: null as Typed,
			height_in: null as Typed,
			weight_oz: null as Typed
		};
	}

	const message = (e: unknown, otherwise: string) =>
		e instanceof ApiError ? e.message : otherwise;

	onMount(async () => {
		try {
			packages = await api.packages();
		} catch (e) {
			error = message(e, 'Could not load the package sizes.');
			packages = [];
		}
	});

	// The form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => editing !== null && differs(form, opened), 'the package size');

	function start(p: Package | null) {
		editing = p?.id ?? 'new';
		error = null;
		form = p
			? {
					name: p.name,
					length_in: p.length_in,
					width_in: p.width_in,
					height_in: p.height_in ?? null,
					weight_oz: p.weight_oz
				}
			: blank();
		opened = $state.snapshot(form);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!editing) return;
		busy = true;
		error = null;
		const body = {
			name: form.name,
			length_in: Number(form.length_in),
			width_in: Number(form.width_in),
			height_in: form.height_in || null,
			weight_oz: form.weight_oz ?? 0
		};
		try {
			const saved =
				editing === 'new' ? await api.addPackage(body) : await api.updatePackage(editing, body);
			packages = [...(packages ?? []).filter((p) => p.id !== saved.id), saved].sort((a, b) =>
				a.name.localeCompare(b.name)
			);
			editing = null;
		} catch (err) {
			error = message(err, 'Could not save the package size.');
		} finally {
			busy = false;
		}
	}

	async function remove(id: string) {
		busy = true;
		error = null;
		try {
			await api.deletePackage(id);
			packages = (packages ?? []).filter((p) => p.id !== id);
			deleting = null;
		} catch (err) {
			error = message(err, 'Could not delete the package size.');
		} finally {
			busy = false;
		}
	}
</script>

{#snippet editor()}
	<form onsubmit={save} class="grid grid-cols-2 gap-3 sm:grid-cols-4">
		<label class="col-span-full block">
			<span class="field-label">Name *</span>
			<input
				bind:value={form.name}
				required
				maxlength="100"
				placeholder="Small box, bubble mailer…"
				class="field mt-1 w-full"
			/>
		</label>
		{#each [['length_in', 'Length (in) *'], ['width_in', 'Width (in) *'], ['height_in', 'Height (in)']] as const as [side, label] (side)}
			<label class="block">
				<span class="field-label">{label}</span>
				<input
					type="number"
					min="0.01"
					max="999"
					step="0.01"
					required={side !== 'height_in'}
					bind:value={form[side]}
					class="field mt-1 w-full"
				/>
			</label>
		{/each}
		<label class="block">
			<span class="field-label">Empty weight (oz)</span>
			<input
				type="number"
				min="0"
				max="16000"
				step="0.01"
				bind:value={form.weight_oz}
				placeholder="0"
				class="field mt-1 w-full"
			/>
		</label>
		<p class="col-span-full text-xs text-slate-500 dark:text-slate-400">
			Leave the height empty for a flat mailer.
		</p>
		<div class="col-span-full flex gap-2">
			<button type="submit" class="btn-primary" disabled={busy}>
				{editing === 'new' ? 'Add package' : 'Save'}
			</button>
			<button type="button" class="btn-outline" onclick={() => (editing = null)}>Cancel</button>
		</div>
	</form>
{/snippet}

<h2 class="mb-1 font-semibold">Package sizes</h2>
<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
	The boxes and mailers you send orders in. Pick one as you ship an order, and its size and weight
	go in the file for Pirate Ship.
</p>
{#if packages?.length}
	<ul
		class="mb-3 divide-y divide-slate-100 rounded-lg ring-1 ring-slate-200 dark:divide-line-soft dark:ring-line-strong"
	>
		{#each packages as p (p.id)}
			<li class="px-3 py-2 text-sm">
				{#if editing === p.id}
					{@render editor()}
				{:else}
					<div class="flex flex-wrap items-center gap-x-3 gap-y-1">
						<span class="font-medium">{p.name}</span>
						<span class="text-slate-600 dark:text-slate-300">
							{sizeText(p)}{p.weight_oz ? `, ${p.weight_oz} oz empty` : ''}
						</span>
						<span class="ml-auto flex gap-3">
							<button type="button" class="link-action text-sm" onclick={() => start(p)}>
								Edit
							</button>
							{#if deleting === p.id}
								<ConfirmInline
									message="Delete {p.name}?"
									confirm="Delete"
									{busy}
									onconfirm={() => remove(p.id)}
									oncancel={() => (deleting = null)}
								/>
							{:else}
								<button
									type="button"
									class="text-sm font-medium text-red-700 hover:underline dark:text-red-400"
									onclick={() => (deleting = p.id)}
								>
									Delete
								</button>
							{/if}
						</span>
					</div>
				{/if}
			</li>
		{/each}
	</ul>
{/if}
{#if editing === 'new'}
	<div class="mb-3 rounded-lg p-3 ring-1 ring-slate-200 dark:ring-line-strong">
		{@render editor()}
	</div>
{:else}
	<button type="button" class="btn-add" onclick={() => start(null)}>+ Add package size</button>
{/if}
{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
