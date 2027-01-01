<script lang="ts">
	// How to have the slicer log each print: the script and its settings file
	// to download, and the line that runs it. The token is in the file: a
	// slicer saves the line in every G-code and project file.
	import { asset, resolve } from '$app/paths';
	import { page } from '$app/state';
	import { copyText } from '#lib/util/clipboard.ts';

	const scriptLine = '"/usr/bin/python3" "/path/to/rollcall-print.py"';
	// Rollcall's address, with the sub-path it may be under. The script knows
	// the token's placeholder, and asks for the real one while it's there.
	const settingsFile = $derived(
		'data:application/json,' +
			encodeURIComponent(
				JSON.stringify(
					{
						url: page.url.origin + resolve('/').replace(/\/$/, ''),
						token: 'PASTE-YOUR-TOKEN-HERE'
					},
					null,
					2
				) + '\n'
			)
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
				Download <a href={settingsFile} download="rollcall-print.json" class="tap-pad link-action">
					rollcall-print.json
				</a> into the same folder. It has this Rollcall's address.
			</li>
			<li>
				Create an API token under <a href={resolve('/settings') + '#account'} class="link-action">
					Settings › Your account
				</a>, open <code>rollcall-print.json</code> in a text editor, and put the token in place of
				<code>PASTE-YOUR-TOKEN-HERE</code>.
			</li>
			<li>
				In the slicer, open the process settings, then <strong>
					Others › Post-processing Scripts
				</strong>, and add this line, with the real paths:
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
		<div class="space-y-1">
			<p>
				<strong>Is there a Rollcall Connector on your network?</strong> It can pass the slices on,
				and then the script needs no token. First, an admin chooses an account under
				<strong>Log its slices under</strong>, in Settings › Apps and printers. Then, in place of
				steps 2 and 3:
			</p>
			<ul class="list-disc space-y-1 pl-5">
				<li>
					<strong>The Windows app, on this same PC:</strong> add <code>--connector</code> to the end
					of the line in step 4. It needs no <code>rollcall-print.json</code>.
				</li>
				<li>
					<strong>In Docker:</strong> add this computer under <strong>Slices</strong> on the
					Rollcall Connector's page, and put the <code>rollcall-print.json</code> from there next to the
					script.
				</li>
			</ul>
		</div>
		<p>
			<strong>Is your token in the slicer's line, after <code>--token</code>?</strong> Slicers save
			that line in your G-code and project files (3MF), so anyone you share one with can read the
			token. Delete that token in Rollcall, put a new one in <code>rollcall-print.json</code>, and
			take <code>--url</code> and <code>--token</code> out of the line.
		</p>
		<p class="text-xs text-slate-500 dark:text-slate-400">
			A preset is logged by itself when its filament has one open spool (or one sealed spool).
			Otherwise the print waits here for you to pick one. If you only export what you print, add
			<code>--printed</code> to the line to take the filament straight away. A slice that isn't printed
			goes after 7 days.
		</p>
	</div>
</details>
