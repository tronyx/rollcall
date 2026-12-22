<script lang="ts">
	// The project whose prints are showing: its totals, its plan, and
	// renaming, archiving or deleting it. Made anew for each project.
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Project } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import ProjectPlan from '#lib/components/ProjectPlan.svelte';
	import type { PrintsView } from '#lib/state/printsView.svelte.ts';
	import { costs, grams, money } from '#lib/util/format.ts';

	let {
		view,
		project,
		onremoved
	}: {
		view: PrintsView;
		project: Project;
		/** The project was deleted: show every project again. */
		onremoved: () => void;
	} = $props();

	let newName = $state('');
	let renaming = $state(false);
	unsaved(() => renaming && newName.trim() !== project.name, 'the project name');
	let confirmProjectDelete = $state(false);

	async function saveProject(changes: { name?: string; archived?: boolean }) {
		view.busy = 'project';
		view.error = null;
		try {
			const updated = await api.updateProject(project.id, {
				name: changes.name ?? project.name,
				notes: project.notes,
				archived: changes.archived ?? project.archived
			});
			view.projects = view.projects.map((x) => (x.id === updated.id ? updated : x));
			renaming = false;
		} catch (e) {
			view.error = e instanceof ApiError ? e.message : 'Could not save the project.';
		} finally {
			view.busy = null;
		}
	}

	async function removeProject() {
		const id = project.id;
		view.busy = 'project';
		try {
			await api.deleteProject(id);
			view.projects = view.projects.filter((x) => x.id !== id);
			onremoved();
		} catch (e) {
			view.error = e instanceof ApiError ? e.message : 'Could not delete the project.';
			confirmProjectDelete = false;
		} finally {
			view.busy = null;
		}
	}
</script>

<section class="card mb-4" data-write-all>
	{#if renaming}
		<form
			class="flex flex-wrap gap-2"
			onsubmit={(e) => {
				e.preventDefault();
				saveProject({ name: newName });
			}}
		>
			<input
				class="field min-w-0 flex-1"
				aria-label="Project name"
				bind:value={newName}
				maxlength="200"
				required
			/>
			<button type="submit" class="btn-primary px-3 py-1.5" disabled={view.busy === 'project'}>
				Save
			</button>
			<button
				type="button"
				class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-slate-300 dark:ring-line-strong"
				onclick={() => (renaming = false)}
			>
				Cancel
			</button>
		</form>
	{:else}
		<div class="flex flex-wrap items-start justify-between gap-2">
			<div class="min-w-0">
				<h2 class="font-semibold break-words">
					{project.name}
					{#if project.archived}<span
							class="ml-1 rounded-full bg-slate-100 px-2 py-0.5 text-xs font-medium text-slate-600 dark:bg-slate-800 dark:text-slate-300"
						>
							archived
						</span>{/if}
				</h2>
				<p class="text-sm text-slate-600 dark:text-slate-300">
					{project.print_count}
					{project.print_count === 1
						? 'print'
						: 'prints'}{#if project.failed_count}&nbsp;({project.failed_count} failed){/if}
					· {grams(project.grams)}{#if costs(project.costs)}&nbsp;· {costs(project.costs)}{/if}
					{#if project.hours}· {project.hours} h{/if}
					{#if project.power_cost != null && project.power_currency}· {money(
							project.power_cost,
							project.power_currency
						)} power{/if}
				</p>
			</div>
			{#if confirmProjectDelete}
				<ConfirmInline
					message="Delete the project? Its prints stay."
					busy={view.busy === 'project'}
					onconfirm={removeProject}
					oncancel={() => (confirmProjectDelete = false)}
				/>
			{:else}
				<div class="flex flex-wrap gap-1">
					<button
						type="button"
						class="rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white"
						onclick={() => {
							newName = project.name;
							renaming = true;
						}}
					>
						Rename
					</button>
					<button
						type="button"
						class="rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white"
						disabled={view.busy === 'project'}
						onclick={() => saveProject({ archived: !project.archived })}
					>
						{project.archived ? 'Unarchive' : 'Archive'}
					</button>
					<button
						type="button"
						class="rounded px-2 py-1 text-sm font-medium text-slate-600 hover:text-red-600 dark:text-slate-400 dark:hover:text-red-400"
						onclick={() => (confirmProjectDelete = true)}
					>
						Delete…
					</button>
				</div>
			{/if}
		</div>
	{/if}
	<ProjectPlan projectId={project.id} spools={view.spools} />
</section>
