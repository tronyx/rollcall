<script lang="ts">
	import { api, errorText } from '../api.ts';
	import Message from './Message.svelte';

	let { ondone, notice = null }: { ondone: () => void; notice?: string | null } = $props();

	let password = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		error = null;
		busy = true;
		try {
			await api.login(password);
			ondone();
		} catch (err) {
			error = errorText(err);
		} finally {
			busy = false;
		}
	}
</script>

<form onsubmit={submit} class="card space-y-4 p-6 shadow-xl">
	<h1 class="text-lg font-semibold" tabindex="-1">Sign in</h1>
	{#if notice}<Message>{notice}</Message>{/if}
	<label class="block">
		<span class="field-label">Password</span>
		<input
			type="password"
			bind:value={password}
			autocomplete="current-password"
			required
			class="field mt-1 w-full"
		/>
	</label>
	{#if error}<Message kind="error">{error}</Message>{/if}
	<button type="submit" disabled={busy} class="btn-primary w-full">Sign in</button>
</form>
