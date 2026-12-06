<script lang="ts">
	// Shares every location you own with one account in a single step: how
	// someone with a view-only account gets to see a whole inventory.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { ShareAccess } from '#lib/api/types.ts';

	let {
		count,
		onchange
	}: {
		/** How many locations there are to share. */
		count: number;
		/** Called after the shares changed, to load them again. */
		onchange: () => void | Promise<void>;
	} = $props();

	let username = $state('');
	let access = $state<ShareAccess>('view');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let done = $state<string | null>(null);

	async function run(action: () => Promise<string>, fallback: string) {
		busy = true;
		error = null;
		done = null;
		try {
			done = await action();
			await onchange();
		} catch (e) {
			error = e instanceof ApiError ? e.message : fallback;
		} finally {
			busy = false;
		}
	}

	function share(e: SubmitEvent) {
		e.preventDefault();
		const name = username.trim();
		if (!name) return;
		return run(async () => {
			const { locations } = await api.shareAllLocations(name, access);
			return `${name} can now ${access === 'edit' ? 'see and change' : 'see'} the spools in ${
				locations === 1 ? 'your location' : `all ${locations} of your locations`
			}.`;
		}, 'Could not share your locations.');
	}

	function stop() {
		const name = username.trim();
		if (!name) return;
		return run(async () => {
			await api.unshareAllLocations(name);
			return `${name} no longer sees any of your locations.`;
		}, 'Could not stop sharing.');
	}

	const input =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
</script>

{#if count > 0}
	<details class="mt-3 rounded-xl bg-slate-50 p-3 text-sm dark:bg-slate-800/50" data-write>
		<summary class="tap-pad cursor-pointer font-medium">Share all your locations at once</summary>
		<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
			For showing someone your whole inventory, such as a view-only account. They see the spools in
			every location you have now. A location you add later isn't shared until you share it, and
			spools with no location stay yours alone.
		</p>
		<form onsubmit={share} class="mt-2 flex flex-wrap items-end gap-2">
			<label class="min-w-0 flex-1 basis-40">
				<span class={label}>Username</span>
				<input
					type="text"
					bind:value={username}
					autocapitalize="none"
					spellcheck="false"
					class="{input} mt-1"
				/>
			</label>
			<select bind:value={access} aria-label="Access" class="{input} w-auto">
				<option value="view">Can view</option>
				<option value="edit">Can edit and add</option>
			</select>
			<button
				type="submit"
				disabled={busy || !username.trim()}
				class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
			>
				Share all
			</button>
			<button
				type="button"
				disabled={busy || !username.trim()}
				onclick={stop}
				class="rounded-lg px-3 py-2 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-100 disabled:opacity-50 dark:ring-slate-700 dark:hover:bg-slate-800"
			>
				Stop sharing all
			</button>
		</form>
		{#if done}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
				{done}
			</p>{/if}
		{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
	</details>
{/if}
