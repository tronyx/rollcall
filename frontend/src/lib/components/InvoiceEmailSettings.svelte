<script lang="ts">
	// How this account's invoices and quotes are emailed to customers: where
	// replies go, and the subject and message an email starts with.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { InvoiceEmailSettings } from '#lib/api/types.ts';
	import {
		DEFAULT_MESSAGE,
		DEFAULT_REMINDER,
		DEFAULT_REMINDER_SUBJECT,
		DEFAULT_SUBJECT,
		PLACEHOLDERS
	} from '#lib/util/invoiceEmail.ts';
	import { session } from '#lib/state/session.svelte.ts';
	import { onMount } from 'svelte';

	let form = $state<InvoiceEmailSettings>({});
	let loaded = $state(false);
	let busy = $state(false);
	let saved = $state(false);
	let error = $state<string | null>(null);
	// The settings as last loaded or saved.
	let opened: unknown = null;
	unsaved(() => changed(form, opened), 'the invoice email');

	onMount(async () => {
		try {
			form = await api.invoiceEmailSettings();
			opened = $state.snapshot(form);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the email settings.';
		} finally {
			loaded = true;
		}
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		saved = false;
		try {
			form = await api.setInvoiceEmailSettings(form);
			opened = $state.snapshot(form);
			saved = true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the email settings.';
		} finally {
			busy = false;
		}
	}
</script>

<h2 class="mb-1 font-semibold">Invoice emails</h2>
<p class="mb-3 text-xs text-slate-500 dark:text-slate-400">
	<strong>Email</strong> on an order sends its invoice or quote to the customer as a PDF, with this
	message.
	<strong>Remind</strong> asks for what's left to pay. Nothing is sent until you press Send. Empty boxes
	use the text shown in them.
</p>
{#if loaded}
	{#if !form.server_ready}
		<p class="mb-3 text-sm text-amber-800 dark:text-amber-300" role="status">
			{#if session.user?.is_admin}
				There's no mail server yet. Set one under <a href="#email" class="link-action">
					Settings › Email
				</a>.
			{:else}
				There's no mail server yet. An admin sets one under Settings › Email.
			{/if}
		</p>
	{:else if form.sent_from}
		<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
			Sent from <span class="font-medium">{form.sent_from}</span>, with your business name.
		</p>
	{/if}
	<form onsubmit={save} class="grid gap-3 sm:grid-cols-2">
		<label class="block sm:col-span-2">
			<span class="field-label">Replies go to</span>
			<input
				type="email"
				bind:value={form.reply_to}
				maxlength="320"
				placeholder="you@example.com"
				class="field mt-1 w-full"
			/>
			<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
				Your own address, so a customer's reply reaches you. Empty, replies go to the address it's
				sent from.
			</span>
		</label>
		<label class="block sm:col-span-2">
			<span class="field-label">Subject</span>
			<input
				bind:value={form.subject}
				maxlength="300"
				placeholder={DEFAULT_SUBJECT}
				class="field mt-1 w-full"
			/>
		</label>
		<label class="block sm:col-span-2">
			<span class="field-label">Message</span>
			<textarea
				bind:value={form.message}
				rows="6"
				maxlength="5000"
				placeholder={DEFAULT_MESSAGE}
				class="field mt-1 w-full"></textarea>
		</label>
		<label class="block sm:col-span-2">
			<span class="field-label">Reminder's subject</span>
			<input
				bind:value={form.reminder_subject}
				maxlength="300"
				placeholder={DEFAULT_REMINDER_SUBJECT}
				class="field mt-1 w-full"
			/>
		</label>
		<label class="block sm:col-span-2">
			<span class="field-label">Reminder's message</span>
			<textarea
				bind:value={form.reminder_message}
				rows="8"
				maxlength="5000"
				placeholder={DEFAULT_REMINDER}
				class="field mt-1 w-full"></textarea>
		</label>
		<details class="text-xs text-slate-600 sm:col-span-2 dark:text-slate-300">
			<summary class="cursor-pointer font-medium">What fills in</summary>
			<ul class="mt-1 space-y-0.5">
				{#each PLACEHOLDERS as [key, what] (key)}
					<li><code>{key}</code>: {what}</li>
				{/each}
			</ul>
		</details>
		<div class="flex items-center gap-3 sm:col-span-2">
			<button type="submit" class="btn-primary" disabled={busy}>Save</button>
			{#if saved}<span class="text-sm text-emerald-700 dark:text-emerald-400" role="status">
					Saved
				</span>{/if}
		</div>
	</form>
{/if}
{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
