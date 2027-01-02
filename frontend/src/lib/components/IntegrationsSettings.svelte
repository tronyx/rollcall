<script lang="ts">
	import { notSignIn, secretField } from '#lib/autofill.ts';
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Integrations, SaveIntegrations } from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { onMount, untrack } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	/** Which part of the server's settings: the mail server or Home Assistant. */
	let { part }: { part: 'email' | 'home-assistant' } = $props();

	let saved = $state<Integrations | null>(null);
	let form = $state<SaveIntegrations | null>(null);
	let smtpPassword = $state('');
	let mqttPassword = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	let testTo = $state('');
	let testing = $state(false);
	let testResult = $state<{ ok: boolean; text: string } | null>(null);

	async function sendTest(e: SubmitEvent) {
		e.preventDefault();
		testing = true;
		testResult = null;
		try {
			await api.testEmail(testTo.trim());
			testResult = { ok: true, text: `Sent. Check ${testTo.trim()}'s inbox.` };
		} catch (err) {
			testResult = {
				ok: false,
				text: err instanceof ApiError ? err.message : 'The test email could not be sent.'
			};
		} finally {
			testing = false;
		}
	}

	// The form as last loaded or saved, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(
		() => changed({ form, smtpPassword, mqttPassword }, opened),
		untrack(() => (part === 'email' ? 'the email settings' : 'the Home Assistant settings'))
	);

	function show(i: Integrations) {
		saved = i;
		form = {
			smtp_host: i.smtp_host,
			smtp_port: i.smtp_port,
			smtp_security: i.smtp_security,
			smtp_username: i.smtp_username,
			smtp_from: i.smtp_from,
			mqtt_enabled: i.mqtt_enabled,
			mqtt_host: i.mqtt_host,
			mqtt_port: i.mqtt_port,
			mqtt_username: i.mqtt_username,
			mqtt_prefix: i.mqtt_prefix,
			mqtt_tls: i.mqtt_tls,
			mqtt_ca: i.mqtt_ca ?? ''
		};
		smtpPassword = '';
		mqttPassword = '';
		opened = { form: $state.snapshot(form), smtpPassword: '', mqttPassword: '' };
	}

	async function refresh() {
		try {
			const i = await api.integrations();
			// Only the status: what's being typed stays.
			if (saved)
				saved = {
					...saved,
					mqtt_status: i.mqtt_status,
					secrets_encrypted: i.secrets_encrypted,
					secrets_key: i.secrets_key,
					secrets_key_file: i.secrets_key_file,
					secrets_unreadable: i.secrets_unreadable
				};
			else show(i);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load these settings.';
		}
	}

	onMount(() => {
		refresh();
		// The broker takes a moment; check how it went.
		const t = setInterval(() => {
			if (saved?.mqtt_status === 'connecting') refresh();
		}, 2000);
		const stop = onLiveChange(['admin'], refresh);
		return () => {
			clearInterval(t);
			stop();
		};
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form) return;
		busy = true;
		error = null;
		notice = null;
		try {
			show(
				await api.saveIntegrations({
					...form,
					smtp_port: form.smtp_port || null,
					mqtt_port: form.mqtt_port || null,
					// An empty box takes the saved certificate out.
					mqtt_ca: form.mqtt_ca ?? '',
					...(smtpPassword ? { smtp_password: smtpPassword } : {}),
					...(mqttPassword ? { mqtt_password: mqttPassword } : {})
				})
			);
			notice = 'Saved.';
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save.';
		} finally {
			busy = false;
		}
	}

	const status = $derived.by(() => {
		const s = saved?.mqtt_status ?? 'off';
		if (s === 'connected')
			return { text: 'Connected', tone: 'text-emerald-700 dark:text-emerald-400' };
		if (s === 'connecting')
			return { text: 'Connecting…', tone: 'text-slate-600 dark:text-slate-300' };
		if (s === 'off') return { text: 'Off', tone: 'text-slate-500 dark:text-slate-400' };
		return {
			text: `Not connected: ${s.replace(/^error: /, '')}`,
			tone: 'text-red-700 dark:text-red-400'
		};
	});
</script>

