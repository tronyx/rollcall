<script lang="ts">
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import ColorSuggestions from '#lib/components/ColorSuggestions.svelte';
	import CustomFieldsSection from '#lib/components/CustomFieldsSection.svelte';
	import DryingSection from '#lib/components/DryingSection.svelte';
	import DuplicateMerge from '#lib/components/DuplicateMerge.svelte';
	import HumiditySection from '#lib/components/HumiditySection.svelte';
	import NotFound from '#lib/components/NotFound.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import PhotosSection from '#lib/components/PhotosSection.svelte';
	import SlicerProfileSection from '#lib/components/SlicerProfileSection.svelte';
	import TunedSettingsSection from '#lib/components/TunedSettingsSection.svelte';
	import FilamentPanel from '#lib/components/spool/FilamentPanel.svelte';
	import PricesPaid from '#lib/components/spool/PricesPaid.svelte';
	import SpoolDelete from '#lib/components/spool/SpoolDelete.svelte';
	import SpoolDetails from '#lib/components/spool/SpoolDetails.svelte';
	import SpoolHeader from '#lib/components/spool/SpoolHeader.svelte';
	import SpoolPlacement from '#lib/components/spool/SpoolPlacement.svelte';
	import SpoolSiblings from '#lib/components/spool/SpoolSiblings.svelte';
	import SpoolToolbar from '#lib/components/spool/SpoolToolbar.svelte';
	import WeightActions from '#lib/components/spool/WeightActions.svelte';
	import WeightHistory from '#lib/components/spool/WeightHistory.svelte';
	import { onLiveChange } from '#lib/state/live.ts';
	import { SPOOL_TOPICS, SpoolView } from '#lib/state/spoolView.svelte.ts';

	const id = $derived(page.params.id ?? '');
	const justSplit = $derived(page.url.searchParams.has('split'));

	// The spool, what belongs to it, and the changes its sections make.
	const view = new SpoolView();
	const spool = $derived(view.spool);
	const filament = $derived(view.filament);

	// Another spool's page: nothing of the last one's forms carries over (the
	// sections below are made anew for each spool, and hold their own forms).
	let shownId = '';
	$effect(() => {
		if (!id) return;
		if (shownId && shownId !== id) view.leave();
		shownId = id;
		view.load(id);
	});

	// Someone else changed something the page shows: read that again, but not
	// under an open form. What changed in the meantime waits for it to close.
	let changedElsewhere = $state.raw<ReadonlySet<string>>(new Set());
	onMount(() =>
		onLiveChange(SPOOL_TOPICS, (topics) => {
			changedElsewhere = new Set([...changedElsewhere, ...topics]);
		})
	);
	$effect(() => {
		if (!changedElsewhere.size || view.occupied || !id) return;
		const topics = changedElsewhere;
		changedElsewhere = new Set();
		view.changed(id, topics);
	});

	/** Drying started or ended. One spool of a sealed entry of several dries as its own entry. */
	async function dryingChanged(spoolId: string) {
		if (spool && spoolId !== spool.id) {
			await goto(resolve('/spools/[id]', { id: spoolId }) + '?split=1');
		} else await view.reload();
	}
</script>

<svelte:head>
	<title>
		{spool
			? `${spool.color_name} · ${spool.brand_name}`
			: view.notFound
				? 'Spool not found'
				: 'Spool'} · Rollcall
	</title>
</svelte:head>

<SpoolToolbar {spool} {filament} onchanged={(s) => (view.spool = s)} />

{#if view.notFound}
	<NotFound title="This spool isn't here">
		It may have been deleted, or the link may be old or mistyped.
	</NotFound>
{:else if view.loadError}
	<Notice kind="error">
		{view.loadError}
	</Notice>
{:else if !spool}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading spool…</p>
{:else}
	<!-- Two columns with room for them, ending at about the same height. On a
	     phone the columns come apart into one list, kept in reading order by
	     `order`: the spool and its history, its details, then the extras. -->
	<div class="grid gap-4 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
		{#key spool.id}
			<div class="max-lg:contents lg:space-y-4">
				<!-- Summary and weight -->
				<section class="card">
					<SpoolHeader {spool} canEdit={view.canEdit} onchanged={(s) => (view.spool = s)} />
					<WeightActions {view} {spool} />
					{#if view.canEdit}<SpoolPlacement {view} {spool} />{/if}
				</section>

				{#if view.duplicates.length > 0}
					<DuplicateMerge {spool} candidates={view.duplicates} onMerged={() => view.reload()} />
				{/if}

				<ColorSuggestions {spool} all={view.allSpools} class="card" />

				<WeightHistory
					events={view.events}
					loaded={view.detailsLoaded}
					canUndo={view.canEdit}
					busy={view.busy}
					onundo={(ev) =>
						view.adjust({
							kind: 'correction',
							delta_g: -ev.delta_g,
							note: `Undo event ${ev.id}`,
							undoes: ev.id
						})}
				/>

				<CustomFieldsSection
					bind:spool={() => spool, (s) => (view.spool = s)}
					card="card max-lg:order-2"
					readonly={!view.canEdit}
				/>

				<HumiditySection
					spoolId={spool.id}
					locationId={spool.location_id}
					card="card max-lg:order-2"
					readonly={!view.canEdit}
				/>

				<DryingSection
					{spool}
					card="card max-lg:order-2"
					readonly={!view.canEdit}
					onchanged={dryingChanged}
				/>

				<PhotosSection
					owner={{ spool_id: spool.id }}
					title="Photos of this spool"
					hint="The label, the box, how it printed."
					card="card max-lg:order-2"
					readonly={!view.canEdit}
				/>
				{#if filament}
					<PhotosSection
						owner={{ filament_id: filament.id }}
						title="Filament photos"
						hint={view.sharedCount !== null && view.sharedCount > 1
							? `Shared by all ${view.sharedCount} spools of this filament.`
							: 'Shared by every spool of this filament.'}
						card="card max-lg:order-2"
						readonly={!view.isOwner}
					/>
				{/if}
			</div>

			<div class="max-lg:contents lg:space-y-4">
				<SpoolDetails {view} {spool} />

				{#if view.siblings.length > 0}
					<SpoolSiblings siblings={view.siblings} {justSplit} />
				{/if}

				{#if filament}
					<FilamentPanel {view} {spool} {filament} />
					<SlicerProfileSection {filament} card="card max-lg:order-1" readonly={!view.isOwner} />
					<TunedSettingsSection {filament} card="card max-lg:order-1" readonly={!view.isOwner} />
					<!-- What you paid for it before: your own spools only, so not on someone else's. -->
					{#if spool.access === 'owner'}
						<PricesPaid
							filamentId={filament.id}
							spoolId={spool.id}
							stamp={spool.updated_at}
							card="card max-lg:order-1"
						/>
					{/if}
				{/if}

				<SpoolDelete {view} {spool} />
			</div>
		{/key}
	</div>
{/if}
