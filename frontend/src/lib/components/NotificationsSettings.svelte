<script lang="ts">
	import { secretField } from '#lib/autofill.ts';
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { ChannelKind, NotificationChannel, SaveChannel } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { dateTime } from '#lib/util/format.ts';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import { session } from '#lib/state/session.svelte.ts';
	import {
		defaultEvents,
		eventChoices,
		eventSummary,
		toggleEvent
	} from '#lib/util/notifyEvents.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let channels = $state<NotificationChannel[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	let busy = $state<string | null>(null);
	let confirmDelete = $state<string | null>(null);

	// The form: a new channel (editing null) or one being changed.
	let open = $state(false);
	let editing = $state<NotificationChannel | null>(null);
	let form = $state<SaveChannel>(blank());
	let token = $state('');
	let removeToken = $state(false);
	// The channel form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => open && changed({ form, token, removeToken }, opened), 'the channel');

	const isAdmin = $derived(session.user?.is_admin ?? false);
	const choices = $derived(eventChoices(isAdmin, prefs.orders));

	function blank(kind: ChannelKind = 'ntfy'): SaveChannel {
		return {
			kind,
			name: '',
			url: '',
			target: '',
			on_low_stock: true,
			on_print_pending: true,
			on_drying_due: true,
			events: defaultEvents(session.user?.is_admin ?? false, prefs.orders),
			enabled: true
		};
	}

	const KINDS: {
		value: ChannelKind;
		title: string;
		url?: { label: string; placeholder: string };
		target?: { label: string; placeholder: string };
		token?: string;
		help: string;
	}[] = [
		{
			value: 'ntfy',
			title: 'ntfy',
			url: { label: 'Topic address', placeholder: 'https://ntfy.sh/my-rollcall' },
			token: 'Access token (if the topic is protected)',
			help: 'Push to your phone with the free ntfy app: subscribe to the same topic there.'
		},
		{
			value: 'home_assistant',
			title: 'Home Assistant',
			url: { label: 'Home Assistant address', placeholder: 'http://homeassistant.local:8123' },
			target: { label: 'Notify service', placeholder: 'mobile_app_your_phone' },
			token: 'Long-lived access token (from your Home Assistant profile)',
			help: 'Sent through a notify service, like your phone’s companion app. The service is the name after “notify.” under Developer tools › Actions.'
		},
		{
			value: 'email',
			title: 'Email',
			target: { label: 'Email address', placeholder: 'you@example.com' },
			help: 'Sent through the mail server an admin sets under Settings › Email.'
		},
		{
			value: 'webhook',
			title: 'Webhook',
			url: { label: 'Address to POST to', placeholder: 'https://example.com/hooks/rollcall' },
			token: 'Secret (optional)',
			help: 'Gets JSON with event, title, message, items and url, for Node-RED, n8n, Home Assistant or your own script. The docs show the body for each event.'
		},
		{
			value: 'slack',
			title: 'Slack',
			url: { label: 'Incoming webhook address', placeholder: 'https://hooks.slack.com/services/…' },
			help: 'Add an incoming webhook to a channel in your Slack app’s settings, and paste its address. Mattermost and Rocket.Chat webhooks work too.'
		},
		{
			value: 'discord',
			title: 'Discord',
			url: { label: 'Webhook address', placeholder: 'https://discord.com/api/webhooks/…' },
			help: 'In the channel’s settings, Integrations › Webhooks › New Webhook, then Copy Webhook URL.'
		},
		{
			value: 'telegram',
			title: 'Telegram',
			target: { label: 'Chat id', placeholder: '123456789 or @my_channel' },
			token: 'Bot token (from @BotFather)',
			help: 'Make a bot with @BotFather and send it a message. Your chat id is in https://api.telegram.org/bot<token>/getUpdates.'
		},
		{
			value: 'pushover',
			title: 'Pushover',
			target: { label: 'User key', placeholder: 'uQiRzpo4DXghDmr9QzzfQu27cmVRsG' },
			token: 'Application API token',
			help: 'Your user key is on the Pushover dashboard; create an application there for the token.'
		},
		{
			value: 'gotify',
			title: 'Gotify',
			url: { label: 'Gotify address', placeholder: 'http://gotify.local' },
			token: 'Application token',
			help: 'Create an application in Gotify and use its token.'
		}
	];
	const kind = $derived(KINDS.find((k) => k.value === form.kind)!);
	const kindTitle = (k: ChannelKind) => KINDS.find((x) => x.value === k)?.title ?? k;

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	onMount(async () => {
		try {
			channels = await api.notificationChannels();
		} catch (e) {
			error = message(e, 'Could not load notifications.');
		} finally {
			loading = false;
		}
	});

	function pickKind(k: ChannelKind) {
		// A webhook's target says how its secret is used, not where to send.
		if ((form.kind === 'webhook') !== (k === 'webhook')) form.target = '';
		form.kind = k;
	}

	function startNew() {
		editing = null;
		form = blank();
		token = '';
		removeToken = false;
		open = true;
		opened = $state.snapshot({ form, token, removeToken });
		notice = null;
	}

	function startEdit(c: NotificationChannel) {
		editing = c;
		form = {
			kind: c.kind,
			name: c.name,
			url: c.url ?? '',
			target: c.target ?? '',
			on_low_stock: c.on_low_stock,
			on_print_pending: c.on_print_pending,
			on_drying_due: c.on_drying_due,
			events: [...c.events],
			enabled: c.enabled
		};
		token = '';
		removeToken = false;
		open = true;
		opened = $state.snapshot({ form, token, removeToken });
		notice = null;
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = 'form';
		error = null;
		const body: SaveChannel = {
			...form,
			name: form.name.trim() || kind.title,
			url: kind.url ? form.url : null,
			// A webhook keeps how its secret is used here.
			target:
				form.kind === 'webhook'
					? form.target === 'hmac'
						? 'hmac'
						: null
					: kind.target
						? form.target
						: null,
			...(removeToken ? { token: '' } : token.trim() ? { token: token.trim() } : {})
		};
		try {
			if (editing) {
				const updated = await api.updateChannel(editing.id, body);
				channels = channels.map((c) => (c.id === updated.id ? updated : c));
				notice = `Saved ${updated.name}.`;
			} else {
				const created = await api.createChannel(body);
				channels = [...channels, created];
				notice = `Added ${created.name}. Send a test to check it arrives.`;
			}
			open = false;
		} catch (err) {
			error = message(err, 'Could not save.');
		} finally {
			busy = null;
		}
	}

	async function test(c: NotificationChannel) {
		busy = c.id;
		error = null;
		notice = null;
		try {
			const updated = await api.testChannel(c.id);
			channels = channels.map((x) => (x.id === updated.id ? updated : x));
			notice = `Sent a test to ${c.name}.`;
		} catch (err) {
			error = message(err, 'The test failed.');
			channels = await api.notificationChannels().catch(() => channels);
		} finally {
			busy = null;
		}
	}

	async function remove(c: NotificationChannel) {
		busy = c.id;
		try {
			await api.deleteChannel(c.id);
			channels = channels.filter((x) => x.id !== c.id);
		} catch (err) {
			error = message(err, 'Could not delete.');
		} finally {
			busy = null;
			confirmDelete = null;
		}
	}

	const small =
		'rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-slate-900 disabled:opacity-50 dark:text-slate-400 dark:hover:text-white';
