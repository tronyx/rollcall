<script lang="ts">
	// Moves a saved order to any status, with a note.
	import type { OrderStatus } from '#lib/api/types.ts';
	import { STATUSES } from '#lib/util/orders.ts';

	let {
		moveTo = $bindable(),
		note = $bindable(),
		busy,
		write,
		onstatus
	}: {
		/** The status picked to move it to. */
		moveTo: OrderStatus;
		note: string;
		busy: boolean;
		write: boolean;
		onstatus: (status: OrderStatus, note: string) => void;
	} = $props();
</script>

{#if write}
	<section class="card" aria-label="Status">
		<h2 class="mb-2 font-semibold">Status</h2>
		<div class="grid gap-2">
			<select bind:value={moveTo} class="field" aria-label="Move to">
				{#each STATUSES as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
			</select>
			<input bind:value={note} placeholder="Note (optional)" aria-label="Note" class="field" />
			<button
				type="button"
				class="btn-outline font-semibold"
				disabled={busy}
				onclick={() => onstatus(moveTo, note)}
			>
				Set status
			</button>
		</div>
	</section>
{/if}
