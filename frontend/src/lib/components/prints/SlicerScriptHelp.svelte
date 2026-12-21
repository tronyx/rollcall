<script lang="ts">
	// How to have the slicer log each print: the script to download and the
	// line that runs it.
	import { asset, resolve } from '$app/paths';
	import { page } from '$app/state';
	import { copyText } from '#lib/util/clipboard.ts';

	const scriptLine = $derived(
		`"python3" "/path/to/rollcall-print.py" --url ${page.url.origin} --token YOUR_TOKEN`
	);
	let copied = $state<'yes' | 'no' | null>(null);

	async function copy() {
		copied = (await copyText(scriptLine)) ? 'yes' : 'no';
		setTimeout(() => (copied = null), 3000);
	}
</script>

<!-- The prints it sends are refused from a view-only account. -->
<details class="card mb-4" data-write>
	<summary class="tap-pad cursor-pointer font-semibold">
		Log prints from your slicer with a script
	</summary>
	<div class="mt-3 space-y-3 text-sm text-slate-700 dark:text-slate-300">
		<p>
			OrcaSlicer and Bambu Studio can run a script each time they slice or export G-code. Rollcall's
			script sends the grams of each filament here, where the slice waits until it's printed: a
			connected printer reporting it, or <strong>Printed it</strong>, takes them from the right
			spool. Slicing again replaces the waiting slice. It needs Python 3.
		</p>
		<p>
			<strong>Who needs it:</strong> Bambu Lab printers, even connected ones, since most don't share a
			print's grams with Rollcall; and printers that aren't connected. A connected Klipper, Prusa or OctoPrint
			printer reports the grams by itself.
		</p>
		<ol class="list-decimal space-y-2 pl-5">
			<li>
				Download <a href={asset('rollcall-print.py')} download class="tap-pad link-action">
					rollcall-print.py
				</a> and save it somewhere it can stay.
			</li>
			<li>
				Create an API token under <a href={resolve('/settings') + '#account'} class="link-action">
					Settings › Your account
				</a>, and copy it.
			</li>
			<li>
				In the slicer, open the process settings, then <strong>
					Others › Post-processing Scripts
				</strong>, and add this line, with the script's real path and your token:
				<div class="mt-2 flex gap-2">
					<code
						class="min-w-0 flex-1 overflow-x-auto rounded-lg bg-slate-100 px-3 py-2 text-xs whitespace-nowrap select-all dark:bg-slate-800"
					>
						{scriptLine}
					</code>
					<button type="button" class="link-action" onclick={copy}>
						{copied === 'yes' ? 'Copied' : copied === 'no' ? 'Select it to copy' : 'Copy'}
					</button>
				</div>
				<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
					On Windows, use the full path to <code>python.exe</code>. Save the process preset so every
					print uses it.
				</p>
			</li>
			<li>
				So Rollcall knows which spool a print used, <strong>export the filament's preset</strong> from
				its tuned settings on the spool page, or pick the spool here the first time. Rollcall remembers
				the preset after that.
			</li>
		</ol>
		<p class="text-xs text-slate-500 dark:text-slate-400">
			A preset is logged by itself when its filament has one open spool (or one sealed spool).
			Otherwise the print waits here for you to pick one. If you only export what you print, add
			<code>--printed</code> to the line to take the filament straight away. A slice that isn't printed
			goes after 7 days.
		</p>
	</div>
</details>
