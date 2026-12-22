<script lang="ts">
	// Moves a saved order to any status, with a note, and shows the
	// statuses it has had.
	import type { Order, OrderStatus } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { STATUSES, statusOf } from '#lib/util/orders.ts';

	let {
		order,
		moveTo = $bindable(),
		note = $bindable(),
		busy,
		write,
		onstatus
	}: {
		order: Order;
		/** The status picked to move it to. */
		moveTo: OrderStatus;
		note: string;
		busy: boolean;
		write: boolean;
		onstatus: (status: OrderStatus, note: string) => void;
	} = $props();

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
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

{#if order.events.length}
	<section class="card" aria-label="History">
		<h2 class="mb-2 font-semibold">History</h2>
		<ol class="space-y-2 text-sm">
			{#each [...order.events].reverse() as ev, n (n)}
				<li>
					<span class="font-medium">{statusOf(ev.status).label}</span>
					<span class={hint}>{dateTime(ev.created_at)}</span>
					{#if ev.note}<p class="text-slate-600 dark:text-slate-300">{ev.note}</p>{/if}
				</li>
			{/each}
		</ol>
	</section>
{/if}
