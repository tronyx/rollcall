import { CLIENT_ID, serverUrl } from '#lib/api/client.ts';
import { parseChange, wants } from '#lib/util/live.ts';

interface Listener {
	topics: readonly string[] | null;
	run: () => void;
}

const listeners = new Set<Listener>();
let source: EventSource | null = null;
let retry: ReturnType<typeof setTimeout> | null = null;
let retryDelay = 5000;
let opened = false;

function everyone() {
	for (const l of listeners) l.run();
}

function connect() {
	if (source || listeners.size === 0 || typeof EventSource === 'undefined') return;
	const s = new EventSource(serverUrl('/api/events'));
	source = s;
	s.addEventListener('open', () => {
		retryDelay = 5000;
		// After a dropped connection, changes may have been missed.
		if (opened) everyone();
		opened = true;
	});
	s.addEventListener('change', (e) => {
		const change = parseChange((e as MessageEvent<string>).data);
		if (!change) return;
		for (const l of listeners) if (wants(l.topics, change, CLIENT_ID)) l.run();
	});
	s.addEventListener('error', () => {
		// The browser retries a dropped stream itself, but gives up on an error
		// response (like being signed out); then try again later.
		if (s.readyState !== EventSource.CLOSED) return;
		source = null;
		if (retry || listeners.size === 0) return;
		retry = setTimeout(() => {
			retry = null;
			connect();
		}, retryDelay);
		retryDelay = Math.min(retryDelay * 2, 60_000);
	});
}

function disconnect() {
	source?.close();
	source = null;
	opened = false;
	if (retry) clearTimeout(retry);
	retry = null;
}

/**
 * Calls `fn` when another tab or account changes something under `topics`
 * (the first part of the API path, like `spools`; null for anything),
 * waiting `delay` ms so a burst of changes reloads once. Returns the
 * function that stops listening; return it from `onMount`.
 */
export function onLiveChange(
	topics: readonly string[] | null,
	fn: () => void,
	delay = 300
): () => void {
	let timer: ReturnType<typeof setTimeout> | null = null;
	const listener: Listener = {
		topics,
		run: () => {
			if (timer) clearTimeout(timer);
			timer = setTimeout(() => {
				timer = null;
				fn();
			}, delay);
		}
	};
	listeners.add(listener);
	connect();
	return () => {
		if (timer) clearTimeout(timer);
		listeners.delete(listener);
		if (listeners.size === 0) disconnect();
	};
}
