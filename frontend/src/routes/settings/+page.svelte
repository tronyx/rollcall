<script lang="ts">
	import { applyPrefs } from '#lib/state/prefs.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { AppSettings, Location } from '#lib/api/types.ts';
	import AppearanceSettings from '#lib/components/AppearanceSettings.svelte';
	import AccountSettings from '#lib/components/AccountSettings.svelte';
	import AssistantsSettings from '#lib/components/AssistantsSettings.svelte';
	import AiSettingsSection from '#lib/components/AiSettingsSection.svelte';
	import BackupsSettings from '#lib/components/BackupsSettings.svelte';
	import CustomFieldsSettings from '#lib/components/CustomFieldsSettings.svelte';
	import IntegrationsSettings from '#lib/components/IntegrationsSettings.svelte';
	import LocationsSettings from '#lib/components/LocationsSettings.svelte';
	import NotificationsSettings from '#lib/components/NotificationsSettings.svelte';
	import SpoolCsvSettings from '#lib/components/SpoolCsvSettings.svelte';
	import MaterialsSettings from '#lib/components/MaterialsSettings.svelte';
	import ReusableSpoolsSettings from '#lib/components/ReusableSpoolsSettings.svelte';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';
	import UsersSettings from '#lib/components/UsersSettings.svelte';
	import { session, viewOnly } from '#lib/state/session.svelte.ts';
	import MqttSensorsSettings from '#lib/components/MqttSensorsSettings.svelte';
	import ReorderSettings from '#lib/components/ReorderSettings.svelte';
	import { onMount } from 'svelte';

	let settings = $state<AppSettings | null>(null);
	let locations = $state<Location[]>([]);
	let loadError = $state<string | null>(null);
	let saving = $state(false);
	let saved = $state(false);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			[settings, locations] = await Promise.all([api.settings(), api.locations()]);
		} catch (e) {
			loadError = e instanceof ApiError ? e.message : 'Could not load the settings.';
		}
	});

	async function saveGeneral(e: SubmitEvent) {
		e.preventDefault();
		if (!settings) return;
		saving = true;
		saved = false;
		error = null;
		try {
			settings = await api.updateSettings({
				low_stock_threshold_g: Number(settings.low_stock_threshold_g) || 0,
				default_currency: settings.default_currency,
				// An empty field leaves power out of print costs.
				electricity_rate:
					settings.electricity_rate === null || String(settings.electricity_rate).trim() === ''
						? null
						: Number(settings.electricity_rate),
				// An empty field tells about no humidity.
				humidity_alert_pct:
					settings.humidity_alert_pct === null || String(settings.humidity_alert_pct).trim() === ''
						? null
						: Number(settings.humidity_alert_pct),
				quick_deduct_1_g: Number(settings.quick_deduct_1_g) || null,
				quick_deduct_2_g: Number(settings.quick_deduct_2_g) || null
			});
			applyPrefs(settings);
			saved = true;
		} catch (err) {
			error =
				err instanceof ApiError && err.status === 422
					? 'Use a threshold of 0 or more, a three-letter currency code such as USD, an electricity rate of 0 or more, and a humidity limit from 0 to 100.'
					: err instanceof ApiError
						? err.message
						: 'Could not save.';
		} finally {
			saving = false;
		}
	}

	const card =
		'rounded-2xl bg-white p-4 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800';
	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';

	// One section shows at a time, picked from the menu; the address keeps it
	// (#notifications), so links and the back button land on it.
	type Section = { id: string; label: string; icon: IconName };
	const mine: Section[] = [
		{ id: 'general', label: 'General', icon: 'toggle' },
		{ id: 'appearance', label: 'Appearance', icon: 'palette' },
		{ id: 'locations', label: 'Locations', icon: 'pin' },
		{ id: 'account', label: 'Your account', icon: 'user' },
		{ id: 'notifications', label: 'Notifications', icon: 'bell' },
		{ id: 'assistants', label: 'AI assistants', icon: 'bot' },
		{ id: 'custom-fields', label: 'Custom fields', icon: 'fields' },
		{ id: 'spreadsheet', label: 'Spreadsheet', icon: 'sheet' }
	];
	const server: Section[] = [
		{ id: 'accounts', label: 'Accounts', icon: 'users' },
		{ id: 'materials', label: 'Materials', icon: 'flask' },
		{ id: 'reusable-spools', label: 'Reusable spools', icon: 'spool' },
		{ id: 'backups', label: 'Backups', icon: 'archive' },
		{ id: 'ai', label: 'AI', icon: 'sparkle' },
		{ id: 'integrations', label: 'Email and Home Assistant', icon: 'mail' }
	];
	// A view-only account gets the sections it can use: the rest only change
	// things, which it can't. In Locations it sees what is shared with it.
	const FOR_VIEWERS = ['appearance', 'locations', 'account', 'assistants'];
	const groups = $derived([
		{
			title: 'Your settings',
			items: viewOnly() ? mine.filter((s) => FOR_VIEWERS.includes(s.id)) : mine
		},
		...(session.user?.is_admin ? [{ title: 'Server', items: server }] : [])
	]);
	const all = $derived(groups.flatMap((g) => g.items));

	let active = $state('general');
	function fromHash() {
		const id = decodeURIComponent(location.hash.slice(1));
		active = all.some((s) => s.id === id) ? id : (all[0]?.id ?? 'general');
	}
	onMount(() => {
		fromHash();
		window.addEventListener('hashchange', fromHash);
		return () => window.removeEventListener('hashchange', fromHash);
	});
	// The admin sections are known once the session is.
	$effect(() => {
		if (session.user) fromHash();
	});
	function pick(id: string) {
		if (id === active) return;
		location.hash = id;
		window.scrollTo({ top: 0 });
	}
	const current = $derived(all.find((s) => s.id === active) ?? all[0] ?? mine[0]);
