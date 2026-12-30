<script lang="ts">
	// What this account's invoices and quotes carry: the business's name and
	// details, a logo, and a note at the bottom.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { InvoiceSettings } from '#lib/api/types.ts';
	import { typedNumber } from '#lib/util/orders.ts';
	import { onMount } from 'svelte';

	let form = $state<InvoiceSettings>({});
	let loaded = $state(false);
	let busy = $state(false);
	let saved = $state(false);
	let error = $state<string | null>(null);
	// The settings as last loaded or saved.
	let opened: unknown = null;
	unsaved(() => changed(form, opened), 'the invoice settings');

	onMount(async () => {
		try {
			form = await api.invoiceSettings();
			opened = $state.snapshot(form);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the invoice settings.';
		} finally {
			loaded = true;
		}
	});

	/** The picture, made at most 600 pixels across and kept small. */
	async function shrink(file: File): Promise<string> {
		const url = URL.createObjectURL(file);
		try {
			const img = new Image();
			img.src = url;
			await img.decode();
			const scale = Math.min(1, 600 / Math.max(img.naturalWidth, img.naturalHeight));
			const canvas = document.createElement('canvas');
			canvas.width = Math.max(1, Math.round(img.naturalWidth * scale));
			canvas.height = Math.max(1, Math.round(img.naturalHeight * scale));
			canvas.getContext('2d')?.drawImage(img, 0, 0, canvas.width, canvas.height);
			// PNG keeps a transparent background; WebP when that's too big.
			const png = canvas.toDataURL('image/png');
			return png.length <= 400_000 ? png : canvas.toDataURL('image/webp', 0.9);
		} finally {
			URL.revokeObjectURL(url);
		}
	}

	async function pick(e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		input.value = '';
		if (!file) return;
		error = null;
		try {
			form.logo = await shrink(file);
		} catch {
			error = "That picture couldn't be read. Try a PNG or JPEG.";
		}
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		saved = false;
		try {
			form = await api.setInvoiceSettings({
				...form,
				payment_days: typedNumber(form.payment_days ?? null)
			});
			opened = $state.snapshot(form);
			saved = true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the invoice settings.';
		} finally {
			busy = false;
		}
	}
</script>

<h2 class="mb-1 font-semibold">Invoices and quotes</h2>
<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
	Your business at the top of each invoice and quote, and a note at the bottom. An order can have a
	note of its own instead.
</p>
{#if loaded}
	<form onsubmit={save} class="grid gap-3 sm:grid-cols-2">
		<div class="sm:col-span-2">
			<span class="field-label">Logo</span>
			<div class="mt-1 flex flex-wrap items-center gap-3">
				{#if form.logo}
					<img
						src={form.logo}
						alt="Your logo"
						class="h-16 max-w-48 rounded-md bg-white object-contain p-1 ring-1 ring-slate-200 dark:ring-line-strong"
					/>
				{/if}
				<label class="btn-outline cursor-pointer">
					{form.logo ? 'Change logo' : 'Choose a logo'}
					<input type="file" accept="image/*" class="sr-only" onchange={pick} />
				</label>
				{#if form.logo}
					<button
						type="button"
						class="text-sm font-medium text-red-700 hover:underline dark:text-red-400"
						onclick={() => (form.logo = null)}
					>
						Remove
					</button>
				{/if}
			</div>
		</div>
		<label class="block">
			<span class="field-label">Business name</span>
			<input bind:value={form.business_name} maxlength="200" class="field mt-1 w-full" />
		</label>
		<label class="block">
			<span class="field-label">Details under it</span>
			<textarea
				bind:value={form.business_details}
				rows="3"
				maxlength="1000"
				placeholder="Address, email, website…"
				class="field mt-1 w-full"></textarea>
		</label>
		<label class="block sm:col-span-2">
			<span class="field-label">Note at the bottom</span>
			<textarea
				bind:value={form.note}
				rows="2"
				maxlength="2000"
				placeholder="We appreciate your business!"
				class="field mt-1 w-full"></textarea>
		</label>
		<label class="block sm:col-span-2">
			<span class="field-label">Days to pay</span>
			<input
				type="number"
				min="0"
				max="365"
				step="1"
				bind:value={form.payment_days}
				placeholder="14"
				class="field mt-1 block w-28"
			/>
			<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
				Each invoice then says when to pay by, counted from the day the order is confirmed. A
				customer can have days of their own. Leave it empty for no date.
			</span>
		</label>
		<div class="flex items-center gap-3 sm:col-span-2">
			<button type="submit" class="btn-primary" disabled={busy}>Save</button>
			{#if saved}<span class="text-sm text-emerald-700 dark:text-emerald-400" role="status">
					Saved
				</span>{/if}
		</div>
	</form>
{/if}
{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
