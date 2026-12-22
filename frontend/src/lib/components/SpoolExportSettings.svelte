<script lang="ts">
	import { resolve } from '$app/paths';
	import { api } from '#lib/api/client.ts';
</script>

<h2 class="font-semibold">Spreadsheet</h2>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	Your spools as a CSV file, for Excel, Numbers or Google Sheets. Spools shared with you aren't
	included.
</p>
<div class="mt-3">
	<a href={api.spoolsCsvUrl()} download class="btn-outline inline-block">Download spools (CSV)</a>
</div>

<h3 class="mt-4 text-sm font-semibold">For HueForge</h3>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	Your filaments in HueForge's filament library layout, to load into HueForge. Only filaments with a
	color and a TD value are in it, and not two-color ones; the ones you have in stock are marked as
	owned.
</p>
<div class="mt-2">
	<a href={api.hueforgeCsvUrl()} download class="btn-outline inline-block">
		Download for HueForge (CSV)
	</a>
</div>

<p class="mt-4 text-xs text-slate-500 dark:text-slate-400">
	To add spools from a file, such as an export from Spoolman, select <strong>+ Add spool</strong> on
	the Spools page, then
	<a
		href="{resolve('/')}?import"
		class="font-semibold text-accent-700 hover:underline dark:text-accent-400"
	>
		Import a file
	</a>.
</p>