</script>

<div class="mb-2 flex flex-wrap items-center justify-between gap-2">
	<h2 class="font-semibold">Notifications</h2>
	{#if !open}
		<button type="button" onclick={startNew} class="btn-add">+ Add</button>
	{/if}
</div>
<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
	Hear about it when a spool runs low, a print waits for you, a printer stops answering, a spool
	sits in damp air, and more. Pick what each place is told. Each thing is sent once, and again only
	after it clears and comes back.
</p>

{#if error}
	<Notice kind="error" class="mb-3">
		{error}
	</Notice>
{/if}
{#if notice}
	<Notice kind="success" class="mb-3">
		{notice}
	</Notice>
{/if}

{#if open}
	<form
		onsubmit={save}
		class="mb-3 space-y-3 rounded-xl bg-slate-50 p-3 ring-1 ring-slate-200 dark:bg-slate-800/50 dark:ring-line-strong"
	>
		<fieldset>
			<legend class="field-label">Send with</legend>
			<div class="mt-1 flex flex-wrap gap-1">
				{#each KINDS as k (k.value)}
					<button
						type="button"
						aria-pressed={form.kind === k.value}
						onclick={() => pickKind(k.value)}
						class="pill-tab {form.kind === k.value ? 'pill-tab-on' : ''}"
					>
						{k.title}
					</button>
				{/each}
			</div>
			<p class="mt-1.5 text-xs text-slate-500 dark:text-slate-400">{kind.help}</p>
		</fieldset>
		<div class="grid gap-3 sm:grid-cols-2">
			<label>
				<span class="field-label">Name</span>
				<input
					class="field mt-1 w-full"
					bind:value={form.name}
					placeholder={kind.title}
					maxlength="200"
				/>
			</label>
			{#if kind.url}
				<label>
					<span class="field-label">{kind.url.label}</span>
					<input
						class="field mt-1 w-full"
						type="url"
						required
						bind:value={form.url}
						placeholder={kind.url.placeholder}
					/>
				</label>
			{/if}
			{#if kind.target}
				<label>
					<span class="field-label">{kind.target.label}</span>
					<input
						class="field mt-1 w-full"
						type={form.kind === 'email' ? 'email' : 'text'}
						required
						bind:value={form.target}
						placeholder={kind.target.placeholder}
					/>
				</label>
			{/if}
			{#if kind.token}
				<label>
					<span class="field-label">{kind.token}</span>
					<input
						class="field mt-1 w-full"
						type="password"
						{...secretField}
						bind:value={token}
						disabled={removeToken}
						placeholder={editing?.token_set ? 'Saved; type to replace' : ''}
					/>
					{#if editing?.token_set}
						<span class="mt-1 flex items-center gap-2 text-xs text-slate-600 dark:text-slate-300">
							<input type="checkbox" class="size-4 accent-accent-600" bind:checked={removeToken} />
							Remove the saved token
						</span>
					{/if}
				</label>
			{/if}
			{#if form.kind === 'webhook'}
				<label>
					<span class="field-label">Use the secret to</span>
					<select class="field mt-1 w-full" bind:value={form.target}>
						<option value="">Send it as a bearer token</option>
						<option value="hmac">Sign the body (HMAC-SHA256)</option>
					</select>
					<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
						{form.target === 'hmac'
							? 'The signature is in the X-Rollcall-Signature header, so the receiver can check the message is from Rollcall. The secret itself is never sent.'
							: 'Sent in the Authorization header.'}
					</span>
				</label>
			{/if}
		</div>
		<fieldset aria-labelledby="{uid}-notify-events" class="text-sm">
			<legend class="field-label mb-1">
				<span class="inline-flex items-center gap-1">
					<span id="{uid}-notify-events">Tell me about</span>
					<Help id="notify.events" label="Tell me about" />
				</span>
			</legend>
			<div class="grid gap-x-4 gap-y-1.5 sm:grid-cols-2">
				<label class="flex items-center gap-2">
					<input
						type="checkbox"
						class="size-4 shrink-0 accent-accent-600"
						bind:checked={form.on_low_stock}
					/>
					Low stock, and filaments to reorder
				</label>
				<label class="flex items-center gap-2">
					<input
						type="checkbox"
						class="size-4 shrink-0 accent-accent-600"
						bind:checked={form.on_print_pending}
					/>
					Prints that need a spool or grams
				</label>
				<label class="flex items-center gap-2">
					<input
						type="checkbox"
						class="size-4 shrink-0 accent-accent-600"
						bind:checked={form.on_drying_due}
					/>
					Drying due
				</label>
				{#each choices as c (c.key)}
					<label class="flex items-start gap-2">
						<input
							type="checkbox"
							class="mt-0.5 size-4 shrink-0 accent-accent-600"
							checked={(form.events ?? []).includes(c.key)}
							onchange={(e) =>
								(form.events = toggleEvent(form.events ?? [], c.key, e.currentTarget.checked))}
						/>
						<span>
							{c.label}
							{#if c.hint}
								<span class="block text-xs text-slate-500 dark:text-slate-400">{c.hint}</span>
							{/if}
						</span>
					</label>
				{/each}
			</div>
		</fieldset>
		<label class="flex items-center gap-2 text-sm">
			<input type="checkbox" class="size-4 accent-accent-600" bind:checked={form.enabled} />
			On
		</label>
		<div class="flex gap-2">
			<button type="submit" disabled={busy === 'form'} class="btn-primary">
				{editing ? 'Save' : 'Add'}
			</button>
			<button
				type="button"
				onclick={() => (open = false)}
				class="btn-outline px-4 py-2 font-semibold"
			>
				Cancel
			</button>
		</div>
	</form>
{/if}

{#if loading}
	<p class="text-sm text-slate-500 dark:text-slate-400">Loading…</p>
{:else if !channels.length && !open}
	<p class="text-sm text-slate-500 dark:text-slate-400">
		None yet. Add ntfy, Home Assistant, email, Slack, Discord, Telegram, Pushover, Gotify or a
		webhook.
	</p>
{:else}
	<ul class="divide-y divide-slate-200 dark:divide-line-soft">
		{#each channels as c (c.id)}
			<li class="flex flex-wrap items-start justify-between gap-2 py-2.5">
				<div class="min-w-0">
					<p class="font-medium">
						{c.name}
						<span class="text-xs font-normal text-slate-500 dark:text-slate-400">
							· {kindTitle(c.kind)}{c.enabled ? '' : ' · off'}
						</span>
					</p>
					<p class="text-xs text-slate-500 dark:text-slate-400">
						About {eventSummary(c, isAdmin, prefs.orders)}
					</p>
					{#if c.last_error}
						<p class="text-xs text-red-700 dark:text-red-400">Last try failed: {c.last_error}</p>
					{:else if c.last_sent_at}
						<p class="text-xs text-slate-500 dark:text-slate-400">
							Last sent {dateTime(c.last_sent_at)}
						</p>
					{/if}
				</div>
				{#if confirmDelete === c.id}
					<ConfirmInline
						message="Delete {c.name}?"
						busy={busy === c.id}
						onconfirm={() => remove(c)}
						oncancel={() => (confirmDelete = null)}
					/>
				{:else}
					<div class="flex flex-wrap gap-1">
						<button type="button" class={small} disabled={busy === c.id} onclick={() => test(c)}>
							{busy === c.id ? 'Sending…' : 'Send test'}
						</button>
						<button type="button" class={small} onclick={() => startEdit(c)}>Edit</button>
						<button
							type="button"
							class="{small} hover:text-red-600 dark:hover:text-red-400"
							onclick={() => (confirmDelete = c.id)}
						>
							Delete…
						</button>
					</div>
				{/if}
			</li>
		{/each}
	</ul>
{/if}
