<script lang="ts">
	import PageTitle from '#lib/components/PageTitle.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { AppSettings, Location } from '#lib/api/types.ts';
	import GeneralSettings from '#lib/components/GeneralSettings.svelte';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';
	import { session, viewOnly } from '#lib/state/session.svelte.ts';
	import ReorderSettings from '#lib/components/ReorderSettings.svelte';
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
	// (#notifications), so links and the back button land on it. Only its
	// code is loaded: the others load when opened (General comes with the page).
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

<div class="mb-4"><PageTitle eyebrow="Your setup" title="Settings" /></div>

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
			<div class="sticky top-[calc(var(--header-h)+1rem)] space-y-5">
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
				<section class="card" data-write-all>
					{#await import('#lib/components/OrdersSettings.svelte') then { default: OrdersSettings }}<OrdersSettings
						/>{/await}
				</section>
				{#if prefs.orders}
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/InvoiceSettings.svelte') then { default: InvoiceSettings }}<InvoiceSettings
							/>{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/InvoiceEmailSettings.svelte') then { default: InvoiceEmailSettings }}<InvoiceEmailSettings
							/>{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/EtsySettings.svelte') then { default: EtsySettings }}<EtsySettings
							/>{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/PaymentMethodsSettings.svelte') then { default: PaymentMethodsSettings }}<PaymentMethodsSettings
								currency={settings?.default_currency}
							/>{/await}
					</section>
				{/if}
			{:else if active === 'appearance'}
				<section class="card">
					{#await import('#lib/components/AppearanceSettings.svelte') then { default: AppearanceSettings }}<AppearanceSettings
						/>{/await}
				</section>
			{:else if active === 'locations'}
				<section class="card" data-write-all>
					{#await import('#lib/components/LocationsSettings.svelte') then { default: LocationsSettings }}<LocationsSettings
							bind:locations
						/>{/await}
				</section>
			{:else if active === 'account'}
				<section class="card">
					{#await import('#lib/components/AccountSettings.svelte') then { default: AccountSettings }}<AccountSettings
						/>{/await}
				</section>
			{:else if active === 'notifications'}
				<section class="card">
					{#await import('#lib/components/NotificationsSettings.svelte') then { default: NotificationsSettings }}<NotificationsSettings
						/>{/await}
				</section>
				<section class="card mt-4">
					{#await import('#lib/components/MqttSensorsSettings.svelte') then { default: MqttSensorsSettings }}<MqttSensorsSettings
							{locations}
						/>{/await}
				</section>
			{:else if active === 'assistants'}
				<section class="card">
					{#await import('#lib/components/AssistantsSettings.svelte') then { default: AssistantsSettings }}<AssistantsSettings
						/>{/await}
				</section>
			{:else if active === 'custom-fields'}
				<section class="card">
					{#await import('#lib/components/CustomFieldsSettings.svelte') then { default: CustomFieldsSettings }}<CustomFieldsSettings
						/>{/await}
				</section>
			{:else if active === 'spreadsheet'}
				<section class="card">
					{#await import('#lib/components/SpoolCsvSettings.svelte') then { default: SpoolCsvSettings }}<SpoolCsvSettings
						/>{/await}
				</section>
			{:else if active === 'accounts'}
				<section class="card">
					{#await import('#lib/components/UsersSettings.svelte') then { default: UsersSettings }}<UsersSettings
						/>{/await}
				</section>
			{:else if active === 'materials'}
				<section class="card">
					{#await import('#lib/components/MaterialsSettings.svelte') then { default: MaterialsSettings }}<MaterialsSettings
						/>{/await}
				</section>
			{:else if active === 'reusable-spools'}
				<section class="card">
					{#await import('#lib/components/ReusableSpoolsSettings.svelte') then { default: ReusableSpoolsSettings }}<ReusableSpoolsSettings
						/>{/await}
				</section>
			{:else if active === 'backups'}
				<section class="card">
					{#await import('#lib/components/BackupsSettings.svelte') then { default: BackupsSettings }}<BackupsSettings
						/>{/await}
				</section>
			{:else if active === 'ai'}
				<section class="card">
					{#await import('#lib/components/AiSettingsSection.svelte') then { default: AiSettingsSection }}<AiSettingsSection
						/>{/await}
				</section>
			{:else if active === 'email'}
				<section class="card">
					{#await import('#lib/components/IntegrationsSettings.svelte') then { default: IntegrationsSettings }}<IntegrationsSettings
							part="email"
						/>{/await}
				</section>
			{:else if active === 'home-assistant'}
				<section class="card">
					{#await import('#lib/components/IntegrationsSettings.svelte') then { default: IntegrationsSettings }}<IntegrationsSettings
							part="home-assistant"
						/>{/await}
				</section>
			{:else if active === 'about'}
				<section class="card">
					{#await import('#lib/components/AboutSettings.svelte') then { default: AboutSettings }}<AboutSettings
						/>{/await}
				</section>
			{/if}
		</div>
	</div>
{/if}
