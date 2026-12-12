import { CLIENT_ID, serverUrl } from '#lib/api/client.ts';
import { parseChange, wants } from '#lib/util/live.ts';

/** Every topic at once: the stream was down for a while, so anything may have changed. */
export const EVERYTHING = '*';

interface Listener {
	topics: readonly string[] | null;
	run: (topic: string) => void;
}

const listeners = new Set<Listener>();
let source: EventSource | null = null;
let retry: ReturnType<typeof setTimeout> | null = null;
let retryDelay = 5000;
let opened = false;

/** Whether live updates are coming in, for a page that shows it (Activity). */
export type LiveStatus = 'connecting' | 'connected' | 'reconnecting';
let status: LiveStatus = 'connecting';
const statusListeners = new Set<(s: LiveStatus) => void>();
function setStatus(s: LiveStatus) {
	if (s === status) return;
	status = s;
	for (const fn of statusListeners) fn(s);
}

function everyone() {
	for (const l of listeners) l.run(EVERYTHING);
}

function connect() {
	if (source || listeners.size === 0 || typeof EventSource === 'undefined') return;
	const s = new EventSource(serverUrl('/api/events'));
	source = s;
	if (!opened) setStatus('connecting');
	s.addEventListener('open', () => {
		retryDelay = 5000;
		setStatus('connected');
		// After a dropped connection, changes may have been missed.
		if (opened) everyone();
		opened = true;
	});
	s.addEventListener('change', (e) => {
		const change = parseChange((e as MessageEvent<string>).data);
		if (!change) return;
		for (const l of listeners) {
			if (wants(l.topics, change, CLIENT_ID)) l.run(change.topic);
		}
	});
	s.addEventListener('error', () => {
		setStatus('reconnecting');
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
	setStatus('connecting');
	if (retry) clearTimeout(retry);
	retry = null;
}

/**
 * Calls `fn` when another tab or account changes something under `topics`
 * (the first part of the API path, like `spools`; null for anything),
 * waiting `delay` ms so a burst of changes reloads once. `fn` is given the
 * topics that changed in that time, so it can reload only what they name;
 * `EVERYTHING` is among them after the connection was down. This tab's own
 * changes aren't among them: the server leaves the sender out. Returns the
 * function that stops listening; return it from `onMount`.
 */
export function onLiveChange(
	topics: readonly string[] | null,
	fn: (changed: ReadonlySet<string>) => void,
	delay = 300
): () => void {
	let timer: ReturnType<typeof setTimeout> | null = null;
	let changed = new Set<string>();
	const listener: Listener = {
		topics,
		run: (topic) => {
			changed.add(topic);
			if (timer) clearTimeout(timer);
			timer = setTimeout(() => {
				timer = null;
				const seen = changed;
				changed = new Set();
				fn(seen);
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

/**
 * Calls `fn` with the connection's status now and each time it changes:
 * connecting, connected, or reconnecting after it dropped. Returns the
 * function that stops it.
 */
export function onLiveStatus(fn: (s: LiveStatus) => void): () => void {
	statusListeners.add(fn);
	fn(status);
	return () => statusListeners.delete(fn);
}

/** Whether a set of changed topics has any of `topics` (or says everything may have changed). */
export function touches(changed: ReadonlySet<string>, ...topics: string[]): boolean {
	return changed.has(EVERYTHING) || topics.some((t) => changed.has(t));
}
