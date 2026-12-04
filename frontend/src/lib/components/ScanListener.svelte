<script lang="ts">
	import { scanned } from '#lib/state/scan.svelte.ts';
	import { WedgeDetector } from '#lib/util/scan.ts';

	// A USB or Bluetooth scanner types the code and Enter, faster than a person.
	const detector = new WedgeDetector();

	function onkeydown(e: KeyboardEvent) {
		if (e.ctrlKey || e.metaKey || e.altKey) return;
		// In a field, the scanner types into it as usual.
		const t = e.target as HTMLElement | null;
		if (t?.closest?.('input, textarea, select, [contenteditable=""], [contenteditable="true"]'))
			return;
		const code = detector.feed(e.key, e.timeStamp || performance.now());
		if (code) {
			e.preventDefault();
			scanned.text = code;
		}
	}
</script>

<svelte:window {onkeydown} />