</script>

<svelte:head><title>Settings · Rollcall</title></svelte:head>

<h1 class="mb-4 text-xl font-bold tracking-tight">Settings</h1>

{#if loadError}
	<Notice kind="error">
		{loadError}
	</Notice>
{:else if !settings}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading settings…</p>
{:else}
	<div class="md:grid md:grid-cols-[13rem_minmax(0,1fr)] md:gap-6">
		<!-- A menu on the left from tablet width up; a picker above the section on phones. -->
		<label class="mb-4 block md:hidden">
			<span class={label}>Section</span>
			<select
				class={input}
				value={active}
				onchange={(e) => pick((e.currentTarget as HTMLSelectElement).value)}
			>
				{#each groups as g (g.title)}
					<optgroup label={g.title}>
						{#each g.items as sec (sec.id)}
							<option value={sec.id}>{sec.label}</option>
						{/each}
					</optgroup>
				{/each}
			</select>
		</label>
		<nav aria-label="Settings sections" class="hidden md:block">
			<div class="sticky top-4 space-y-5">
				{#each groups as g (g.title)}
					<div>
						<h2
							class="mb-1 px-3 text-xs font-semibold tracking-wide text-slate-500 uppercase dark:text-slate-400"
						>
							{g.title}
						</h2>
						<ul class="space-y-0.5">
							{#each g.items as sec (sec.id)}
								<li>
									<a
										href="#{sec.id}"
										aria-current={sec.id === active ? 'page' : undefined}
										onclick={(e) => {
											e.preventDefault();
											pick(sec.id);
										}}
										class="flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium {sec.id ===
										active
											? 'bg-orange-50 text-orange-800 ring-1 ring-orange-200 dark:bg-orange-950 dark:text-orange-200 dark:ring-orange-900'
											: 'text-slate-700 hover:bg-slate-100 dark:text-slate-200 dark:hover:bg-slate-800'}"
									>
										<MenuIcon
											name={sec.icon}
											class="size-[1.125rem] shrink-0 {sec.id === active
												? ''
												: 'text-slate-500 dark:text-slate-400'}"
										/>
										{sec.label}
									</a>
								</li>
							{/each}
						</ul>
					</div>
				{/each}
			</div>
		</nav>

		<div class="min-w-0" aria-label={current.label} role="region">
			{#if active === 'general'}
				<section class={card}>
					<h2 class="mb-2 font-semibold">General</h2>
					<form onsubmit={saveGeneral} class="flex flex-wrap items-end gap-3">
						<label class="w-48">
							<span class={label}>Low-stock alert below (g)</span>
							<input
								type="number"
								inputmode="numeric"
								min="0"
								step="1"
								bind:value={settings.low_stock_threshold_g}
								class={input}
							/>
						</label>
						<label class="w-32">
							<span class={label}>Default currency</span>
							<input
								type="text"
								maxlength="3"
								bind:value={settings.default_currency}
								class="{input} uppercase"
							/>
						</label>
						<label class="w-40">
							<span class={label}>Electricity per kWh</span>
							<input
								type="number"
								inputmode="decimal"
								min="0"
								step="0.00001"
								placeholder="0.15"
								bind:value={settings.electricity_rate}
								class={input}
							/>
						</label>
						<label class="w-48">
							<span class={label}>Humidity alert above (%)</span>
							<input
								type="number"
								inputmode="decimal"
								min="0"
								max="100"
								step="1"
								placeholder="Off"
								bind:value={settings.humidity_alert_pct}
								class={input}
							/>
						</label>
						<fieldset class="flex items-end gap-2">
							<legend class={label}>Quick deduct buttons (g)</legend>
							<input
								type="number"
								inputmode="decimal"
								min="0.1"
								max="5000"
								step="0.1"
								required
								aria-label="First quick deduct amount, in grams"
								bind:value={settings.quick_deduct_1_g}
								class="{input} w-24"
							/>
							<input
								type="number"
								inputmode="decimal"
								min="0.1"
								max="5000"
								step="0.1"
								required
								aria-label="Second quick deduct amount, in grams"
								bind:value={settings.quick_deduct_2_g}
								class="{input} w-24"
							/>
						</fieldset>
						<button
							type="submit"
							disabled={saving}
							class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
						>
							{saving ? 'Saving…' : 'Save'}
						</button>
						{#if saved}<span
								class="py-2 text-sm text-emerald-700 dark:text-emerald-400"
								role="status"
							>
								Saved.
							</span>{/if}
					</form>
					<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
						The currency is used for new spools that don't name one, and for electricity. With a
						rate per kWh and each printer's watts (on the Printers page), prints show what they cost
						in power. With a humidity limit, a spool or place whose reading goes over it is told
						through your notifications; leave it empty for none. The quick deduct buttons are the
						two amounts on every spool, such as −10g and −50g: set them to what your prints usually
						take. They are yours alone.
					</p>
					{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">
							{error}
						</p>{/if}
				</section>
				<section class="{card} mt-4" data-write-all><ReorderSettings /></section>
			{:else if active === 'appearance'}
				<section class={card}><AppearanceSettings /></section>
			{:else if active === 'locations'}
				<section class={card} data-write-all><LocationsSettings bind:locations /></section>
			{:else if active === 'account'}
				<section class={card}><AccountSettings /></section>
			{:else if active === 'notifications'}
				<section class={card}><NotificationsSettings /></section>
				<section class="{card} mt-4"><MqttSensorsSettings {locations} /></section>
			{:else if active === 'assistants'}
				<section class={card}><AssistantsSettings /></section>
			{:else if active === 'custom-fields'}
				<section class={card}><CustomFieldsSettings /></section>
			{:else if active === 'spreadsheet'}
				<section class={card}><SpoolCsvSettings /></section>
			{:else if active === 'accounts'}
				<section class={card}><UsersSettings /></section>
			{:else if active === 'materials'}
				<section class={card}><MaterialsSettings /></section>
			{:else if active === 'reusable-spools'}
				<section class={card}><ReusableSpoolsSettings /></section>
			{:else if active === 'backups'}
				<section class={card}><BackupsSettings /></section>
			{:else if active === 'ai'}
				<section class={card}><AiSettingsSection /></section>
			{:else if active === 'integrations'}
				<section class={card}><IntegrationsSettings /></section>
			{/if}
		</div>
	</div>
{/if}
