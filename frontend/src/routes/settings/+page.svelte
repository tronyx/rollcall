<script lang="ts">
	import { api, ApiError } from '#lib/api/client.ts';
	import type { AppSettings, Location } from '#lib/api/types.ts';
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
	import UsersSettings from '#lib/components/UsersSettings.svelte';
	import { session } from '#lib/state/session.svelte.ts';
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
				default_currency: settings.default_currency
			});
			saved = true;
		} catch (err) {
			error =
				err instanceof ApiError && err.status === 422
					? 'Use a threshold of 0 or more, and a three-letter currency code such as USD.'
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

	// Jump links to each section of this long page; the admin ones only for admins.
	const sections = $derived([
		{ id: 'general', label: 'General' },
		{ id: 'locations', label: 'Locations' },
		{ id: 'account', label: 'Your account' },
		{ id: 'notifications', label: 'Notifications' },
		{ id: 'assistants', label: 'AI assistants' },
		{ id: 'custom-fields', label: 'Custom fields' },
		{ id: 'spreadsheet', label: 'Spreadsheet' },
		...(session.user?.is_admin
			? [
					{ id: 'accounts', label: 'Accounts' },
					{ id: 'materials', label: 'Materials' },
					{ id: 'backups', label: 'Backups' },
					{ id: 'ai', label: 'AI' },
					{ id: 'integrations', label: 'Email and Home Assistant' }
				]
			: [])
	]);
</script>

<svelte:head><title>Settings · Rollcall</title></svelte:head>

<h1 class="mb-4 text-xl font-bold tracking-tight">Settings</h1>

{#if loadError}
	<p
		class="rounded-lg bg-red-50 px-3 py-2 text-sm text-red-800 dark:bg-red-950 dark:text-red-100"
		role="alert"
	>
		{loadError}
	</p>
{:else if !settings}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading settings…</p>
{:else}
	<nav aria-label="Settings sections" class="-mx-1 mb-4 flex gap-1.5 overflow-x-auto px-1 py-0.5">
		{#each sections as sec (sec.id)}
			<a
				href="#{sec.id}"
				class="shrink-0 rounded-full px-3 py-1.5 text-sm font-medium text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
			>
				{sec.label}
			</a>
		{/each}
	</nav>
	<div class="grid gap-4 lg:grid-cols-2">
		<section id="general" class="scroll-mt-4 {card} lg:col-span-2">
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
				<button
					type="submit"
					disabled={saving}
					class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
				>
					{saving ? 'Saving…' : 'Save'}
				</button>
				{#if saved}<span class="py-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
						Saved.
					</span>{/if}
			</form>
			<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
				The currency is used for new spools that don't name one.
			</p>
			{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">
					{error}
				</p>{/if}
		</section>

		<section id="locations" class="scroll-mt-4 {card} lg:col-span-2">
			<LocationsSettings bind:locations />
		</section>
		<section id="account" class="scroll-mt-4 {card} lg:col-span-2">
			<AccountSettings />
		</section>
		<section id="notifications" class="scroll-mt-4 {card} lg:col-span-2">
			<NotificationsSettings />
		</section>
		<section id="assistants" class="scroll-mt-4 {card} lg:col-span-2">
			<AssistantsSettings />
		</section>
		<section id="custom-fields" class="scroll-mt-4 {card} lg:col-span-2">
			<CustomFieldsSettings />
		</section>
		<section id="spreadsheet" class="scroll-mt-4 {card} lg:col-span-2">
			<SpoolCsvSettings />
		</section>
		{#if session.user?.is_admin}
			<section id="accounts" class="scroll-mt-4 {card} lg:col-span-2">
				<UsersSettings />
			</section>
			<section id="materials" class="scroll-mt-4 {card} lg:col-span-2">
				<MaterialsSettings />
			</section>
			<section id="backups" class="scroll-mt-4 {card} lg:col-span-2">
				<BackupsSettings />
			</section>
			<section id="ai" class="scroll-mt-4 {card} lg:col-span-2">
				<AiSettingsSection />
			</section>
			<section id="integrations" class="scroll-mt-4 {card} lg:col-span-2">
				<IntegrationsSettings />
			</section>
		{/if}
	</div>
{/if}
