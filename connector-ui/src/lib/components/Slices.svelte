<script lang="ts">
	import { api, errorText, timeText, type Slices } from '../api.ts';
	import Message from './Message.svelte';

	let { slices, onchange }: { slices: Slices; onchange: () => unknown } = $props();
	const uid = $props.id();

	/** The settings file's name: the script looks for it next to itself. */
	const FILE = 'rollcall-print.json';

	/** What goes in the slicer for an app on this computer. */
	const LINE = '"C:\\Path\\To\\python.exe" "C:\\Path\\To\\rollcall-print.py" --connector';
	let copied = $state<'yes' | 'no' | null>(null);

	async function copy() {
		copied = null;
		try {
			await navigator.clipboard.writeText(LINE);
			copied = 'yes';
		} catch (_) {
			copied = 'no';
		}
	}

	let name = $state('');
	let adding = $state(false);
	let addError = $state<string | null>(null);
	/** The computer just added, while its file can still be downloaded. */
	let made = $state<{ id: string; name: string; file: string } | null>(null);
	let removing = $state<string | null>(null);
	let busy = $state(false);
	let removeError = $state<string | null>(null);

	async function add(e: SubmitEvent) {
		e.preventDefault();
		adding = true;
		addError = null;
		try {
			const { id, code, fingerprint } = await api.addComputer(name);
			const settings = { connector: location.origin, fingerprint, code };
			made = { id, name: name.trim(), file: JSON.stringify(settings, null, 2) + '\n' };
			name = '';
			await onchange();
		} catch (err) {
			addError = errorText(err);
		} finally {
			adding = false;
		}
	}

	function download() {
		if (!made) return;
		const url = URL.createObjectURL(new Blob([made.file], { type: 'application/json' }));
		const a = document.createElement('a');
		a.href = url;
		a.download = FILE;
		a.click();
		// Once the browser has taken it.
		setTimeout(() => URL.revokeObjectURL(url), 10_000);
	}

	async function remove(id: string) {
		busy = true;
		removeError = null;
		try {
			await api.removeComputer(id);
			removing = null;
			if (made?.id === id) made = null;
			await onchange();
		} catch (err) {
			removeError = errorText(err);
		} finally {
			busy = false;
		}
	}
</script>

<section class="card space-y-4">
	<div>
		<h2 class="font-semibold">Slices</h2>
		<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
			The slicer script {slices.local ? 'on this PC' : 'on a computer here'} can hand its slices to this
			Rollcall Connector, which passes them on to Rollcall.
		</p>
	</div>

	{#if slices.waiting > 0}
		<Message>
			{slices.waiting === 1 ? '1 slice is waiting' : `${slices.waiting} slices are waiting`} to go to
			Rollcall.{slices.why ? ` ${slices.why}` : ''}
		</Message>
	{/if}
	{#if slices.dropped}<Message>{slices.dropped}</Message>{/if}
	{#if slices.last}
		<p class="text-sm">
			Last sent: <span class="break-all">{slices.last.name}</span>, {timeText(slices.last.at)}
		</p>
	{/if}

	{#if slices.local}
		<div class="space-y-3 text-sm">
			<p>
				Download rollcall-print.py from the Prints page in Rollcall. Then put this line in your
				slicer, under Process, Others, Post-processing Scripts, with the folders where Python and
				the script are on this PC:
			</p>
			<pre
				class="overflow-x-auto rounded-xl bg-raised p-3 font-mono text-xs whitespace-pre-wrap">{LINE}</pre>
			<button type="button" class="btn-outline" onclick={copy}>Copy the line</button>
			{#if copied}<Message kind={copied === 'yes' ? 'success' : 'error'}>
					{copied === 'yes' ? 'Copied.' : "The line couldn't be copied. Select it and copy it."}
				</Message>{/if}
			<p class="text-slate-600 dark:text-slate-400">
				It needs no address and no token. This app has to be running when you slice.
			</p>
		</div>
	{:else}
		{#if slices.computers.length}
			<ul class="divide-y divide-line-soft">
				{#each slices.computers as c (c.id)}
					<li class="space-y-3 py-3">
						<div class="flex items-center justify-between gap-3">
							<div class="min-w-0">
								<p class="truncate text-sm font-medium">{c.name}</p>
								<p class="text-xs text-slate-500 dark:text-slate-400">Added {timeText(c.added)}</p>
							</div>
							{#if removing !== c.id}
								<button
									type="button"
									class="btn-outline shrink-0"
									aria-label="Remove {c.name}"
									onclick={() => {
										removing = c.id;
										removeError = null;
									}}
								>
									Remove
								</button>
							{/if}
						</div>
						{#if removing === c.id}
							<div class="space-y-3 rounded-xl bg-raised p-3 text-sm">
								<p>
									Remove {c.name}? Its settings file stops working, and slices from it that are
									still waiting are dropped.
								</p>
								{#if removeError}<Message kind="error">{removeError}</Message>{/if}
								<div class="flex flex-wrap gap-2">
									<button
										type="button"
										class="btn-primary"
										disabled={busy}
										onclick={() => remove(c.id)}
									>
										Yes, remove
									</button>
									<button
										type="button"
										class="btn-outline"
										disabled={busy}
										onclick={() => (removing = null)}
									>
										Cancel
									</button>
								</div>
							</div>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}

		{#if made}
			<div class="space-y-3 rounded-xl bg-raised p-3 text-sm" role="status">
				<p>
					<span class="font-medium">{made.name}</span> is added. Download its settings file now: it can't
					be shown again. Put it on that computer, in the same folder as rollcall-print.py.
				</p>
				<div class="flex flex-wrap gap-2">
					<button type="button" class="btn-primary" onclick={download}>
						Download the settings file
					</button>
					<button type="button" class="btn-outline" onclick={() => (made = null)}>Done</button>
				</div>
			</div>
		{:else}
			<form onsubmit={add} class="space-y-3">
				<div>
					<label for="{uid}-name" class="field-label">Computer's name</label>
					<input
						id="{uid}-name"
						type="text"
						bind:value={name}
						required
						maxlength="64"
						class="field mt-1 w-full"
					/>
				</div>
				{#if addError}<Message kind="error">{addError}</Message>{/if}
				<button type="submit" disabled={adding} class="btn-outline">Add a computer</button>
			</form>
		{/if}
	{/if}
</section>
