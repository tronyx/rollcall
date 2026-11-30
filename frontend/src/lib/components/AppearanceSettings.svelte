<script lang="ts">
	import { MODES, THEMES, choose, savedMode, savedTheme, type Mode } from '#lib/theme.ts';

	let theme = $state(savedTheme());
	let mode = $state<Mode>(savedMode());

	$effect(() => choose(theme, mode));
</script>

<h2 class="mb-1 font-semibold">Appearance</h2>
<p class="mb-4 text-sm text-slate-600 dark:text-slate-300">
	Colors and light or dark, for this browser. Each other device keeps its own.
</p>

<fieldset class="mb-5">
	<legend class="mb-2 text-xs font-medium text-slate-600 dark:text-slate-300">Mode</legend>
	<div
		class="inline-flex rounded-lg bg-slate-100 p-1 ring-1 ring-slate-200 dark:bg-slate-800 dark:ring-slate-700"
	>
		{#each MODES as m (m.id)}
			<label
				class="cursor-pointer rounded-md px-3 py-1.5 text-sm font-medium has-checked:bg-white has-checked:text-orange-800 has-checked:shadow-sm has-focus-visible:outline-2 has-focus-visible:outline-orange-500 dark:has-checked:bg-slate-900 dark:has-checked:text-orange-300"
			>
				<input type="radio" name="mode" value={m.id} bind:group={mode} class="sr-only" />
				{m.label}
			</label>
		{/each}
	</div>
</fieldset>

<fieldset>
	<legend class="mb-2 text-xs font-medium text-slate-600 dark:text-slate-300">Theme</legend>
	<div class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-4">
		{#each THEMES as t (t.id)}
			<label
				class="flex cursor-pointer items-center gap-3 rounded-xl p-3 ring-1 ring-slate-200 has-checked:ring-2 has-checked:ring-orange-500 has-focus-visible:outline-2 has-focus-visible:outline-orange-500 hover:bg-slate-50 dark:ring-slate-700 dark:hover:bg-slate-800"
			>
				<input
					type="radio"
					name="theme"
					value={t.id}
					checked={theme.id === t.id}
					onchange={() => (theme = t)}
					class="sr-only"
				/>
				<span
					class="flex size-9 shrink-0 overflow-hidden rounded-full ring-1 ring-black/10 dark:ring-white/15"
					aria-hidden="true"
				>
					<span class="w-1/2" style:background="#ffffff"></span>
					<span class="w-1/2" style:background={t.night}></span>
				</span>
				<span class="min-w-0">
					<span class="block truncate text-sm font-semibold">{t.name}</span>
					<span class="mt-1 block h-1.5 w-10 rounded-full" style:background={t.accent}></span>
				</span>
			</label>
		{/each}
	</div>
	<p class="mt-3 text-xs text-slate-500 dark:text-slate-400">
		Colors inspired by each printer maker. Rollcall isn't affiliated with any of them.
	</p>
</fieldset>
