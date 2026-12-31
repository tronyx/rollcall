<script lang="ts">
	import { api, errorText } from '../api.ts';
	import Message from './Message.svelte';

	let { ondone }: { ondone: () => void } = $props();
	const uid = $props.id();

	let code = $state('');
	let password = $state('');
	let again = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		if (password !== again) {
			error = "The passwords don't match.";
			return;
		}
		busy = true;
		try {
			await api.setup(code.trim(), password);
			ondone();
		} catch (err) {
			error = errorText(err);
		} finally {
			busy = false;
		}
	}
</script>

<form onsubmit={submit} class="card space-y-4 p-6 shadow-xl">
	<div>
		<h1 class="text-lg font-semibold" tabindex="-1">Set a password</h1>
		<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
			This page needs a password. Anyone on your network who has it can change which printers
			Rollcall can reach.
		</p>
	</div>
	<div>
		<label for="{uid}-code" class="field-label">Setup code</label>
		<input
			id="{uid}-code"
			type="text"
			bind:value={code}
			aria-describedby="{uid}-code-help"
			autocomplete="off"
			autocapitalize="characters"
			spellcheck="false"
			required
			placeholder="XXXX-XXXX-XXXX"
			class="field mt-1 w-full font-mono uppercase"
		/>
		<p id="{uid}-code-help" class="mt-1 text-xs text-slate-500 dark:text-slate-400">
			The Rollcall Connector wrote it to its log when it started. Look in its container's log, for
			example with <code>docker logs &lt;container name&gt;</code>.
		</p>
	</div>
	<div>
		<label for="{uid}-password" class="field-label">Password</label>
		<input
			id="{uid}-password"
			type="password"
			bind:value={password}
			aria-describedby="{uid}-password-help"
			autocomplete="new-password"
			required
			minlength="12"
			maxlength="200"
			class="field mt-1 w-full"
		/>
		<p id="{uid}-password-help" class="mt-1 text-xs text-slate-500 dark:text-slate-400">
			At least 12 characters.
		</p>
	</div>
	<label class="block">
		<span class="field-label">Password again</span>
		<input
			type="password"
			bind:value={again}
			autocomplete="new-password"
			required
			class="field mt-1 w-full"
		/>
	</label>
	{#if error}<Message kind="error">{error}</Message>{/if}
	<button type="submit" disabled={busy} class="btn-primary w-full">Set the password</button>
</form>