{#if part === 'email'}
	<h2 class="mb-1 font-semibold">Email</h2>
	<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
		For everyone on this server: the mail server that email notifications and emailed invoices go
		through.
	</p>
{:else}
	<h2 class="mb-1 font-semibold">Home Assistant</h2>
	<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
		For everyone on this server: the MQTT broker that gives Home Assistant a sensor for each account
		and each open spool.
	</p>
{/if}

{#if error}
	<Notice kind="error" class="mb-3">
		{error}
	</Notice>
{/if}

{#if form && saved}
	{#if saved.secrets_key === 'missing'}
		<Notice kind="error" class="mb-3">
			The key Rollcall made for saved passwords and tokens, <code>{saved.secrets_key_file}</code>,
			is missing, so {saved.secrets_unreadable === 1
				? 'one of them'
				: `${saved.secrets_unreadable} of them`} can't be read. Rollcall didn't make a new key, so nothing
			is lost yet: put the file back from a copy of that folder and restart Rollcall, or set what was
			in it as <code>SECRET_KEY_OLD</code>. Otherwise type them in again, here, under Notifications,
			AI and each printer's connection. Until then, ones you type in are kept as they are. In
			Docker, give <code>/app/data</code> a volume of its own so the key outlives the container.
		</Notice>
	{:else if saved.secrets_unreadable > 0}
		<Notice kind="warning" class="mb-3">
			{saved.secrets_unreadable === 1
				? 'One saved password or token'
				: `${saved.secrets_unreadable} saved passwords and tokens`} can't be read, because this server's
			<code>SECRET_KEY</code> is missing or not the one they were saved with. Start Rollcall with the
			old key again, or type them in again here, under Notifications, AI and each printer's connection.
		</Notice>
	{/if}
	<form onsubmit={save} class="space-y-5">
		{#if part === 'email'}<fieldset class="grid gap-3 sm:grid-cols-3">
				<legend class="mb-2 text-sm font-semibold">Mail server (SMTP)</legend>
				<label class="sm:col-span-2">
					<span class="field-label">Host</span>
					<input
						class="field mt-1 w-full"
						bind:value={form.smtp_host}
						placeholder="smtp.example.com"
					/>
				</label>
				<label>
					<span class="field-label">Port</span>
					<input
						class="field mt-1 w-full"
						type="number"
						min="1"
						max="65535"
						bind:value={form.smtp_port}
						placeholder={form.smtp_security === 'tls'
							? '465'
							: form.smtp_security === 'none'
								? '25'
								: '587'}
					/>
				</label>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-email-security" class="field-label">Security</label>
						<Help id="email.security" label="Security" />
					</span>
					<select
						id="{uid}-email-security"
						class="field mt-1 w-full"
						bind:value={form.smtp_security}
					>
						<option value="starttls">STARTTLS</option>
						<option value="tls">TLS</option>
						<option value="none">None (not encrypted)</option>
					</select>
				</div>
				<label>
					<span class="field-label">Username</span>
					<input class="field mt-1 w-full" bind:value={form.smtp_username} {...notSignIn} />
				</label>
				<label>
					<span class="field-label">Password</span>
					<input
						class="field mt-1 w-full"
						type="password"
						{...secretField}
						bind:value={smtpPassword}
						placeholder={saved.smtp_password_set ? 'Saved; type to replace' : ''}
					/>
				</label>
				<div class="sm:col-span-3">
					<span class="flex items-center gap-1">
						<label for="{uid}-email-from" class="field-label">Send from</label>
						<Help id="email.from" label="Send from" />
					</span>
					<input
						id="{uid}-email-from"
						class="field mt-1 w-full"
						bind:value={form.smtp_from}
						placeholder="Rollcall <rollcall@example.com>"
					/>
				</div>
				{#if form.smtp_security === 'none'}
					<Notice kind="warning" class="sm:col-span-3">
						With no security, mail and the password above cross the network as plain text that
						others on the way can read. Only pick this for a relay on this machine or your own
						network.
					</Notice>
				{/if}
			</fieldset>
		{:else}
			<fieldset class="grid gap-3 sm:grid-cols-3">
				<legend class="mb-2 text-sm font-semibold">Home Assistant sensors (MQTT)</legend>
				<label class="flex items-center gap-2 text-sm sm:col-span-3">
					<input
						type="checkbox"
						class="size-4 accent-accent-600"
						bind:checked={form.mqtt_enabled}
					/>
					Publish sensors to an MQTT broker
					<span class="text-xs font-medium {status.tone}" role="status">· {status.text}</span>
				</label>
				{#if form.mqtt_enabled}
					<label class="sm:col-span-2">
						<span class="field-label">Broker host</span>
						<input
							class="field mt-1 w-full"
							required
							bind:value={form.mqtt_host}
							placeholder="homeassistant.local"
						/>
					</label>
					<label>
						<span class="field-label">Port</span>
						<input
							class="field mt-1 w-full"
							type="number"
							min="1"
							max="65535"
							bind:value={form.mqtt_port}
							placeholder={form.mqtt_tls === 'off' ? '1883' : '8883'}
						/>
					</label>
					<div class="sm:col-span-3">
						<span class="flex items-center gap-1">
							<label for="{uid}-mqtt-tls" class="field-label">Encryption (TLS)</label>
							<Help id="mqtt.tls" label="Encryption (TLS)" />
						</span>
						<select id="{uid}-mqtt-tls" class="field mt-1 w-full" bind:value={form.mqtt_tls}>
							<option value="off">Off</option>
							<option value="on">On</option>
							<option value="insecure">
								On, without checking the broker's certificate (not safe)
							</option>
						</select>
					</div>
					{#if form.mqtt_tls === 'off'}
						<p class="text-xs text-slate-500 dark:text-slate-400 sm:col-span-3">
							Without encryption the username, password and everything published cross the network
							as plain text. Fine on one machine or a network you trust.
						</p>
					{:else if form.mqtt_tls === 'insecure'}
						<Notice kind="warning" class="sm:col-span-3">
							The link is encrypted, but Rollcall takes any certificate, so someone on the network
							could pose as your broker and read the password. Better: turn checking on and paste
							the broker's certificate authority below.
						</Notice>
					{:else}
						<label class="sm:col-span-3">
							<span class="field-label">Certificate authority (PEM, optional)</span>
							<textarea
								class="field mt-1 w-full font-mono text-xs"
								rows="4"
								spellcheck="false"
								bind:value={form.mqtt_ca}
								placeholder="-----BEGIN CERTIFICATE-----"></textarea>
							<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
								Only for a broker with a certificate of your own making. Leave empty for one from a
								public authority, like Let's Encrypt.
							</span>
						</label>
					{/if}
					<label>
						<span class="field-label">Username</span>
						<input class="field mt-1 w-full" bind:value={form.mqtt_username} {...notSignIn} />
					</label>
					<label>
						<span class="field-label">Password</span>
						<input
							class="field mt-1 w-full"
							type="password"
							{...secretField}
							bind:value={mqttPassword}
							placeholder={saved.mqtt_password_set ? 'Saved; type to replace' : ''}
						/>
					</label>
					<div>
						<span class="flex items-center gap-1">
							<label for="{uid}-mqtt-prefix" class="field-label">Discovery prefix</label>
							<Help id="mqtt.prefix" label="Discovery prefix" />
						</span>
						<input
							id="{uid}-mqtt-prefix"
							class="field mt-1 w-full"
							bind:value={form.mqtt_prefix}
							placeholder="homeassistant"
						/>
					</div>
					<p class="text-xs text-slate-500 dark:text-slate-400 sm:col-span-3">
						With the Mosquitto add-on, use your Home Assistant's address, port 1883, and a Home
						Assistant user. The sensors show up under Settings › Devices › MQTT as “Rollcall” and
						each account's name, and turn unavailable while Rollcall is away. Each account can also
						have humidity sensors and scales read from the broker, under Notifications.
					</p>
				{/if}
			</fieldset>
		{/if}

		<div class="flex items-center gap-3">
			<button type="submit" disabled={busy} class="btn-primary"> Save </button>
			{#if notice}
				<span class="text-sm text-emerald-700 dark:text-emerald-400" role="status">{notice}</span>
			{/if}
		</div>
		<p class="text-xs text-slate-500 dark:text-slate-400">
			{#if saved.secrets_key === 'generated'}
				The passwords and tokens saved here, for notifications, AI and printers, are encrypted in
				the database with a key Rollcall made in <code>{saved.secrets_key_file}</code>. Anyone with
				a copy of that folder can read them too. For more protection, keep a key somewhere else,
				such as a Docker secret, and point <code>SECRET_KEY_FILE</code> at it: Rollcall moves them to
				it when it starts.
			{:else if saved.secrets_encrypted}
				The passwords and tokens saved here, for notifications, AI and printers, are encrypted in
				the database with this server’s <code>SECRET_KEY</code>.
			{:else}
				The passwords and tokens saved here are kept in the database as they are. Set
				<code>SECRET_KEY</code> on the server to encrypt them.
			{/if}
		</p>
	</form>
{/if}

{#if form && saved && part === 'email'}
	<form onsubmit={sendTest} class="mt-6 border-t border-line-soft pt-4">
		<h3 class="text-sm font-semibold">Send a test email</h3>
		<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
			Uses the saved settings, so save any changes first.
		</p>
		<div class="mt-2 flex flex-wrap items-end gap-2">
			<label class="min-w-56 flex-1">
				<span class="field-label">To</span>
				<input
					class="field mt-1 w-full"
					type="email"
					required
					bind:value={testTo}
					placeholder="you@example.com"
				/>
			</label>
			<button type="submit" class="btn-outline" disabled={testing || !saved.smtp_host}>
				{testing ? 'Sending…' : 'Send test'}
			</button>
		</div>
		{#if testResult}
			<p
				class="mt-2 text-sm {testResult.ok
					? 'text-emerald-700 dark:text-emerald-400'
					: 'text-red-700 dark:text-red-400'}"
				role="status"
			>
				{testResult.text}
			</p>
		{/if}
	</form>
{/if}
