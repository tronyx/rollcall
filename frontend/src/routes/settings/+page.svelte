<script lang="ts">
	import PageTitle from '#lib/components/PageTitle.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { AppSettings, Location } from '#lib/api/types.ts';
	import GeneralSettings from '#lib/components/GeneralSettings.svelte';
	import MenuIcon, { type IconName } from '#lib/components/MenuIcon.svelte';
	import { session, viewOnly } from '#lib/state/session.svelte.ts';
	import ReorderSettings from '#lib/components/ReorderSettings.svelte';
	import { ownsShop, prefs } from '#lib/state/prefs.svelte.ts';
	import LoadFailed from '#lib/components/LoadFailed.svelte';
	import { onMount } from 'svelte';
	import { okToLeave } from '#lib/state/unsaved.svelte.ts';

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
		{ id: 'orders', label: 'Shop', icon: 'bag' },
		{ id: 'account', label: 'Your account', icon: 'user' },
		{ id: 'notifications', label: 'Notifications', icon: 'bell' },
		{ id: 'assistants', label: 'AI assistants', icon: 'bot' },
		{ id: 'spoolman', label: 'Apps and printers', icon: 'printer' },
		{ id: 'custom-fields', label: 'Custom fields', icon: 'fields' },
		{ id: 'export', label: 'Export spools', icon: 'sheet' }
	];
	const server: Section[] = [
		{ id: 'accounts', label: 'Accounts', icon: 'users' },
		{ id: 'materials', label: 'Materials', icon: 'flask' },
		{ id: 'reusable-spools', label: 'Reusable spools', icon: 'spool' },
		{ id: 'backups', label: 'Backups', icon: 'archive' },
		{ id: 'ai', label: 'AI', icon: 'sparkle' },
		{ id: 'email', label: 'Email', icon: 'mail' },
		{ id: 'home-assistant', label: 'Home Assistant', icon: 'screen' },
		{ id: 'logging', label: 'Logging', icon: 'terminal' },
		{ id: 'data-kept', label: 'Data kept', icon: 'clock' },
		{ id: 'exchange-rates', label: 'Exchange rates', icon: 'exchange' }
	];
	// Only a Rollcall installed on Windows knows the address phones open it at.
	const phone: Section = { id: 'phone', label: 'Use on your phone', icon: 'phone' };
	let onWindows = $state(false);
	$effect(() => {
		if (!session.user?.is_admin) return;
		api.about().then(
			(a) => (onWindows = a.details?.install === 'windows'),
			() => {}
		);
	});
	// A view-only account gets the sections it can use: the rest only change
	// things, which it can't. In Locations it sees what is shared with it.
	const FOR_VIEWERS = ['appearance', 'locations', 'account', 'assistants', 'spoolman'];
	// Every account can see which Rollcall it is using.
	const about: Section[] = [{ id: 'about', label: 'About Rollcall', icon: 'info' }];
	const groups = $derived([
		{
			title: 'Your settings',
			items: viewOnly() ? mine.filter((s) => FOR_VIEWERS.includes(s.id)) : mine
		},
		...(session.user?.is_admin
			? [{ title: 'Server', items: onWindows ? [phone, ...server] : server }]
			: []),
		{ title: 'Rollcall', items: about }
	]);
	const all = $derived(groups.flatMap((g) => g.items));

	let active = $state('general');
	function fromHash() {
		let id = decodeURIComponent(location.hash.slice(1));
		// The old name of the Email section.
		if (id === 'integrations') id = 'email';
		// The old name of Export spools.
		if (id === 'spreadsheet') id = 'export';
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
		// Another section takes this one's form away.
		if (!okToLeave()) return;
		location.hash = id;
		window.scrollTo({ top: 0 });
	}
	const current = $derived(all.find((s) => s.id === active) ?? all[0] ?? mine[0]);

	// One line under each section's name in its header, saying what is in it.
	const blurbs: Record<string, string> = {
		general:
			'Low-stock alerts, currency, the electricity rate, humidity alerts, quick deduct buttons and reorder suggestions.',
		appearance:
			'Light or dark, page width, the color theme, and workshop mode for use at the printer.',
		locations: 'The places you keep spools, and the ones shared with you.',
		orders:
			'Turn the Shop on, and set up invoices, invoice emails, Etsy, payment methods and package sizes.',
		account: 'Your password, and the API tokens other apps sign in with.',
		notifications: 'Where alerts are sent, what they tell you about, and sensors over MQTT.',
		assistants: 'Let an AI assistant such as Claude read your spools and prints over MCP.',
		spoolman: 'Let printers and apps that work with Spoolman use Rollcall in its place.',
		'custom-fields': 'Your own fields on every spool, to fill in and filter by.',
		export: 'Download your spools as a CSV file, or for HueForge.',
		accounts: 'The accounts on this server, their roles and their passwords.',
		phone: 'Open Rollcall on a phone or tablet on your home network.',
		materials: 'What each material starts with, such as its density and how long it stays dry.',
		'reusable-spools': 'The spools you put refills on, and what each weighs empty.',
		backups: 'Make a backup of every account, spool, setting and photo, or restore one.',
		ai: 'The AI model that reads product pages and photos of labels.',
		email: 'The mail server Rollcall sends email through, and a test email.',
		'home-assistant': 'Your spools as Home Assistant sensors, over MQTT.',
		logging: 'How much goes in the log, how long log files are kept, and downloading them.',
		'data-kept': 'How long activity and humidity readings are kept.',
		about: 'Which version this is, updates, links and how to support Rollcall.'
	};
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
							class="mb-1.5 px-3 font-mono text-[0.6875rem] font-semibold tracking-[0.12em] text-slate-500 uppercase dark:text-slate-400"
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
										class="relative flex items-center gap-2.5 rounded-xl py-2 pr-3 pl-4 text-sm font-medium transition-colors {sec.id ===
										active
											? 'bg-accent-50 font-semibold text-accent-800 shadow-sm ring-1 ring-accent-200 dark:bg-accent-950 dark:text-accent-200 dark:ring-accent-900'
											: 'text-slate-700 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-200 dark:hover:bg-slate-800 dark:hover:text-white'}"
									>
										{#if sec.id === active}
											<span
												class="absolute inset-y-1.5 left-1 w-1 rounded-full bg-accent-600 dark:bg-accent-400"
												aria-hidden="true"
											></span>
										{/if}
										<span
											class="flex size-7 shrink-0 items-center justify-center rounded-lg {sec.id ===
											active
												? 'bg-white text-accent-700 ring-1 ring-accent-200 dark:bg-accent-900 dark:text-accent-200 dark:ring-accent-800'
												: 'text-slate-500 dark:text-slate-400'}"
										>
											<MenuIcon name={sec.icon} class="size-[1.125rem]" />
										</span>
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
			<!-- What this section is: its icon, its name and a line about what's in it. -->
			<div
				class="mb-4 flex items-center gap-4 rounded-2xl bg-card p-4 shadow-sm ring-1 ring-line sm:p-5"
			>
				<span
					class="flex size-12 shrink-0 items-center justify-center rounded-xl bg-accent-50 text-accent-700 ring-1 ring-accent-200 dark:bg-accent-950 dark:text-accent-400 dark:ring-accent-900"
					aria-hidden="true"
				>
					<MenuIcon name={current.icon} class="size-6" />
				</span>
				<div class="min-w-0">
					<p class="text-xl font-semibold tracking-tight sm:text-2xl">{current.label}</p>
					{#if blurbs[current.id]}
						<p class="mt-0.5 text-sm text-slate-600 dark:text-slate-300">{blurbs[current.id]}</p>
					{/if}
				</div>
			</div>
			{#if active === 'general'}
				<section class="card">
					<GeneralSettings bind:settings />
				</section>
				<section class="card mt-4" data-write-all><ReorderSettings /></section>
			{:else if active === 'orders' && !ownsShop() && prefs.shop}
				{#await import('#lib/components/ShopInvitations.svelte') then { default: ShopInvitations }}<ShopInvitations
					/>{/await}
				{#await import('#lib/components/ShopMembership.svelte') then { default: ShopMembership }}<ShopMembership
						shop={prefs.shop}
					/>{:catch}<LoadFailed inline />{/await}
			{:else if active === 'orders'}
				{#await import('#lib/components/ShopInvitations.svelte') then { default: ShopInvitations }}<ShopInvitations
					/>{/await}
				<section class="card" data-write-all>
					{#await import('#lib/components/OrdersSettings.svelte') then { default: OrdersSettings }}<OrdersSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
				{#if prefs.orders}
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/InvoiceSettings.svelte') then { default: InvoiceSettings }}<InvoiceSettings
							/>{:catch}<LoadFailed inline />{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/TaxSettings.svelte') then { default: TaxSettings }}<TaxSettings
							/>{:catch}<LoadFailed inline />{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/InvoiceEmailSettings.svelte') then { default: InvoiceEmailSettings }}<InvoiceEmailSettings
							/>{:catch}<LoadFailed inline />{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/EtsySettings.svelte') then { default: EtsySettings }}<EtsySettings
							/>{:catch}<LoadFailed inline />{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/PaymentMethodsSettings.svelte') then { default: PaymentMethodsSettings }}<PaymentMethodsSettings
								currency={settings?.default_currency}
							/>{:catch}<LoadFailed inline />{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/PackagesSettings.svelte') then { default: PackagesSettings }}<PackagesSettings
							/>{:catch}<LoadFailed inline />{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/ShopTimeSettings.svelte') then { default: ShopTimeSettings }}<ShopTimeSettings
								currency={settings?.default_currency}
							/>{:catch}<LoadFailed inline />{/await}
					</section>
					<section class="card mt-4" data-write-all>
						{#await import('#lib/components/ShopMembersSettings.svelte') then { default: ShopMembersSettings }}<ShopMembersSettings
							/>{:catch}<LoadFailed inline />{/await}
					</section>
				{/if}
			{:else if active === 'appearance'}
				<section class="card">
					{#await import('#lib/components/AppearanceSettings.svelte') then { default: AppearanceSettings }}<AppearanceSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'locations'}
				<section class="card" data-write-all>
					{#await import('#lib/components/LocationsSettings.svelte') then { default: LocationsSettings }}<LocationsSettings
							bind:locations
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'account'}
				<section class="card">
					{#await import('#lib/components/AccountSettings.svelte') then { default: AccountSettings }}<AccountSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'notifications'}
				<section class="card">
					{#await import('#lib/components/NotificationsSettings.svelte') then { default: NotificationsSettings }}<NotificationsSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
				<section class="card mt-4">
					{#await import('#lib/components/MqttSensorsSettings.svelte') then { default: MqttSensorsSettings }}<MqttSensorsSettings
							{locations}
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'assistants'}
				<section class="card">
					{#await import('#lib/components/AssistantsSettings.svelte') then { default: AssistantsSettings }}<AssistantsSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'spoolman'}
				<section class="card">
					{#await import('#lib/components/SpoolmanSettings.svelte') then { default: SpoolmanSettings }}<SpoolmanSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
				<!-- Its own card, which it leaves out for an account that may not use connectors. -->
				{#await import('#lib/components/ConnectorSettings.svelte') then { default: ConnectorSettings }}<ConnectorSettings
					/>{:catch}<section class="card mt-4"><LoadFailed inline /></section>{/await}
			{:else if active === 'custom-fields'}
				<section class="card">
					{#await import('#lib/components/CustomFieldsSettings.svelte') then { default: CustomFieldsSettings }}<CustomFieldsSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'export'}
				<section class="card">
					{#await import('#lib/components/SpoolExportSettings.svelte') then { default: SpoolExportSettings }}<SpoolExportSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'accounts'}
				<section class="card">
					{#await import('#lib/components/UsersSettings.svelte') then { default: UsersSettings }}<UsersSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'materials'}
				<section class="card">
					{#await import('#lib/components/MaterialsSettings.svelte') then { default: MaterialsSettings }}<MaterialsSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'reusable-spools'}
				<section class="card">
					{#await import('#lib/components/ReusableSpoolsSettings.svelte') then { default: ReusableSpoolsSettings }}<ReusableSpoolsSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'backups'}
				<section class="card">
					{#await import('#lib/components/BackupsSettings.svelte') then { default: BackupsSettings }}<BackupsSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'ai'}
				<section class="card">
					{#await import('#lib/components/AiSettingsSection.svelte') then { default: AiSettingsSection }}<AiSettingsSection
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'email'}
				<section class="card">
					{#await import('#lib/components/IntegrationsSettings.svelte') then { default: IntegrationsSettings }}<IntegrationsSettings
							part="email"
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'home-assistant'}
				<section class="card">
					{#await import('#lib/components/IntegrationsSettings.svelte') then { default: IntegrationsSettings }}<IntegrationsSettings
							part="home-assistant"
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'phone'}
				<section class="card">
					{#await import('#lib/components/PhoneSettings.svelte') then { default: PhoneSettings }}<PhoneSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'logging'}
				<section class="card">
					{#await import('#lib/components/LoggingSettings.svelte') then { default: LoggingSettings }}<LoggingSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'data-kept'}
				<section class="card">
					{#await import('#lib/components/RetentionSettings.svelte') then { default: RetentionSettings }}<RetentionSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'exchange-rates'}
				<section class="card">
					{#await import('#lib/components/ExchangeRatesSettings.svelte') then { default: ExchangeRatesSettings }}<ExchangeRatesSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{:else if active === 'about'}
				<section class="card">
					{#await import('#lib/components/AboutSettings.svelte') then { default: AboutSettings }}<AboutSettings
						/>{:catch}<LoadFailed inline />{/await}
				</section>
			{/if}
		</div>
	</div>
{/if}
