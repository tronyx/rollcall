<script lang="ts">
	// Emails an order's customer, in a pop-up: its invoice or quote as a PDF
	// with a message, a reminder to pay, or that it has shipped or is ready.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import Modal from '#lib/components/Modal.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		Customer,
		EmailKind,
		InvoiceEmailSettings,
		InvoiceSettings,
		Order,
		PaymentMethod,
		TaxSettings
	} from '#lib/api/types.ts';
	import { emailTemplate, fillTemplate } from '#lib/util/invoiceEmail.ts';
	import { invoiceFileName, invoiceKind, invoicePdf, pdfBase64 } from '#lib/util/invoicePdf.ts';
	import { session } from '#lib/state/session.svelte.ts';
	import { resolve } from '$app/paths';

	let {
		open = $bindable(false),
		order,
		about = 'invoice',
		onsent
	}: {
		open: boolean;
		order: Order;
		about?: EmailKind;
		/** With the order as it is now, its history noting the email. */
		onsent?: (order: Order) => void;
	} = $props();

	let customer = $state<Customer | null>(null);
	let brand = $state<InvoiceSettings>({});
	let methods = $state<PaymentMethod[]>([]);
	let mail = $state<InvoiceEmailSettings | null>(null);
	let to = $state('');
	let subject = $state('');
	let message = $state('');
	let attach = $state(true);
	let error = $state<string | null>(null);
	let busy = $state(false);
	/** The shop's tax ID and country, for the PDF's tax lines. */
	let tax = $state<TaxSettings | null>(null);

	const kind = $derived(invoiceKind(order));
	/** The invoice goes with it, unless it's about how the order's doing. */
	const withPdf = $derived(about === 'invoice' || about === 'reminder');
	const title = $derived(
		{
			invoice: `Email the ${kind.toLowerCase()}`,
			reminder: 'Remind them to pay',
			shipped: 'Tell them it has shipped',
			pickup: 'Tell them it’s ready for pickup'
		}[about]
	);
	// The email goes out through the admin's mail account: a member sends it
	// only to the customer's saved address.
	const admin = $derived(!!session.user?.is_admin);
	const noAddress = $derived(!admin && !customer?.email);

	$effect(() => {
		if (!open) return;
		error = null;
		mail = null;
		opened = null;
		attach = withPdf;
		load(order, about);
	});

	// The email as it was filled in, to tell whether it's been changed.
	let opened: unknown = null;
	unsaved(() => open && changed({ to, subject, message }, opened), 'the email');

	async function load(o: Order, what: EmailKind) {
		try {
			const [c, b, m, s, t] = await Promise.all([
				o.customer_id ? api.customer(o.customer_id).catch(() => null) : null,
				api.invoiceSettings().catch(() => ({}) as InvoiceSettings),
				api.paymentMethods().catch(() => []),
				api.invoiceEmailSettings(),
				api.taxSettings().catch(() => null)
			]);
			customer = c;
			tax = t;
			brand = b;
			methods = m;
			to = c?.email ?? '';
			const start = emailTemplate(what, s);
			subject = fillTemplate(start.subject, o, c, b, m);
			message = fillTemplate(start.message, o, c, b, m);
			mail = s;
			opened = { to, subject, message };
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not get the email ready.';
		}
	}

	async function pdf() {
		return invoicePdf({ order, brand, methods, tax });
	}

	async function preview() {
		error = null;
		try {
			(await pdf()).save(invoiceFileName(order));
		} catch {
			error = "The PDF couldn't be made.";
		}
	}

	async function send(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			const file = attach ? pdfBase64(await pdf()) : null;
			const sent = await api.emailInvoice(order.id, {
				to: to.trim(),
				subject: subject.trim(),
				text: message,
				pdf: file,
				pdf_name: attach ? invoiceFileName(order) : null,
				kind: about
			});
			open = false;
			onsent?.(sent);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'The email could not be sent.';
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open {title} width="xl">
	{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}
	{#if !mail}
		{#if !error}<p class="py-6 text-center text-sm text-slate-500 dark:text-slate-400">
				Getting it ready…
			</p>{/if}
	{:else if !mail.server_ready}
		<Notice kind="warning">
			{#if session.user?.is_admin}
				There's no mail server yet. Set one under
				<a href={resolve('/settings') + '#email'} class="link-action">Settings › Email</a>, then
				come back.
			{:else}
				There's no mail server yet. Ask an admin to set one under Settings › Email.
			{/if}
		</Notice>
	{:else}
		<form onsubmit={send} class="grid gap-3">
			<label class="block">
				<span class="field-label">To *</span>
				<input
					type="email"
					bind:value={to}
					required
					readonly={!admin}
					class="field mt-1 w-full"
					class:opacity-80={!admin}
				/>
				{#if !customer}
					{#if !admin}
						<span class="mt-1 block text-xs text-slate-600 dark:text-slate-300">
							Pick a customer with an email address on the order first.
						</span>
					{/if}
				{:else if !customer.email}
					<span class="mt-1 block text-xs text-slate-600 dark:text-slate-300">
						{customer.name} has no email address saved. Add one on the Customers page{admin
							? ' to have it filled in'
							: ' to send it'}.
					</span>
				{:else if !admin}
					<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
						It goes to the customer's saved address. Change it on the Customers page.
					</span>
				{/if}
			</label>
			<label class="block">
				<span class="field-label">Subject *</span>
				<input bind:value={subject} required maxlength="300" class="field mt-1 w-full" />
			</label>
			<label class="block">
				<span class="field-label">Message</span>
				<textarea bind:value={message} rows="7" class="field mt-1 w-full"></textarea>
			</label>
			{#if withPdf}<div class="flex flex-wrap items-center justify-between gap-2">
					<label class="flex items-center gap-2 text-sm">
						<input type="checkbox" class="size-4 accent-accent-600" bind:checked={attach} />
						Attach the {kind.toLowerCase()} as a PDF
					</label>
					<button type="button" class="link-action text-sm" onclick={preview}>
						Download the PDF to check it
					</button>
				</div>{/if}
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Sent from {mail.sent_from}{brand.business_name
					? ` as ${brand.business_name}`
					: ''}{mail.reply_to ? `; replies go to ${mail.reply_to}` : ''}.
			</p>
			<div class="flex gap-2">
				<button type="submit" class="btn-primary" disabled={busy || noAddress}>
					{busy ? 'Sending…' : 'Send'}
				</button>
				<button type="button" class="btn-outline" onclick={() => (open = false)}>Cancel</button>
			</div>
		</form>
	{/if}
</Modal>
