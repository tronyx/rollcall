<script lang="ts">
	import { api, errorText } from '../api.ts';
	import Message from './Message.svelte';

	let {
		name: saved,
		password = true,
		onchange
	}: {
		name: string;
		/** Whether the page has a password to change. */
		password?: boolean;
		onchange: () => unknown;
	} = $props();
	const uid = $props.id();

	// What is typed, kept while the page asks for the state again.
	let name = $state('');
	let editing = $state(false);
	let naming = $state(false);
	let nameError = $state<string | null>(null);
	let named = $state<string | null>(null);

	let current = $state('');
	let next = $state('');
	let again = $state('');
	let changing = $state(false);
	let passwordError = $state<string | null>(null);
	let changed = $state<string | null>(null);

	$effect.pre(() => {
		if (!editing) name = saved;
	});

	async function rename(e: SubmitEvent) {
		e.preventDefault();
		naming = true;
		nameError = null;
		named = null;
		try {
			await api.name(name);
			// The field follows the saved name again only once the page has
			// it, so it doesn't show the old one in between.
			await onchange();
			editing = false;
			named = 'Name saved.';
		} catch (err) {
			nameError = errorText(err);
		} finally {
			naming = false;
		}
	}

	async function changePassword(e: SubmitEvent) {
		e.preventDefault();
		passwordError = null;
		changed = null;
		if (next !== again) {
			passwordError = "The new passwords don't match.";
			return;
		}
		changing = true;
		try {
			await api.password(current, next);
			current = next = again = '';
			changed = 'Password changed. Everyone else who was signed in is signed out.';
		} catch (err) {
			passwordError = errorText(err);
		} finally {
			changing = false;
		}
	}
</script>

<section class="card space-y-6">
	<form onsubmit={rename} class="space-y-3">
		<h2 class="font-semibold">This Rollcall Connector</h2>
		<div>
			<label for="{uid}-name" class="field-label">Name</label>
			<input
				id="{uid}-name"
				type="text"
				bind:value={name}
				oninput={() => (editing = true)}
				aria-describedby="{uid}-name-help"
				required
				maxlength="64"
				class="field mt-1 w-full"
			/>
			<p id="{uid}-name-help" class="mt-1 text-xs text-slate-500 dark:text-slate-400">
				A name for this Rollcall Connector on its own page, such as the room it is in. Rollcall
				keeps the name you gave it there.
			</p>
		</div>
		{#if nameError}<Message kind="error">{nameError}</Message>{/if}
		{#if named}<Message kind="success">{named}</Message>{/if}
		<button type="submit" disabled={naming} class="btn-outline">Save name</button>
	</form>

	{#if password}
		<form onsubmit={changePassword} class="space-y-3">
			<h2 class="font-semibold">Change password</h2>
			<input type="text" autocomplete="username" value="rollcall-connector" hidden readonly />
			<div>
				<label for="{uid}-current" class="field-label">Current password</label>
				<input
					id="{uid}-current"
					type="password"
					bind:value={current}
					autocomplete="current-password"
					required
					class="field mt-1 w-full"
				/>
			</div>
			<div class="grid gap-3 sm:grid-cols-2">
				<div>
					<label for="{uid}-new" class="field-label">New password</label>
					<input
						id="{uid}-new"
						type="password"
						bind:value={next}
						autocomplete="new-password"
						required
						minlength="12"
						maxlength="200"
						class="field mt-1 w-full"
					/>
				</div>
				<div>
					<label for="{uid}-again" class="field-label">New password again</label>
					<input
						id="{uid}-again"
						type="password"
						bind:value={again}
						autocomplete="new-password"
						required
						class="field mt-1 w-full"
					/>
				</div>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">At least 12 characters.</p>
			{#if passwordError}<Message kind="error">{passwordError}</Message>{/if}
			{#if changed}<Message kind="success">{changed}</Message>{/if}
			<button type="submit" disabled={changing} class="btn-outline">Change password</button>
		</form>
	{/if}
</section>
