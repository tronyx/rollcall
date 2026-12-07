<script lang="ts">
	import {
		MODES,
		THEMES,
		WIDTHS,
		choose,
		chooseWidth,
		savedMode,
		savedTheme,
		savedWidth,
		savedWorkshop,
		type Mode,
		type Width
	} from '#lib/theme.ts';
	import InstallHint from '#lib/components/InstallHint.svelte';

	let theme = $state(savedTheme());
	let mode = $state<Mode>(savedMode());
	let workshop = $state(savedWorkshop());

	let width = $state<Width>(savedWidth());

	$effect(() => choose(theme, mode, workshop));
	$effect(() => chooseWidth(width));

	const legend = 'mb-2 text-xs font-medium text-slate-600 dark:text-slate-300';
</script>

<h2 class="mb-1 font-semibold">Appearance</h2>
<p class="mb-4 text-sm text-slate-600 dark:text-slate-300">
	Colors, light or dark, workshop mode and page width, for this browser. Each other device keeps its
	own.
</p>

<fieldset class="mb-5">
	<legend class={legend}>Mode</legend>
	<div class="inline-flex rounded-lg bg-raised p-1 ring-1 ring-line">
		{#each MODES as m (m.id)}
			<label
				class="flex cursor-pointer items-center rounded-md px-3 py-1.5 text-sm font-medium has-checked:bg-white has-checked:text-orange-800 has-checked:shadow-sm has-checked:ring-1 has-checked:ring-line-strong has-focus-visible:outline-2 has-focus-visible:outline-orange-500 dark:has-checked:bg-slate-950 dark:has-checked:text-orange-300"
			>
				<input type="radio" name="mode" value={m.id} bind:group={mode} class="sr-only" />
				{m.label}
			</label>
		{/each}
	</div>
</fieldset>

<fieldset class="mb-5">
	<legend class={legend}>Page width</legend>
	<div class="inline-flex rounded-lg bg-raised p-1 ring-1 ring-line">
		{#each WIDTHS as w (w.id)}
			<label
				class="flex cursor-pointer items-center rounded-md px-3 py-1.5 text-sm font-medium has-checked:bg-white has-checked:text-orange-800 has-checked:shadow-sm has-checked:ring-1 has-checked:ring-line-strong has-focus-visible:outline-2 has-focus-visible:outline-orange-500 dark:has-checked:bg-slate-950 dark:has-checked:text-orange-300"
			>
				<input type="radio" name="width" value={w.id} bind:group={width} class="sr-only" />
				{w.label}
			</label>
		{/each}
	</div>
	<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
		On a big screen: Wide uses three quarters of it and Full all of it, with more spool cards to a
		row.
	</p>
</fieldset>

<fieldset class="mb-5">
	<legend class={legend}>Theme</legend>
	<!-- As many columns as fit the names, so none is cut short at any text size. -->
	<div class="grid grid-cols-[repeat(auto-fill,minmax(9.5rem,1fr))] gap-3">
		{#each THEMES as t (t.id)}
			<label
				class="flex cursor-pointer items-center gap-3 rounded-xl p-3 ring-1 ring-line-strong has-checked:bg-raised has-checked:ring-2 has-checked:ring-orange-600 has-focus-visible:outline-2 has-focus-visible:outline-orange-500 hover:bg-raised dark:has-checked:ring-orange-400"
			>
				<input
					type="radio"
					name="theme"
					value={t.id}
					checked={theme.id === t.id}
					onchange={() => (theme = t)}
					class="peer sr-only"
				/>
				<!-- The theme's own color, with a tick on the one that's on. -->
				<span
					class="flex size-9 shrink-0 items-center justify-center rounded-full text-transparent ring-1 ring-black/15 peer-checked:text-white dark:ring-white/20"
					style:background={t.accent}
					aria-hidden="true"
				>
					<svg
						viewBox="0 0 24 24"
						class="size-5"
						fill="none"
						stroke="currentColor"
						stroke-width="3"
						stroke-linecap="round"
						stroke-linejoin="round"
					>
						<path d="M5.5 12.5l4.2 4.2L18.5 7.5" />
					</svg>
				</span>
				<span class="min-w-0 truncate text-sm font-semibold">{t.name}</span>
			</label>
		{/each}
	</div>
	<p class="mt-3 text-xs text-slate-500 dark:text-slate-400">
		Colors inspired by each printer maker. Rollcall isn't affiliated with any of them.
	</p>
</fieldset>

<fieldset class="mb-5">
	<legend class={legend}>At the printer</legend>
	<label
		class="flex cursor-pointer items-center gap-3 rounded-xl p-3 ring-1 ring-line-strong has-focus-visible:outline-2 has-focus-visible:outline-orange-500"
	>
		<span class="min-w-0 flex-1">
			<span class="block text-sm font-semibold">Workshop mode</span>
			<span class="mt-0.5 block text-sm text-slate-600 dark:text-slate-300">
				Bigger text and buttons and stronger contrast, for bright light, dusty hands or gloves.
			</span>
		</span>
		<input type="checkbox" role="switch" bind:checked={workshop} class="peer sr-only" />
		<!-- The switch: its knob moves and the word changes, so it isn't told by color alone. -->
		<span
			class="relative h-7 w-12 shrink-0 rounded-full bg-slate-400 transition-colors peer-checked:bg-orange-700 dark:bg-slate-600 dark:peer-checked:bg-orange-500 peer-checked:*:translate-x-5"
			aria-hidden="true"
		>
			<span
				class="absolute top-0.5 left-0.5 size-6 rounded-full bg-white shadow-sm transition-transform"
			></span>
		</span>
		<span class="w-6 shrink-0 text-xs font-semibold" aria-hidden="true">
			{workshop ? 'On' : 'Off'}
		</span>
	</label>
</fieldset>

<InstallHint />
