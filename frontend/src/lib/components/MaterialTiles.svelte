<script lang="ts">
	// How many spools of each material you have and what is left on them, in a
	// section that folds away. Pressing a material shows only its spools.
	import type { MaterialStock } from '#lib/api/types.ts';
	import { kg } from '#lib/util/format.ts';
	import { savedMaterialsOpen, saveMaterialsOpen } from '#lib/util/spoolList.ts';

	let {
		stock,
		value,
		onpick = () => {}
	}: {
		stock: MaterialStock[];
		/** The materials the list shows, joined by commas; undefined for all. */
		value?: string;
		/** A material was pressed: the materials the list should show now. */
		onpick?: (value: string | undefined) => void;
	} = $props();

	// Spools shared with you are counted beside yours, never into them, as in
	// the panels above.
	const tiles = $derived(
		stock
			.map((m) => ({
				...m,
				mine: m.spools - m.shared_spools,
				mineG: Math.max(0, m.remaining_g - m.shared_remaining_g)
			}))
			.sort(
				(a, b) => b.mine - a.mine || b.mineG - a.mineG || a.material.localeCompare(b.material, 'en')
			)
	);
	const picked = $derived((value ?? '').split(',').filter(Boolean));

	function toggle(material: string) {
		const next = picked.includes(material)
			? picked.filter((m) => m !== material)
			: [...picked, material];
		onpick(next.join(',') || undefined);
	}

	// On a phone it starts folded, so the spools show first.
	const wide = typeof matchMedia !== 'function' || matchMedia('(min-width: 40rem)').matches;
	let open = $state(savedMaterialsOpen() ?? wide);
</script>

{#if tiles.length}
	<details
		bind:open={
			() => open,
			(now) => {
				// Only a change is a choice to keep, not the section's first state.
				if (now === open) return;
				open = now;
				saveMaterialsOpen(now);
			}
		}
	>
		<summary class="tap-pad cursor-pointer text-sm text-slate-600 dark:text-slate-300">
			<span class="font-semibold text-slate-700 dark:text-slate-200">By material</span>
			· {tiles.length === 1 ? '1 material' : `${tiles.length} materials`}
			{#if picked.length}· showing {picked.join(', ')}{/if}
		</summary>
		<div
			class="mt-2 grid grid-cols-2 gap-2 sm:grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))] sm:gap-3"
			role="group"
			aria-label="Show only a material"
		>
			{#each tiles as m (m.material)}
				{@const on = picked.includes(m.material)}
				<button
					type="button"
					aria-pressed={on}
					onclick={() => toggle(m.material)}
					class="stat-tile flex flex-col items-start px-4 py-3 text-left transition hover:shadow-md {on
						? 'bg-accent-50 ring-2 ring-accent-500 dark:bg-accent-950/60 dark:ring-accent-500'
						: ''}"
				>
					<span class="stat-label [overflow-wrap:anywhere]">{m.material}</span>
					<span class="mt-1 font-semibold tabular-nums">
						{m.mine}
						{m.mine === 1 ? 'spool' : 'spools'}
					</span>
					<span class="text-sm text-slate-600 tabular-nums dark:text-slate-300">
						{kg(m.mineG / 1000)} left
					</span>
					{#if m.shared_spools}
						<span class="mt-0.5 text-xs font-medium text-violet-800 dark:text-violet-300">
							+ {m.shared_spools} shared, {kg(m.shared_remaining_g / 1000)}
						</span>
					{/if}
				</button>
			{/each}
		</div>
	</details>
{/if}
