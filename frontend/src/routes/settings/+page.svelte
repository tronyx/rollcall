<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { AppSettings, Location } from '#lib/api/types.ts';
	import AppearanceSettings from '#lib/components/AppearanceSettings.svelte';
	import AccountSettings from '#lib/components/AccountSettings.svelte';
	import AssistantsSettings from '#lib/components/AssistantsSettings.svelte';
	import AiSettingsSection from '#lib/components/AiSettingsSection.svelte';
	import BackupsSettings from '#lib/components/BackupsSettings.svelte';
	import GeneralSettings from '#lib/components/GeneralSettings.svelte';
	import CustomFieldsSettings from '#lib/components/CustomFieldsSettings.svelte';
	import IntegrationsSettings from '#lib/components/IntegrationsSettings.svelte';
	import InvoiceEmailSettings from '#lib/components/InvoiceEmailSettings.svelte';
	import LocationsSettings from '#lib/components/LocationsSettings.svelte';
	import NotificationsSettings from '#lib/components/NotificationsSettings.svelte';
	import SpoolCsvSettings from '#lib/components/SpoolCsvSettings.svelte';
	import MaterialsSettings from '#lib/components/MaterialsSettings.svelte';
	import ReusableSpoolsSettings from '#lib/components/ReusableSpoolsSettings.svelte';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';
	import AboutSettings from '#lib/components/AboutSettings.svelte';
	import UsersSettings from '#lib/components/UsersSettings.svelte';
	import { session, viewOnly } from '#lib/state/session.svelte.ts';
	import MqttSensorsSettings from '#lib/components/MqttSensorsSettings.svelte';
	import ReorderSettings from '#lib/components/ReorderSettings.svelte';
	import OrdersSettings from '#lib/components/OrdersSettings.svelte';
	import InvoiceSettings from '#lib/components/InvoiceSettings.svelte';
	import PaymentMethodsSettings from '#lib/components/PaymentMethodsSettings.svelte';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import { onMount } from 'svelte';

	let settings = $state<AppSettings | null>(null);
	let locations = $state<Location[]>([]);
	let loadError = $state<string | null>(null);

	onMount(async () => {
		try {
			[settings, locations] = await Promise.all([api.settings(), api.locations()]);
		} catch (e) {
			loadError = e instanceof ApiError ? e.message : 'Could not load the settings.';
		}
	});

	// One section shows at a time, picked from the menu; the address keeps it
	// (#notifications), so links and the back button land on it.
	type Section = { id: string; label: string; icon: IconName };
	const mine: Section[] = [
		{ id: 'general', label: 'General', icon: 'toggle' },
		{ id: 'appearance', label: 'Appearance', icon: 'palette' },
		{ id: 'locations', label: 'Locations', icon: 'pin' },
		{ id: 'orders', label: 'Orders', icon: 'bag' },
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
		{ id: 'email', label: 'Email', icon: 'mail' },
		{ id: 'home-assistant', label: 'Home Assistant', icon: 'screen' }
	];
	// A view-only account gets the sections it can use: the rest only change
	// things, which it can't. In Locations it sees what is shared with it.
	const FOR_VIEWERS = ['appearance', 'locations', 'account', 'assistants'];
	// Every account can see which Rollcall it is using.
	const about: Section[] = [{ id: 'about', label: 'About Rollcall', icon: 'info' }];
	const groups = $derived([
		{
			title: 'Your settings',
			items: viewOnly() ? mine.filter((s) => FOR_VIEWERS.includes(s.id)) : mine
		},
		...(session.user?.is_admin ? [{ title: 'Server', items: server }] : []),
		{ title: 'Rollcall', items: about }
	]);
	const all = $derived(groups.flatMap((g) => g.items));

	let active = $state('general');
	function fromHash() {
		let id = decodeURIComponent(location.hash.slice(1));
		// The old name of the Email section.
		if (id === 'integrations') id = 'email';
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
			<span class="field-label">Section</span>
			<select
				class="field mt-1 w-full"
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
				<section class="card">
					<GeneralSettings bind:settings />
				</section>
				<section class="card mt-4" data-write-all><ReorderSettings /></section>
			{:else if active === 'orders'}
				<section class="card" data-write-all><OrdersSettings /></section>
				{#if prefs.orders}
					<section class="card mt-4" data-write-all><InvoiceSettings /></section>
					<section class="card mt-4" data-write-all><InvoiceEmailSettings /></section>
					<section class="card mt-4" data-write-all>
						<PaymentMethodsSettings currency={settings?.default_currency} />
					</section>
				{/if}
			{:else if active === 'appearance'}
				<section class="card"><AppearanceSettings /></section>
			{:else if active === 'locations'}
				<section class="card" data-write-all><LocationsSettings bind:locations /></section>
			{:else if active === 'account'}
				<section class="card"><AccountSettings /></section>
			{:else if active === 'notifications'}
				<section class="card"><NotificationsSettings /></section>
				<section class="card mt-4"><MqttSensorsSettings {locations} /></section>
			{:else if active === 'assistants'}
				<section class="card"><AssistantsSettings /></section>
			{:else if active === 'custom-fields'}
				<section class="card"><CustomFieldsSettings /></section>
			{:else if active === 'spreadsheet'}
				<section class="card"><SpoolCsvSettings /></section>
			{:else if active === 'accounts'}
				<section class="card"><UsersSettings /></section>
			{:else if active === 'materials'}
				<section class="card"><MaterialsSettings /></section>
			{:else if active === 'reusable-spools'}
				<section class="card"><ReusableSpoolsSettings /></section>
			{:else if active === 'backups'}
				<section class="card"><BackupsSettings /></section>
			{:else if active === 'ai'}
				<section class="card"><AiSettingsSection /></section>
			{:else if active === 'email'}
				<section class="card"><IntegrationsSettings part="email" /></section>
			{:else if active === 'home-assistant'}
				<section class="card"><IntegrationsSettings part="home-assistant" /></section>
			{:else if active === 'about'}
				<section class="card"><AboutSettings /></section>
			{/if}
		</div>
	</div>
{/if}
