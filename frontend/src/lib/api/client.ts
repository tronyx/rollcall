import { asset } from '$app/paths';
import { newClientId } from '#lib/util/live.ts';
import { errorMessage } from '#lib/util/apiError.ts';
import type {
	AdminSettings,
	EmailInvoice,
	InvoiceEmailSettings,
	EtsyStatus,
	SaveEtsy,
	EtsySync,
	WooStatus,
	SaveWoo,
	WooSync,
	StripeStatus,
	SaveStripe,
	NewStripeLink,
	MadeQuoteLink,
	CustomerQuoteView,
	QuoteLinksEnabled,
	AiSettings,
	AiStatus,
	LabelPhoto,
	BatchResult,
	SpoolBatch,
	SaveAiSettings,
	LoggingSettings,
	UpdateLoggingSettings,
	RetentionSettings,
	UpdateRetentionSettings,
	ExchangeRates,
	UpdateExchangeRates,
	UpdateStatus,
	About,
	ServerTime,
	BackupCheck,
	BackupFile,
	BackupOverview,
	BackupRemote,
	BackupSettings,
	Job,
	JobKind,
	SaveBackupRemote,
	Restored,
	LabelTemplate,
	CatalogSearch,
	SaveLabelTemplate,
	ApiToken,
	CreateApiToken,
	AuthStatus,
	Credentials,
	Registration,
	NewApiToken,
	Helper,
	NewSpoolmanToken,
	PairingCode,
	RemovedHelper,
	NewUser,
	Role,
	User,
	AppSettings,
	Brand,
	CreateSpool,
	CustomField,
	SaveCustomField,
	Equipment,
	EquipmentFilter,
	Filament,
	HumidityReading,
	InventoryStats,
	Activity,
	Location,
	LocationShare,
	ShareAccess,
	ShopAccess,
	ShopInvitation,
	ShopInvite,
	ShopMember,
	Material,
	MaterialDefaults,
	NewMaterial,
	KnownSpool,
	NewReusableSpool,
	ReusableSpool,
	NewHumidityReading,
	NewLocation,
	NewLocations,
	NewPrinter,
	SaveConnection,
	DiscoveryResult,
	ScanRange,
	Photo,
	Print,
	NotificationChannel,
	SaveChannel,
	Integrations,
	SaveIntegrations,
	MqttInput,
	MqttInputs,
	SaveMqttInput,
	PrintFailureReason,
	PrintOutcome,
	Reorder,
	Project,
	NewProject,
	Customer,
	CustomerMatch,
	CustomersImported,
	ImportOrder,
	OrdersImported,
	NewCustomer,
	NewProduct,
	Product,
	NewAddress,
	NewCredit,
	TaxReport,
	NewPayment,
	NewPackage,
	NewParcel,
	NewPaymentMethod,
	SetOrderCosts,
	ShopCosts,
	NewTaxRate,
	OrderTotals,
	TaxRate,
	TaxSettings,
	InvoiceSettings,
	Package,
	PaymentMethod,
	HistoryEntry,
	NewShopMember,
	Order,
	OrderDocument,
	OrderFilament,
	ItemSuggestion,
	OrderBoard,
	OrderFilter,
	OrderStatus,
	NewOrder,
	PlannedFilament,
	PrintSuggestion,
	QueueEntry,
	NewQueueEntry,
	UpdateQueueEntry,
	UsageStats,
	SlicerAccuracy,
	StorageUse,
	AssignSlot,
	SlicerProfile,
	PhotoOwner,
	MachineOwner,
	ParseResult,
	ScanResult,
	OrderItem,
	ParseDraft,
	Printer,
	PrinterConnection,
	PrinterSlot,
	SaveEquipment,
	SaveTunedSettings,
	Spool,
	SpoolFilter,
	SpoolQuery,
	SpoolSummary,
	SpoolmanClient,
	SpoolmanToken,
	TunedSettings,
	FilamentPrices,
	UpdateFilament,
	UpdateSpool,
	WeightAdjustment,
	CheckSpool,
	WeightChange,
	ByHandPrint,
	MoveSpool,
	MovedSpools,
	WeightEvent,
	LibraryModel,
	LibraryModelDetail,
	SaveModel,
	ModelFilter,
	ModelFacets,
	DuplicateFiles,
	ModelBatch,
	LibraryScan,
	Dryer,
	DryingSession,
	LocationHumidity,
	MaintenanceDone,
	MaintenanceEntry,
	MaintenanceTask,
	NewDryer,
	NewMaintenanceEntry,
	SaveMaintenanceTask,
	ReorderOutlook,
	SaveWear,
	SpoolDrying,
	StartDrying,
	Wear
} from './types';

/** The base path Rollcall is served under: empty, or like `/rollcall`. */
export const BASE_PATH = asset('' as Parameters<typeof asset>[0]).replace(/\/$/, '');

/** A path on the Rollcall server, like `/api/photos/1/file`, under the base path. */
export function serverUrl(path: string): string {
	return `${BASE_PATH}${path}`;
}

/** This tab's id, sent as `X-Rollcall-Client` so live updates can skip its own changes. */
export const CLIENT_ID = newClientId();

export class ApiError extends Error {
	constructor(
		public status: number,
		public code: string,
		message: string,
		/** The rest of the error's body, for errors that say more. */
		public data: Record<string, unknown> | null = null
	) {
		super(message);
	}
}

/** How long an ordinary request may take before it is given up on. */
export const TIMEOUT_MS = 20_000;
/** For work that is slow by nature: reading a product page, a model, a restore. */
export const SLOW_TIMEOUT_MS = 120_000;
/** For uploads, which take as long as the file is large. */
export const UPLOAD_TIMEOUT_MS = 15 * 60_000;
/** A request still unanswered after this long shows as slow on the page. */
export const SLOW_AFTER_MS = 6_000;
/** A read that is started again from the slow notice is tried this many times at most. */
const MAX_TRIES = 3;

/** What a request can be told beside its body. */
export interface RequestOptions {
	/** Aborts the request, for one that a newer one replaces. It then fails with the code `aborted`. */
	signal?: AbortSignal;
	/** Milliseconds before it is given up on, in place of the usual time. */
	timeout?: number;
	/** Headers to send beside the usual ones. */
	headers?: Record<string, string>;
	/**
	 * What the request is waiting on, for work that is slow by nature (an AI
	 * model). The slow notice says this in place of "taking longer than usual".
	 */
	waitingFor?: string;
	/**
	 * Milliseconds before it shows as slow, in place of `SLOW_AFTER_MS`, for
	 * work that is known to take longer than that, like listening for printers.
	 * Keep it under `timeout`, or the request ends before it ever shows as slow.
	 */
	slowAfter?: number;
}

/** Whether an error is a request that was cancelled on purpose, which is nothing to show. */
export function isAborted(e: unknown): boolean {
	return e instanceof ApiError && e.code === 'aborted';
}

/** The requests taking longer than usual right now. */
export interface SlowRequests {
	/** Reads: safe to start again. */
	reads: number;
	/** Changes: starting one again could make it twice, so these can only be given up on. */
	writes: number;
	/**
	 * What the slow requests are waiting on, when every one of them is work
	 * that is slow by nature and says so (see `RequestOptions.waitingFor`).
	 */
	waitingFor?: string;
}

interface Pending {
	write: boolean;
	slow: boolean;
	waitingFor?: string;
	/** Stops this try: `retry` starts a read again, `stop` gives up on it. */
	stop: (why: 'retry' | 'stop') => void;
}

const pending = new Set<Pending>();
const watchers = new Set<(s: SlowRequests) => void>();

function slowNow(): SlowRequests {
	let reads = 0;
	let writes = 0;
	const waiting = new Set<string>();
	let unexplained = false;
	for (const p of pending) {
		if (!p.slow) continue;
		if (p.write) writes += 1;
		else reads += 1;
		if (p.waitingFor) waiting.add(p.waitingFor);
		else unexplained = true;
	}
	if (waiting.size && !unexplained) return { reads, writes, waitingFor: [...waiting].join(' ') };
	return { reads, writes };
}

function tellWatchers() {
	const now = slowNow();
	for (const w of watchers) w(now);
}

/**
 * The requests that are taking longer than usual, as a store: `$slowRequests`
 * in a component. The layout shows a notice from it.
 */
export const slowRequests = {
	subscribe(fn: (s: SlowRequests) => void): () => void {
		watchers.add(fn);
		fn(slowNow());
		return () => watchers.delete(fn);
	}
};

/** Starts the slow reads again. Changes are left alone: see `stopWaiting`. */
export function retrySlow() {
	for (const p of [...pending]) if (p.slow && !p.write) p.stop('retry');
}

/** Gives up on every slow request; each fails with the code `timeout`. */
export function stopWaiting() {
	for (const p of [...pending]) if (p.slow) p.stop('stop');
}

const TIMEOUT_MESSAGE =
	"The Rollcall server didn't answer in time. Check the connection and try again.";
const STOPPED_MESSAGE =
	'Stopped waiting for the Rollcall server. If you were saving something, check whether it was saved before trying again.';

type Attempt =
	| { res: Response; text: string | null }
	| { failed: 'timeout' | 'stopped' | 'aborted' | 'retry' | 'network' };

/**
 * One try at a request: the answer and its body (null when the body broke
 * off), or how it ended without one. The time limit covers reading the
 * body too, so a server that stalls halfway through an answer still ends.
 */
async function attempt(
	url: string,
	init: RequestInit,
	write: boolean,
	timeout: number,
	outer: AbortSignal | undefined,
	waitingFor?: string,
	slowAfter: number = SLOW_AFTER_MS
): Promise<Attempt> {
	if (outer?.aborted) return { failed: 'aborted' };
	const controller = new AbortController();
	let ended: 'timeout' | 'stopped' | 'aborted' | 'retry' | null = null;
	const end = (why: Exclude<typeof ended, null>) => {
		if (ended) return;
		ended = why;
		controller.abort();
	};
	// AbortSignal.timeout where there is one (it isn't throttled in a tab in
	// the background the way a timer is); a timer on older browsers.
	let timer: ReturnType<typeof setTimeout> | undefined;
	const onTimeout = () => end('timeout');
	const timed = typeof AbortSignal.timeout === 'function' ? AbortSignal.timeout(timeout) : null;
	if (timed) timed.addEventListener('abort', onTimeout, { once: true });
	else timer = setTimeout(onTimeout, timeout);
	const onOuter = () => end('aborted');
	outer?.addEventListener('abort', onOuter, { once: true });

	const entry: Pending = {
		write,
		slow: false,
		waitingFor,
		stop: (why) => end(why === 'retry' && !write ? 'retry' : 'stopped')
	};
	pending.add(entry);
	const slowTimer = setTimeout(() => {
		entry.slow = true;
		tellWatchers();
	}, slowAfter);
	try {
		const res = await fetch(url, { ...init, signal: controller.signal });
		const text = res.status === 204 ? '' : await res.text().catch(() => null);
		// Stopped while the body was still coming: that, not a broken answer.
		if (text === null && ended) return { failed: ended };
		return { res, text };
	} catch {
		return { failed: ended ?? 'network' };
	} finally {
		clearTimeout(timer);
		clearTimeout(slowTimer);
		timed?.removeEventListener('abort', onTimeout);
		outer?.removeEventListener('abort', onOuter);
		pending.delete(entry);
		if (entry.slow) tellWatchers();
	}
}

// Told the topic (the first part of the path, as live updates name it) of
// each change this tab saves. Live updates leave the sender out, so this is
// how a cache in this tab hears of its own tab's changes.
let onSaved: (topic: string, path: string) => void = () => {};

/**
 * Sets what is called with every change this tab saves: its topic (the
 * first part of the path, as live updates name it) and the path itself.
 */
export function handleSaved(fn: (topic: string, path: string) => void) {
	onSaved = fn;
}

/** `/spools/1/weight?x=1` is under the topic `spools`. */
function topicOf(path: string): string {
	return path.split(/[/?]/)[1] ?? '';
}

async function request<T>(
	method: string,
	path: string,
	body?: unknown,
	opts: RequestOptions = {}
): Promise<T> {
	return (await answered<T>(method, path, body, opts)).data;
}

/** One page of a long list. */
export interface Page<T> {
	items: T[];
	/** Pass as `cursor` for the page after this one; null on the last page. */
	next: string | null;
	/** How many rows match in all, when the server says. */
	total: number | null;
}

/**
 * A list the server gives in pages. The answer is the same array as without
 * paging; where the next page starts and how many rows there are in all come
 * in the `X-Next-Cursor` and `X-Total-Count` headers.
 */
async function paged<T>(path: string, opts?: RequestOptions): Promise<Page<T>> {
	const { data, headers } = await answered<T[]>('GET', path, undefined, opts);
	const total = Number(headers.get('x-total-count') ?? NaN);
	return {
		items: data,
		next: headers.get('x-next-cursor'),
		total: Number.isFinite(total) ? total : null
	};
}

async function answered<T>(
	method: string,
	path: string,
	body?: unknown,
	opts: RequestOptions = {}
): Promise<{ data: T; headers: Headers }> {
	// FormData and Blob bodies carry their own content type.
	const form = body instanceof FormData || body instanceof Blob;
	const headers: Record<string, string> = { ...opts.headers, 'x-rollcall-client': CLIENT_ID };
	if (body !== undefined && !form) headers['content-type'] = 'application/json';
	const init: RequestInit = {
		method,
		headers,
		body: body === undefined ? undefined : form ? (body as BodyInit) : JSON.stringify(body)
	};
	const write = method !== 'GET';
	const timeout = opts.timeout ?? (form ? UPLOAD_TIMEOUT_MS : TIMEOUT_MS);

	let res: Response | undefined;
	let text: string | null = null;
	for (let tries = 1; !res; tries += 1) {
		const a = await attempt(
			serverUrl(`/api${path}`),
			init,
			write,
			timeout,
			opts.signal,
			opts.waitingFor,
			opts.slowAfter
		);
		if ('res' in a) ({ res, text } = a);
		else if (a.failed === 'retry' && tries < MAX_TRIES) continue;
		else if (a.failed === 'aborted') throw new ApiError(0, 'aborted', 'Cancelled.');
		else if (a.failed === 'stopped') throw new ApiError(0, 'timeout', STOPPED_MESSAGE);
		else if (a.failed === 'network') {
			throw new ApiError(0, 'network', "Can't reach the Rollcall server.");
		} else throw new ApiError(0, 'timeout', TIMEOUT_MESSAGE);
	}
	// Signed out (or the session expired): back to the login page.
	if (res.status === 401 && !path.startsWith('/auth/')) onSignedOut();
	const answer = res.headers;
	if (res.status === 204) {
		if (write) onSaved(topicOf(path), path);
		return { data: undefined as T, headers: answer };
	}
	let data: unknown = null;
	let json = false;
	if (text) {
		try {
			data = JSON.parse(text);
			json = true;
		} catch {
			// Not JSON: an error page, or something in between answering.
		}
	}
	if (!res.ok) {
		const err = (data as { error?: { code?: string; message?: string } } | null)?.error;
		// A view-only account tried to change something: said once, by the
		// layout, however the page that asked shows its own errors.
		if (res.status === 403 && err?.code === VIEW_ONLY_CODE) onViewOnly();
		throw new ApiError(
			res.status,
			err?.code ?? 'unknown',
			errorMessage(res.status, err?.code, err?.message),
			data && typeof data === 'object' ? (data as Record<string, unknown>) : null
		);
	}
	if (write) onSaved(topicOf(path), path);
	if (text === null) throw new ApiError(0, 'network', "Can't reach the Rollcall server.");
	// A page where data should be (a proxy's sign-in or error page, say) is
	// not an answer, whatever its status says.
	if (text && !json) {
		throw new ApiError(
			res.status,
			'bad_response',
			"The answer didn't come from Rollcall. Something between this device and the server, such as a proxy or a sign-in page, may be in the way."
		);
	}
	return { data: (text ? data : undefined) as T, headers: answer };
}

/** What `latestOnly` answers for a call that a newer one replaced. */
export const SUPERSEDED = Symbol('superseded');

/**
 * For a request that is made again and again while only the newest answer
 * matters (a search as you type, a page that moves to another spool): each
 * call aborts the one before it, and an older answer that still arrives is
 * dropped. The call resolves to `SUPERSEDED` when a newer one replaced it;
 * its own failures are thrown as usual.
 */
export function latestOnly() {
	let current: AbortController | null = null;
	return async function run<T>(
		fn: (signal: AbortSignal) => Promise<T>
	): Promise<T | typeof SUPERSEDED> {
		current?.abort();
		const mine = new AbortController();
		current = mine;
		try {
			const value = await fn(mine.signal);
			return current === mine ? value : SUPERSEDED;
		} catch (e) {
			if (current !== mine || isAborted(e)) return SUPERSEDED;
			throw e;
		}
	};
}

let onSignedOut = () => {};

/** The error code the server refuses a view-only account's changes with. */
export const VIEW_ONLY_CODE = 'view_only';

let onViewOnly = () => {};

/** Sets what happens when the server refuses a change because the account is view only. */
export function handleViewOnly(fn: () => void) {
	onViewOnly = fn;
}

/** Sets what happens when the server says the session is gone. */
export function handleSignedOut(fn: () => void) {
	onSignedOut = fn;
}

export function toQuery(params: object): string {
	const q = new URLSearchParams();
	for (const [k, v] of Object.entries(params)) {
		if (v === undefined || v === null || v === '' || v === false) continue;
		if (k === 'fields' && typeof v === 'object') {
			// Custom field filters go as `field.<id>=value`.
			for (const [id, value] of Object.entries(v as Record<string, string>)) {
				if (value !== '') q.set(`field.${id}`, value);
			}
			continue;
		}
		q.set(k, String(v));
	}
	const s = q.toString();
	return s ? `?${s}` : '';
}

/** For calls that are slow by nature. */
const SLOW: RequestOptions = { timeout: SLOW_TIMEOUT_MS };
const FINDING_WAIT = 'Rollcall is still looking for printers on your network.';
/** For listening for printers, which takes 6 seconds: slow only well past that. */
const LISTENING: RequestOptions = {
	timeout: SLOW_TIMEOUT_MS,
	waitingFor: FINDING_WAIT,
	slowAfter: 10_000
};
/** For scanning a range for printers, which can take 20 seconds. */
const SCANNING: RequestOptions = {
	timeout: SLOW_TIMEOUT_MS,
	waitingFor: FINDING_WAIT,
	slowAfter: 25_000
};
/** For calls that wait on the AI model, which can take a while to start. */
const AI: RequestOptions = {
	timeout: SLOW_TIMEOUT_MS,
	waitingFor:
		'The AI model is still working. One that was asleep can take a minute or two to start.'
};
/** For reading a label, which the server does itself, with the AI step if set up. */
const LABEL: RequestOptions = {
	timeout: SLOW_TIMEOUT_MS,
	waitingFor:
		'Still reading the label. The first read can take longer while the server downloads its text-reading files.'
};

/** A protected backup's password, as the header a restore carries it in. */
function backupPassword(password: string | undefined): Record<string, string> | undefined {
	return password ? { 'x-backup-password': encodeURIComponent(password) } : undefined;
}

export const api = {
	authStatus: () => request<AuthStatus>('GET', '/auth/status'),
	updateStatus: () => request<UpdateStatus>('GET', '/update'),
	checkForUpdates: () => request<UpdateStatus>('POST', '/update/check'),
	about: () => request<About>('GET', '/about'),
	/**
	 * The server's clock, for countdowns; see `state/serverClock.ts`. Given up
	 * on before it would show as slow on the page.
	 */
	serverTime: () => request<ServerTime>('GET', '/time', undefined, { timeout: 5_000 }),
	login: (body: Credentials) => request<User>('POST', '/auth/login', body),
	register: (body: Registration) => request<User>('POST', '/auth/register', body),
	logout: () => request<void>('POST', '/auth/logout'),
	changePassword: (current_password: string, new_password: string) =>
		request<void>('PUT', '/account/password', { current_password, new_password }),
	tokens: () => request<ApiToken[]>('GET', '/account/tokens'),
	createToken: (body: CreateApiToken) => request<NewApiToken>('POST', '/account/tokens', body),
	deleteToken: (id: string) => request<void>('DELETE', `/account/tokens/${id}`),
	spoolmanTokens: () => request<SpoolmanToken[]>('GET', '/account/spoolman-tokens'),
	/** `days` 0 makes an address that doesn't expire. */
	createSpoolmanToken: (name: string, client: SpoolmanClient, days = 0) =>
		request<NewSpoolmanToken>('POST', '/account/spoolman-tokens', {
			name,
			client,
			...(days > 0 ? { expires_in_days: days } : {})
		}),
	deleteSpoolmanToken: (id: string) => request<void>('DELETE', `/account/spoolman-tokens/${id}`),
	/** The helpers: refused (403) for an account that may not connect a printer through one. */
	helpers: () => request<Helper[]>('GET', '/helpers'),
	/** Admins only. The answer has the pairing code, which is never sent again. */
	createHelper: (name: string) => request<PairingCode>('POST', '/helpers', { name }),
	renameHelper: (id: string, name: string) => request<Helper>('PATCH', `/helpers/${id}`, { name }),
	/** Turns off every printer connection that went through it; `disabled` names the printers. */
	deleteHelper: (id: string) => request<RemovedHelper>('DELETE', `/helpers/${id}`),
	users: () => request<User[]>('GET', '/users'),
	addUser: (body: NewUser) => request<User>('POST', '/users', body),
	setRole: (id: string, role: Role) => request<User>('PUT', `/users/${id}`, { role }),
	resetPassword: (id: string, password: string) =>
		request<void>('PUT', `/users/${id}/password`, { password }),
	deleteUser: (id: string) => request<void>('DELETE', `/users/${id}`),
	adminSettings: () => request<AdminSettings>('GET', '/admin/settings'),
	updateAdminSettings: (body: Partial<AdminSettings>) =>
		request<AdminSettings>('PUT', '/admin/settings', body),
	backups: () => request<BackupOverview>('GET', '/admin/backups'),
	aiSettings: () => request<AiSettings>('GET', '/admin/ai'),
	saveAiSettings: (body: SaveAiSettings) => request<AiSettings>('PUT', '/admin/ai', body),
	loggingSettings: () => request<LoggingSettings>('GET', '/admin/logging'),
	saveLoggingSettings: (body: UpdateLoggingSettings) =>
		request<LoggingSettings>('PUT', '/admin/logging', body),
	/** Where the browser downloads the log files from, in one ZIP. */
	logsUrl: () => serverUrl('/api/admin/logs.zip'),
	retentionSettings: () => request<RetentionSettings>('GET', '/admin/retention'),
	saveRetentionSettings: (body: UpdateRetentionSettings) =>
		request<RetentionSettings>('PUT', '/admin/retention', body),
	/** What 1 EUR buys in each currency, so totals in several currencies add up. */
	exchangeRates: () => request<ExchangeRates>('GET', '/exchange-rates'),
	/** Admins only: the daily fetch on or off, and typed rates (null takes one away). */
	saveExchangeRates: (body: UpdateExchangeRates) =>
		request<ExchangeRates>('PUT', '/exchange-rates', body),
	/** Admins only: fetches the bank's rates now (409 when the fetch is off). */
	fetchExchangeRates: () => request<ExchangeRates>('POST', '/admin/exchange-rates/fetch'),
	/** Asks the chosen model to read a short sample. */
	testAi: () => request<{ draft: ParseDraft }>('POST', '/admin/ai/test', undefined, AI),
	updateBackupSettings: (body: BackupSettings) =>
		request<BackupSettings>('PUT', '/admin/backups/settings', body),
	/** Makes a backup in the background; the job's result is the new file. */
	createBackup: () => request<Job<BackupFile>>('POST', '/admin/backups?background=true'),
	/** Checks that a backup can be restored, in the background. `password` opens a protected one the saved password doesn't. */
	checkBackup: (name: string, password?: string) =>
		request<Job<BackupCheck>>(
			'POST',
			`/admin/backups/${encodeURIComponent(name)}/check`,
			password ? { password } : undefined,
			SLOW
		),
	/** Sets the password new backups are encrypted with; empty removes it. */
	setBackupPassword: (password: string) =>
		request<BackupSettings>('PUT', '/admin/backups/password', { password }, SLOW),
	saveBackupRemote: (body: SaveBackupRemote) =>
		request<BackupRemote>('PUT', '/admin/backups/remote', body),
	/** Lists the saved remote storage, to show that the address and keys work. */
	testBackupRemote: () =>
		request<{ backups: number }>('POST', '/admin/backups/remote/test', undefined, SLOW),
	deleteBackup: (name: string) =>
		request<void>('DELETE', `/admin/backups/${encodeURIComponent(name)}`),
	/**
	 * `withoutSecrets` restores a backup whose saved secrets this server's `SECRET_KEY` can't read,
	 * leaving them out. `password` opens a protected backup the saved password doesn't.
	 */
	restoreBackup: (name: string, withoutSecrets = false, password?: string) =>
		request<Restored>(
			'POST',
			`/admin/backups/${encodeURIComponent(name)}/restore${withoutSecrets ? '?without_secrets=true' : ''}`,
			undefined,
			{ ...SLOW, headers: backupPassword(password) }
		),
	restoreUpload: (file: Blob, withoutSecrets = false, password?: string) =>
		request<Restored>(
			'POST',
			`/admin/restore${withoutSecrets ? '?without_secrets=true' : ''}`,
			file,
			{ headers: backupPassword(password) }
		),
	/** Your newest background jobs, newest first; of one kind with `kind`. */
	jobs: (kind?: JobKind) => request<Job[]>('GET', `/jobs${kind ? `?kind=${kind}` : ''}`),
	job: <T = unknown>(id: string) => request<Job<T>>('GET', `/jobs/${id}`),
	/** Asks a running job to stop where that is safe. */
	cancelJob: (id: string) => request<Job>('POST', `/jobs/${id}/cancel`),
	/** Where the browser downloads a backup from. */
	backupUrl: (name: string) => serverUrl(`/api/admin/backups/${encodeURIComponent(name)}`),
	stats: () => request<InventoryStats>('GET', '/stats'),
	stores: () => request<string[]>('GET', '/stats/stores'),
	spools: (filter: SpoolFilter = {}, opts?: RequestOptions) =>
		request<Spool[]>('GET', `/spools${toQuery(filter)}`, undefined, opts),
	/** One page of spools, filtered and sorted by the server. */
	spoolsPage: (query: SpoolQuery, opts?: RequestOptions) =>
		paged<Spool>(`/spools${toQuery(query)}`, opts),
	/** Counts over every spool the query matches, for beside a partly loaded list. */
	spoolSummary: (query: SpoolQuery = {}, opts?: RequestOptions) =>
		request<SpoolSummary>(
			'GET',
			`/spools/summary${toQuery({ ...query, limit: undefined, cursor: undefined })}`,
			undefined,
			opts
		),
	spool: (id: string, opts?: RequestOptions) =>
		request<Spool>('GET', `/spools/${id}`, undefined, opts),
	createSpool: (body: CreateSpool) => request<Spool>('POST', '/spools', body),
	/** Your other entries of the same filament and spool size. */
	spoolDuplicates: (id: string) => request<Spool[]>('GET', `/spools/${id}/duplicates`),
	/** Folds `from` into spool `id` and deletes them; returns the merged spool. */
	splitSpool: (id: string) => request<Spool>('POST', `/spools/${id}/split`),
	/** Out of its printer slots and back on the shelf, or into `locationId`. */
	shelveSpool: (id: string, locationId: string | null = null) =>
		request<Spool>('POST', `/spools/${id}/shelf`, { location_id: locationId }),
	setFavorite: (id: string, favorite: boolean) =>
		request<Spool>('PUT', `/spools/${id}/favorite`, { favorite }),
	batchSpools: (body: SpoolBatch) => request<BatchResult>('POST', '/spools/batch', body),
	mergeSpools: (id: string, from: string[]) =>
		request<Spool>('POST', `/spools/${id}/merge`, { spool_ids: from }),
	/** Forgets the printer RFID tag linked to the spool. */
	unlinkPrinterTag: (id: string) => request<Spool>('DELETE', `/spools/${id}/printer-tag`),
	/**
	 * Links an NFC tag to the spool by its serial number. When it's on
	 * another spool this fails with `tag_on_other_spool` unless `move`.
	 */
	linkSpoolTag: (id: string, uid: string, move = false) =>
		request<Spool>('POST', `/spools/${id}/tags`, { uid, move }),
	/** Takes an NFC tag off the spool. */
	unlinkSpoolTag: (id: string, uid: string) =>
		request<Spool>('DELETE', `/spools/${id}/tags/${encodeURIComponent(uid)}`),
	/** The spool an NFC tag is on, by its serial number; 404 if none. */
	spoolByTag: (uid: string) => request<Spool>('GET', `/spools/by-tag/${encodeURIComponent(uid)}`),
	/** Adds spools from a CSV file; all or nothing. */
	importSpools: (file: Blob) => request<{ created: number }>('POST', '/spools/import', file),
	/** Where the browser downloads your spools as CSV. */
	spoolsCsvUrl: () => serverUrl('/api/spools/export.csv'),
	customersCsvUrl: () => serverUrl('/api/customers/export.csv'),
	/** Where the browser downloads a period's orders, or its payments, as CSV. */
	ordersCsvUrl: (from: string, to: string) =>
		serverUrl(`/api/orders/export.csv?from=${from}&to=${to}`),
	paymentsCsvUrl: (from: string, to: string) =>
		serverUrl(`/api/orders/payments.csv?from=${from}&to=${to}`),
	customerDataUrl: (id: string) => serverUrl(`/api/customers/${id}/export`),
	hueforgeCsvUrl: () => serverUrl('/api/filaments/hueforge.csv'),
	updateSpool: (id: string, body: UpdateSpool) => request<Spool>('PUT', `/spools/${id}`, body),
	/** Sets custom field values by field id; null clears one. */
	setCustomValues: (id: string, values: Record<string, string | null>) =>
		request<Spool>('PUT', `/spools/${id}/custom`, values),
	customFields: () => request<CustomField[]>('GET', '/custom-fields'),
	createCustomField: (body: SaveCustomField) =>
		request<CustomField>('POST', '/custom-fields', body),
	updateCustomField: (id: string, body: SaveCustomField) =>
		request<CustomField>('PUT', `/custom-fields/${id}`, body),
	deleteCustomField: (id: string) => request<void>('DELETE', `/custom-fields/${id}`),
	/** Colors from the community filament catalog matching every word of `q`. */
	catalog: (q: string, limit = 20, opts?: RequestOptions) =>
		request<CatalogSearch>('GET', `/catalog${toQuery({ q, limit })}`, undefined, opts),
	labelTemplates: () => request<LabelTemplate[]>('GET', '/label-templates'),
	createLabelTemplate: (body: SaveLabelTemplate) =>
		request<LabelTemplate>('POST', '/label-templates', body),
	updateLabelTemplate: (id: string, body: SaveLabelTemplate) =>
		request<LabelTemplate>('PUT', `/label-templates/${id}`, body),
	deleteLabelTemplate: (id: string) => request<void>('DELETE', `/label-templates/${id}`),
	deleteSpool: (id: string) => request<void>('DELETE', `/spools/${id}`),
	adjustWeight: (id: string, body: WeightAdjustment) =>
		request<WeightChange>('POST', `/spools/${id}/weight`, body),
	/** Marks the spool as seen where Rollcall says it is, with what it weighs if given. */
	checkSpool: (id: string, body: CheckSpool = {}) =>
		request<Spool>('POST', `/spools/${id}/checked`, body),
	/**
	 * Puts the spool in a location and, when asked, moves the spools already
	 * there out of its way in the same step.
	 */
	moveSpool: (id: string, body: MoveSpool) =>
		request<MovedSpools>('POST', `/spools/${id}/move`, body),
	weightEvents: (id: string, limit = 50, opts?: RequestOptions) =>
		request<WeightEvent[]>('GET', `/spools/${id}/weight-events?limit=${limit}`, undefined, opts),
	filament: (id: string, opts?: RequestOptions) =>
		request<Filament>('GET', `/filaments/${id}`, undefined, opts),
	/** Your filaments and the ones on spools shared with you. */
	filaments: () => request<Filament[]>('GET', '/filaments'),
	/** What a scanned code is. */
	barcode: (code: string) => request<ScanResult>('GET', `/barcodes/${encodeURIComponent(code)}`),
	/** Links a scanned code to one of your filaments. */
	linkBarcode: (code: string, filamentId: string) =>
		request<ScanResult>('PUT', `/barcodes/${encodeURIComponent(code)}`, {
			filament_id: filamentId
		}),
	unlinkBarcode: (code: string) => request<void>('DELETE', `/barcodes/${encodeURIComponent(code)}`),
	/** Keep at least `below` spools of the filament; null turns it off. */
	setReorder: (id: string, below: number | null) =>
		request<Filament>('PUT', `/filaments/${id}/reorder`, { reorder_below: below }),
	/** Your filaments with fewer spools left than you keep. */
	reorders: () => request<Reorder[]>('GET', '/reorder'),
	updateFilament: (id: string, body: UpdateFilament) =>
		request<Filament>('PUT', `/filaments/${id}`, body),
	/** Changes the filament of this spool only: it gets one of its own, or joins one like it. */
	changeSpoolFilament: (spoolId: string, body: UpdateFilament) =>
		request<Spool>('PUT', `/spools/${spoolId}/filament`, body),
	parseUrl: (url: string, opts?: RequestOptions) =>
		request<ParseResult>('POST', '/filaments/parse-url', { url }, { ...SLOW, ...opts }),
	/** Reads the text on photos of a label or box, with the AI step if set up; saves nothing. */
	readLabel: (photos: LabelPhoto[], opts?: RequestOptions) =>
		request<ParseResult>('POST', '/filaments/read-label', { photos }, { ...LABEL, ...opts }),
	/** Whether there is an AI step, for every account. */
	aiStatus: (opts?: RequestOptions) => request<AiStatus>('GET', '/ai', undefined, opts),
	/** The filament in a pasted order email; saves nothing. */
	parseOrder: (text: string) =>
		request<{ items: OrderItem[] }>('POST', '/orders/parse', { text }, SLOW),
	brands: () => request<Brand[]>('GET', '/brands'),
	/** The brands of the spools you can see, for the brand filter. */
	brandsInUse: () => request<Brand[]>('GET', '/brands?used=true'),
	materials: () => request<Material[]>('GET', '/materials'),
	spoolWeights: () => request<KnownSpool[]>('GET', '/spool-weights'),
	reusableSpools: () => request<ReusableSpool[]>('GET', '/reusable-spools'),
	createReusableSpool: (body: NewReusableSpool) =>
		request<ReusableSpool>('POST', '/reusable-spools', body),
	updateReusableSpool: (id: string, body: NewReusableSpool) =>
		request<ReusableSpool>('PUT', `/reusable-spools/${id}`, body),
	deleteReusableSpool: (id: string) => request<void>('DELETE', `/reusable-spools/${id}`),
	updateMaterial: (id: string, body: MaterialDefaults) =>
		request<Material>('PUT', `/materials/${id}`, body),
	/** Admins: a material by its code. Anyone also adds one by saving a filament of it. */
	createMaterial: (body: NewMaterial) => request<Material>('POST', '/materials', body),
	/** Admins: only a material no filament is of. */
	deleteMaterial: (id: string) => request<void>('DELETE', `/materials/${id}`),
	locations: () => request<Location[]>('GET', '/locations'),
	activity: (q: { before?: string; spool_id?: string; limit?: number } = {}) => {
		const p = new URLSearchParams();
		for (const [k, v] of Object.entries(q)) if (v !== undefined) p.set(k, String(v));
		const qs = p.toString();
		return request<Activity[]>('GET', `/activity${qs ? `?${qs}` : ''}`);
	},
	createLocation: (body: NewLocation) => request<Location>('POST', '/locations', body),
	createLocations: (body: NewLocations) => request<Location[]>('POST', '/locations/batch', body),
	orderLocations: (ids: string[]) => request<Location[]>('PUT', '/locations/order', { ids }),
	updateLocation: (id: string, body: NewLocation) =>
		request<Location>('PUT', `/locations/${id}`, body),
	deleteLocation: (id: string) => request<void>('DELETE', `/locations/${id}`),
	locationShares: (id: string) => request<LocationShare[]>('GET', `/locations/${id}/shares`),
	shareLocation: (id: string, username: string, access: ShareAccess) =>
		request<LocationShare[]>('PUT', `/locations/${id}/shares`, { username, access }),
	unshareLocation: (id: string, userId: string) =>
		request<void>('DELETE', `/locations/${id}/shares/${userId}`),
	/** Shares every location you own with an account at once. */
	shareAllLocations: (username: string, access: ShareAccess) =>
		request<{ locations: number }>('PUT', '/locations/shares', { username, access }),
	/** Stops sharing every location you own with an account. */
	unshareAllLocations: (username: string) =>
		request<void>('DELETE', `/locations/shares/${encodeURIComponent(username)}`),
	/** Your shelf, where new spools go; made the first time it's asked for. */
	shelf: (opts?: RequestOptions) => request<Location>('POST', '/locations/shelf', undefined, opts),
	printers: () => request<Printer[]>('GET', '/printers'),
	createPrinter: (body: NewPrinter) => request<Printer>('POST', '/printers', body),
	updatePrinter: (id: string, body: NewPrinter) => request<Printer>('PUT', `/printers/${id}`, body),
	deletePrinter: (id: string) => request<void>('DELETE', `/printers/${id}`),
	printerConnections: () => request<PrinterConnection[]>('GET', '/printer-connections'),
	saveConnection: (printerId: string, body: SaveConnection) =>
		request<PrinterConnection>('PUT', `/printers/${printerId}/connection`, body, SLOW),
	deleteConnection: (printerId: string) =>
		request<void>('DELETE', `/printers/${printerId}/connection`),
	/** Trusts the certificate a Bambu Lab printer shows now: the connection's `new_certificate`. */
	trustCertificate: (printerId: string, certificate: string) =>
		request<PrinterConnection>('POST', `/printers/${printerId}/connection/trust-certificate`, {
			certificate
		}),
	/** Listens for printers that announce themselves on the network, for about 6 seconds. */
	findPrinters: (signal?: AbortSignal) =>
		request<DiscoveryResult>('GET', '/printer-discovery', undefined, { ...LISTENING, signal }),
	/** Tries each address of a range for a printer, for up to 20 seconds. */
	scanForPrinters: (body: ScanRange, signal?: AbortSignal) =>
		request<DiscoveryResult>('POST', '/printer-discovery/scan', body, { ...SCANNING, signal }),
	setPrinterSlot: (printerId: string, slot: number, spoolId: string | null) =>
		request<PrinterSlot[]>('PUT', `/printers/${printerId}/slots/${slot}`, { spool_id: spoolId }),
	equipment: (filter: EquipmentFilter = {}) =>
		request<Equipment[]>('GET', `/equipment${toQuery(filter)}`),
	createEquipment: (body: SaveEquipment) => request<Equipment>('POST', '/equipment', body),
	updateEquipment: (id: string, body: SaveEquipment) =>
		request<Equipment>('PUT', `/equipment/${id}`, body),
	deleteEquipment: (id: string) => request<void>('DELETE', `/equipment/${id}`),
	/** "Used one": one fewer, never below 0. */
	useEquipment: (id: string) => request<Equipment>('POST', `/equipment/${id}/use`),
	humidity: (spoolId: string) => request<HumidityReading[]>('GET', `/spools/${spoolId}/humidity`),
	/** A spool's readings, newest first, 200 at a time. */
	humidityPage: (spoolId: string, cursor?: string) =>
		paged<HumidityReading>(`/spools/${spoolId}/humidity${toQuery({ cursor })}`),
	addHumidity: (spoolId: string, body: NewHumidityReading) =>
		request<HumidityReading>('POST', `/spools/${spoolId}/humidity`, body),
	deleteHumidity: (id: string) => request<void>('DELETE', `/humidity/${id}`),
	/** The newest reading and the trend of each location that has one. */
	locationsHumidity: () => request<LocationHumidity[]>('GET', '/locations/humidity'),
	locationHumidity: (locationId: string) =>
		request<HumidityReading[]>('GET', `/locations/${locationId}/humidity`),
	addLocationHumidity: (locationId: string, body: NewHumidityReading) =>
		request<HumidityReading>('POST', `/locations/${locationId}/humidity`, body),
	/** Print hours and grams each item has been through on a printer. */
	wear: () => request<Wear[]>('GET', '/equipment/wear'),
	saveWear: (id: string, body: SaveWear) => request<Wear>('PUT', `/equipment/${id}/wear`, body),
	resetWear: (id: string) => request<Wear>('POST', `/equipment/${id}/wear/reset`),
	/** Every maintenance task on every printer, with how close each is. */
	maintenanceTasks: () => request<MaintenanceTask[]>('GET', '/maintenance/tasks'),
	createMaintenanceTask: (printerId: string, body: SaveMaintenanceTask) =>
		request<MaintenanceTask>('POST', `/printers/${printerId}/maintenance/tasks`, body),
	updateMaintenanceTask: (printerId: string, id: string, body: SaveMaintenanceTask) =>
		request<MaintenanceTask>('PUT', `/printers/${printerId}/maintenance/tasks/${id}`, body),
	deleteMaintenanceTask: (printerId: string, id: string) =>
		request<void>('DELETE', `/printers/${printerId}/maintenance/tasks/${id}`),
	/** A task was done: it's logged and counts again from then. */
	maintenanceDone: (id: string, body: MaintenanceDone = {}) =>
		request<MaintenanceTask>('POST', `/maintenance/tasks/${id}/done`, body),
	/** What was done on a printer, newest first. */
	maintenanceLog: (printerId: string) =>
		request<MaintenanceEntry[]>('GET', `/printers/${printerId}/maintenance/log`),
	addMaintenanceEntry: (printerId: string, body: NewMaintenanceEntry) =>
		request<MaintenanceEntry>('POST', `/printers/${printerId}/maintenance/log`, body),
	deleteMaintenanceEntry: (printerId: string, id: string) =>
		request<void>('DELETE', `/printers/${printerId}/maintenance/log/${id}`),
	/** Your spools that are drying now. */
	drying: () => request<DryingSession[]>('GET', '/spools/drying'),
	spoolDrying: (spoolId: string) => request<SpoolDrying>('GET', `/spools/${spoolId}/drying`),
	startDrying: (body: StartDrying) => request<DryingSession[]>('POST', '/spools/drying', body),
	endDrying: (id: string) => request<DryingSession>('POST', `/spools/drying/${id}/end`),
	deleteDrying: (id: string) => request<void>('DELETE', `/spools/drying/${id}`),
	/** Your dryers, each with what is drying in it now. */
	dryers: () => request<Dryer[]>('GET', '/dryers'),
	createDryer: (body: NewDryer) => request<Dryer>('POST', '/dryers', body),
	updateDryer: (id: string, body: NewDryer) => request<Dryer>('PUT', `/dryers/${id}`, body),
	deleteDryer: (id: string) => request<void>('DELETE', `/dryers/${id}`),
	/** How long the filaments and materials in use last at the pace they're used. */
	reorderOutlook: () => request<ReorderOutlook>('GET', '/reorder/outlook'),
	setReorderDaysAhead: (days: number) =>
		request<{ days_ahead: number }>('PUT', '/reorder/settings', { days_ahead: days }),
	skipReorder: (filamentId: string, skip: boolean) =>
		request<void>('PUT', `/reorder/skip/${filamentId}`, { skip }),
	photos: (owner: PhotoOwner) => request<Photo[]>('GET', `/photos${toQuery(owner)}`),
	uploadPhoto: (owner: PhotoOwner, file: File, caption?: string) => {
		const form = new FormData();
		for (const [k, v] of Object.entries(owner)) form.append(k, v);
		if (caption) form.append('caption', caption);
		form.append('file', file);
		return request<Photo>('POST', '/photos', form);
	},
	setPhotoCaption: (id: string, caption: string | null) =>
		request<Photo>('PATCH', `/photos/${id}`, { caption }),
	deletePhoto: (id: string) => request<void>('DELETE', `/photos/${id}`),
	/** A printer's or dryer's picture from a link to an image or a product page; replaces the old one. */
	photoFromUrl: (owner: MachineOwner, url: string) =>
		request<Photo>('POST', '/photos/from-url', { url, ...owner }),
	prints: (
		filter: { pending?: boolean; project_id?: string; model_id?: string; limit?: number } = {}
	) => request<Print[]>('GET', `/prints${toQuery(filter)}`),
	/** One page of prints, newest first; `total` counts every print that matches. */
	printsPage: (
		filter: {
			pending?: boolean;
			project_id?: string;
			model_id?: string;
			/** Printer ids, comma-separated. */
			printer_id?: string;
			/** Prints on no printer; with `printer_id`, a print on either matches. */
			no_printer?: boolean;
			limit?: number;
			cursor?: string;
		} = {},
		opts?: RequestOptions
	) => paged<Print>(`/prints${toQuery(filter)}`, opts),
	/** Sets what the print was for and whether it failed. */
	updatePrint: (
		id: string,
		body: {
			project_id: string | null;
			outcome: PrintOutcome;
			failure_reason?: PrintFailureReason | null;
			failure_note?: string | null;
			duration_s?: number | null;
		}
	) => request<Print>('PUT', `/prints/${id}`, body),
	/** The print queue, top first. */
	queue: () => request<QueueEntry[]>('GET', '/queue'),
	addToQueue: (body: NewQueueEntry) => request<QueueEntry>('POST', '/queue', body),
	updateQueueEntry: (id: string, body: UpdateQueueEntry) =>
		request<QueueEntry>('PUT', `/queue/${id}`, body),
	removeFromQueue: (id: string) => request<void>('DELETE', `/queue/${id}`),
	/** Every entry's id, top first. */
	reorderQueue: (ids: string[]) => request<QueueEntry[]>('PUT', '/queue/order', { ids }),
	/** What the project plans to use, against what's in stock. */
	plannedFilaments: (projectId: string) =>
		request<PlannedFilament[]>('GET', `/projects/${projectId}/filaments`),
	/** Replaces what the project plans to use. */
	setPlannedFilaments: (projectId: string, plan: { filament_id: string; grams: number }[]) =>
		request<PlannedFilament[]>('PUT', `/projects/${projectId}/filaments`, plan),
	models: (filter: ModelFilter = {}, opts?: RequestOptions) =>
		request<LibraryModel[]>('GET', `/models${toQuery(filter)}`, undefined, opts),
	model: (id: string) => request<LibraryModelDetail>('GET', `/models/${id}`),
	/** Files (STL, 3MF, OBJ, STEP or a ZIP of them) as one new model. */
	/**
	 * A new model from these files. With `duplicates: 'ask'`, a model that
	 * repeats one you have fails with a `duplicate` ApiError whose
	 * `data.duplicate` is an UploadConflict; `replace` puts the files in
	 * place of model `replace`'s instead.
	 */
	uploadModel: (
		files: File[],
		opts: { name?: string; duplicates?: 'ask' | 'keep' | 'replace'; replace?: string } = {}
	) => {
		const form = new FormData();
		if (opts.name) form.append('name', opts.name);
		if (opts.duplicates) form.append('duplicates', opts.duplicates);
		if (opts.replace) form.append('replace', opts.replace);
		for (const f of files) form.append('file', f, f.name);
		return request<LibraryModelDetail>('POST', '/models', form);
	},
	addModelFiles: (id: string, files: File[]) => {
		const form = new FormData();
		for (const f of files) form.append('file', f, f.name);
		return request<LibraryModelDetail>('POST', `/models/${id}/files`, form);
	},
	updateModel: (id: string, body: SaveModel) => request<LibraryModel>('PUT', `/models/${id}`, body),
	deleteModel: (id: string) => request<void>('DELETE', `/models/${id}`),
	deleteModelFile: (id: string) => request<void>('DELETE', `/model-files/${id}`),
	setModelThumbnail: (id: string, image: Blob) =>
		request<LibraryModel>('PUT', `/models/${id}/thumbnail`, image),
	clearModelThumbnail: (id: string) => request<void>('DELETE', `/models/${id}/thumbnail`),
	modelFacets: (opts?: RequestOptions) =>
		request<ModelFacets>('GET', '/models/facets', undefined, opts),
	modelDuplicates: () => request<DuplicateFiles[]>('GET', '/models/duplicates'),
	batchModels: (body: ModelBatch) => request<{ changed: number }>('POST', '/models/batch', body),
	/** Starts a scan of the library folder in the background; the job's result is what it found. */
	scanLibrary: () => request<Job<LibraryScan>>('POST', '/models/scan'),
	/** A link a slicer can open the file from, for a few minutes. */
	modelFileOpenLink: (id: string) =>
		request<{ url: string; expires_at: string }>('POST', `/model-files/${id}/open-link`),
	setPrintModel: (printId: string, modelId: string | null) =>
		request<Print>('PUT', `/prints/${printId}/model`, { model_id: modelId }),
	/** Whether Orders is turned on for this account. */
	orderSettings: () => request<{ enabled: boolean }>('GET', '/orders/settings'),
	orderShop: () => request<ShopAccess>('GET', '/orders/shop'),
	/** Leaves the shop this login was invited into: it's back in its own. */
	leaveShop: () => request<void>('DELETE', '/orders/shop'),
	/** The invites into other shops sent to this login. */
	shopInvitations: () => request<ShopInvitation[]>('GET', '/orders/shop/invites'),
	acceptShopInvite: (ownerId: string) =>
		request<ShopAccess>('POST', `/orders/shop/invites/${ownerId}/accept`),
	declineShopInvite: (ownerId: string) =>
		request<void>('DELETE', `/orders/shop/invites/${ownerId}`),
	shopMembers: () => request<ShopMember[]>('GET', '/orders/members'),
	removeShopMember: (userId: string) => request<void>('DELETE', `/orders/members/${userId}`),
	/** The invites this shop sent that wait for an answer. */
	shopInvites: () => request<ShopInvite[]>('GET', '/orders/invites'),
	inviteToShop: (body: NewShopMember) => request<ShopInvite>('POST', '/orders/invites', body),
	cancelShopInvite: (userId: string) => request<void>('DELETE', `/orders/invites/${userId}`),
	setOrderSettings: (enabled: boolean) =>
		request<{ enabled: boolean }>('PUT', '/orders/settings', { enabled }),
	/** Every order that matches, highest number first unless sorted. */
	orders: (filter: OrderFilter = {}) => request<Order[]>('GET', `/orders${toQuery(filter)}`),
	/** One page of orders; `total` counts every order that matches. */
	ordersPage: (filter: OrderFilter) => paged<Order>(`/orders${toQuery(filter)}`),
	/** How many orders each tab has, are late, and the pieces still to print. */
	orderBoard: (filter: { customer_id?: string | null; today?: string }) =>
		request<OrderBoard>('GET', `/orders/board${toQuery(filter)}`),
	/** Items sold before, newest first, once each with the last price. */
	itemSuggestions: () => request<ItemSuggestion[]>('GET', '/orders/item-suggestions'),
	order: (id: string) => request<Order>('GET', `/orders/${id}`),
	/** Adds many at once; with `check`, only says what would happen. */
	importOrders: (source: string, orders: ImportOrder[], check: boolean) =>
		request<OrdersImported>('POST', '/orders/import', { source, orders, check }),
	createOrder: (body: NewOrder) => request<Order>('POST', '/orders', body),
	updateOrder: (id: string, body: NewOrder) => request<Order>('PUT', `/orders/${id}`, body),
	/** What an order would come to, its tax worked out, saving nothing. */
	orderTotals: (body: NewOrder, orderId?: string | null) =>
		request<OrderTotals>(
			'POST',
			orderId ? `/orders/totals?order_id=${encodeURIComponent(orderId)}` : '/orders/totals',
			body
		),
	archiveOrder: (id: string) => request<Order>('POST', `/orders/${id}/archive`),
	unarchiveOrder: (id: string) => request<Order>('POST', `/orders/${id}/unarchive`),
	setOrderStatus: (id: string, status: OrderStatus, note?: string | null) =>
		request<Order>('POST', `/orders/${id}/status`, { status, note: note || null }),
	/** Marks an order shipped with its carrier and tracking number, and what
	 * its label cost, which it keeps unless it has a postage already. */
	shipOrder: (id: string, carrier: string, tracking: string, postage?: number) =>
		request<Order>('POST', `/orders/${id}/status`, {
			status: 'shipped',
			carrier,
			tracking,
			postage
		}),
	linkOrderPrint: (id: string, itemId: string, printId: string, pieces: number) =>
		request<Order>('POST', `/orders/${id}/items/${itemId}/prints`, {
			print_id: printId,
			pieces
		}),
	unlinkOrderPrint: (id: string, itemId: string, printId: string) =>
		request<Order>('DELETE', `/orders/${id}/items/${itemId}/prints/${printId}`),
	/** Keeps what's left over of a print as stock of the item's product. */
	keepLeftover: (id: string, itemId: string, printId: string) =>
		request<Order>('POST', `/orders/${id}/items/${itemId}/prints/${printId}/stock`),
	useStock: (id: string, itemId: string, pieces: number) =>
		request<Order>('POST', `/orders/${id}/items/${itemId}/stock`, { pieces }),
	returnStock: (id: string, itemId: string) =>
		request<Order>('DELETE', `/orders/${id}/items/${itemId}/stock`),
	/** Finished prints that look made for open orders. */
	printSuggestions: () => request<PrintSuggestion[]>('GET', '/orders/print-suggestions'),
	/** Counts a print toward the orders it's suggested for; gives what it counted. */
	countSuggested: (printId: string) =>
		request<PrintSuggestion>('POST', `/orders/print-suggestions/${printId}/count`),
	setNotForOrder: (printId: string, notForOrder: boolean) =>
		request<void>('PUT', `/orders/print-suggestions/${printId}/not-for-order`, {
			not_for_order: notForOrder
		}),
	products: () => request<Product[]>('GET', '/products'),
	product: (id: string) => request<Product>('GET', `/products/${id}`),
	createProduct: (body: NewProduct) => request<Product>('POST', '/products', body),
	updateProduct: (id: string, body: NewProduct) => request<Product>('PUT', `/products/${id}`, body),
	archiveProduct: (id: string) => request<Product>('POST', `/products/${id}/archive`),
	unarchiveProduct: (id: string) => request<Product>('POST', `/products/${id}/unarchive`),
	setOptionStock: (id: string, optionId: string, pieces: number) =>
		request<Product>('PUT', `/products/${id}/options/${optionId}/stock`, { pieces }),
	deleteProduct: (id: string) => request<void>('DELETE', `/products/${id}`),
	customers: () => request<Customer[]>('GET', '/customers'),
	customer: (id: string) => request<Customer>('GET', `/customers/${id}`),
	/** Customers who may be the one described: the same email, phone or name. */
	customerMatches: (q: { name?: string; email?: string; phone?: string; except?: string }) =>
		request<CustomerMatch[]>(
			'GET',
			`/customers/matches?${new URLSearchParams(
				Object.entries(q).filter((e): e is [string, string] => !!e[1])
			)}`
		),
	/** Adds many at once; with `check`, only says what would happen. */
	importCustomers: (customers: NewCustomer[], check: boolean) =>
		request<CustomersImported>('POST', '/customers/import', { customers, check }),
	createCustomer: (body: NewCustomer) => request<Customer>('POST', '/customers', body),
	updateCustomer: (id: string, body: NewCustomer) =>
		request<Customer>('PUT', `/customers/${id}`, body),
	archiveCustomer: (id: string) => request<Customer>('POST', `/customers/${id}/archive`),
	unarchiveCustomer: (id: string) => request<Customer>('POST', `/customers/${id}/unarchive`),
	deleteCustomer: (id: string) => request<void>('DELETE', `/customers/${id}`),
	/** The customer, kept with their orders; nothing when they had none. */
	eraseCustomer: async (id: string) =>
		(await request<Customer | undefined>('POST', `/customers/${id}/erase`)) ?? null,
	/** Merges `from` into `id`, and removes `from`; it can't be undone. */
	mergeCustomer: (id: string, from: string) =>
		request<Customer>('POST', `/customers/${id}/merge`, { from }),
	/** Says the two aren't the same person. */
	notSameCustomer: (id: string, other: string) =>
		request<void>('POST', `/customers/${id}/not-same`, { other }),
	addAddress: (customerId: string, body: NewAddress) =>
		request<Customer>('POST', `/customers/${customerId}/addresses`, body),
	updateAddress: (customerId: string, id: string, body: NewAddress) =>
		request<Customer>('PUT', `/customers/${customerId}/addresses/${id}`, body),
	deleteAddress: (customerId: string, id: string) =>
		request<Customer>('DELETE', `/customers/${customerId}/addresses/${id}`),
	markOrderPrinted: (id: string, itemId: string, pieces: number) =>
		request<Order>('PUT', `/orders/${id}/items/${itemId}/printed`, { pieces }),
	addPayment: (id: string, body: NewPayment) =>
		request<Order>('POST', `/orders/${id}/payments`, body),
	taxReport: (from: string, to: string) =>
		request<TaxReport>('GET', `/orders/tax-report?from=${from}&to=${to}`),
	addCredit: (id: string, body: NewCredit) => request<Order>('POST', `/orders/${id}/credits`, body),
	/** A new Quote with the order's customer, items and tax choice. */
	duplicateOrder: (id: string) => request<Order>('POST', `/orders/${id}/duplicate`),
	voidPayment: (id: string, paymentId: string) =>
		request<Order>('POST', `/orders/${id}/payments/${paymentId}/void`),
	/** What was kept of a payment; null when it isn't known. */
	setPaymentFee: (id: string, paymentId: string, fee: number | null) =>
		request<Order>('PUT', `/orders/${id}/payments/${paymentId}/fee`, { fee }),
	/** All of what an order cost besides its prints, in place of what was there. */
	setOrderCosts: (id: string, body: SetOrderCosts) =>
		request<Order>('PUT', `/orders/${id}/costs`, body),
	shopCosts: () => request<ShopCosts>('GET', '/orders/costs'),
	setShopCosts: (body: ShopCosts) => request<ShopCosts>('PUT', '/orders/costs', body),
	refreshCustomerDetails: (id: string) => request<Order>('POST', `/orders/${id}/customer-details`),
	orderFilament: (id: string) => request<OrderFilament>('GET', `/orders/${id}/filament`),
	orderHistory: (id: string) => request<HistoryEntry[]>('GET', `/orders/${id}/history`),
	customerHistory: (id: string) => request<HistoryEntry[]>('GET', `/customers/${id}/history`),
	orderDocuments: (id: string) => request<OrderDocument[]>('GET', `/orders/${id}/documents`),
	keepDocument: (id: string, pdf: string) =>
		request<OrderDocument>('POST', `/orders/${id}/documents`, { pdf }),
	invoiceSettings: () => request<InvoiceSettings>('GET', '/orders/invoice'),
	setInvoiceSettings: (body: InvoiceSettings) =>
		request<InvoiceSettings>('PUT', '/orders/invoice', body),
	invoiceEmailSettings: () => request<InvoiceEmailSettings>('GET', '/orders/email'),
	setInvoiceEmailSettings: (body: InvoiceEmailSettings) =>
		request<InvoiceEmailSettings>('PUT', '/orders/email', body),
	etsy: () => request<EtsyStatus>('GET', '/orders/etsy'),
	saveEtsy: (body: SaveEtsy) => request<EtsyStatus>('PUT', '/orders/etsy', body),
	removeEtsy: () => request<void>('DELETE', '/orders/etsy'),
	etsyConnect: (redirect_uri: string) =>
		request<{ url: string }>('POST', '/orders/etsy/connect', { redirect_uri }),
	etsyCallback: (code: string, state: string) =>
		request<EtsyStatus>('POST', '/orders/etsy/callback', { code, state }),
	etsySync: () => request<EtsySync>('POST', '/orders/etsy/sync'),
	woo: () => request<WooStatus>('GET', '/orders/woocommerce'),
	saveWoo: (body: SaveWoo) => request<WooStatus>('PUT', '/orders/woocommerce', body, SLOW),
	removeWoo: () => request<void>('DELETE', '/orders/woocommerce'),
	wooSync: () => request<WooSync>('POST', '/orders/woocommerce/sync', undefined, SLOW),
	/** The Stripe key payment links are made with. The key itself is never sent. */
	stripe: () => request<StripeStatus>('GET', '/orders/stripe'),
	saveStripe: (body: SaveStripe) => request<StripeStatus>('PUT', '/orders/stripe', body, SLOW),
	/** Closes the open links first; `anyway` forgets the key even when that fails. */
	removeStripe: (anyway: boolean) =>
		request<void>('DELETE', `/orders/stripe${anyway ? '?anyway=true' : ''}`, undefined, SLOW),
	makeStripeLink: (id: string, body: NewStripeLink) =>
		request<Order>('POST', `/orders/${id}/stripe-link`, body, SLOW),
	closeStripeLink: (id: string) =>
		request<Order>('DELETE', `/orders/${id}/stripe-link`, undefined, SLOW),
	checkStripeLink: (id: string) =>
		request<Order>('POST', `/orders/${id}/stripe-link/check`, undefined, SLOW),
	/** Whether an admin lets shops send customers links to their quotes. */
	quoteLinks: () => request<QuoteLinksEnabled>('GET', '/orders/quote-links'),
	/** Makes the link for a quote's customer. Its token is only in this answer. */
	makeQuoteLink: (id: string, version: number, pdf: string) =>
		request<MadeQuoteLink>('POST', `/orders/${id}/quote-link`, { version, pdf }, SLOW),
	cancelQuoteLink: (id: string) => request<Order>('DELETE', `/orders/${id}/quote-link`),
	/** What a customer's link opens: the token is all the sign-in there is. */
	customerQuote: (token: string) =>
		request<CustomerQuoteView>('POST', '/customer/quote', { token }),
	acceptQuote: (token: string, name: string) =>
		request<CustomerQuoteView>('POST', '/customer/quote/accept', { token, name }),
	customerQuotePdf: async (token: string): Promise<Blob> => {
		const res = await fetch(serverUrl('/api/customer/quote/pdf'), {
			method: 'POST',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify({ token })
		});
		if (!res.ok) throw new ApiError(res.status, 'pdf', 'The PDF couldn’t be downloaded.');
		return res.blob();
	},
	emailInvoice: (id: string, body: EmailInvoice) =>
		request<Order>('POST', `/orders/${id}/email`, body, SLOW),
	packages: () => request<Package[]>('GET', '/packages'),
	addPackage: (body: NewPackage) => request<Package>('POST', '/packages', body),
	updatePackage: (id: string, body: NewPackage) => request<Package>('PUT', `/packages/${id}`, body),
	deletePackage: (id: string) => request<void>('DELETE', `/packages/${id}`),
	/** What orders are sent in and weigh, all saved or none. */
	setParcels: (parcels: NewParcel[]) => request<void>('PUT', '/orders/parcels', { parcels }),
	/** Where the browser downloads orders as a file for Pirate Ship. */
	pirateShipUrl: (ids: string[]) => serverUrl(`/api/orders/pirate-ship.csv?ids=${ids.join(',')}`),
	paymentMethods: () => request<PaymentMethod[]>('GET', '/payment-methods'),
	addPaymentMethod: (body: NewPaymentMethod) =>
		request<PaymentMethod>('POST', '/payment-methods', body),
	updatePaymentMethod: (id: string, body: NewPaymentMethod) =>
		request<PaymentMethod>('PUT', `/payment-methods/${id}`, body),
	deletePaymentMethod: (id: string) => request<void>('DELETE', `/payment-methods/${id}`),
	taxSettings: () => request<TaxSettings>('GET', '/orders/tax'),
	setTaxSettings: (body: TaxSettings) => request<TaxSettings>('PUT', '/orders/tax', body),
	taxRates: () => request<TaxRate[]>('GET', '/orders/tax-rates'),
	addTaxRate: (body: NewTaxRate) => request<TaxRate>('POST', '/orders/tax-rates', body),
	updateTaxRate: (id: string, body: NewTaxRate) =>
		request<TaxRate>('PUT', `/orders/tax-rates/${id}`, body),
	deleteTaxRate: (id: string) => request<void>('DELETE', `/orders/tax-rates/${id}`),
	archiveTaxRate: (id: string) => request<TaxRate>('POST', `/orders/tax-rates/${id}/archive`),
	unarchiveTaxRate: (id: string) => request<TaxRate>('POST', `/orders/tax-rates/${id}/unarchive`),
	projects: () => request<Project[]>('GET', '/projects'),
	createProject: (body: NewProject) => request<Project>('POST', '/projects', body),
	updateProject: (id: string, body: NewProject) => request<Project>('PUT', `/projects/${id}`, body),
	deleteProject: (id: string) => request<void>('DELETE', `/projects/${id}`),
	notificationChannels: () => request<NotificationChannel[]>('GET', '/notifications/channels'),
	createChannel: (body: SaveChannel) =>
		request<NotificationChannel>('POST', '/notifications/channels', body),
	updateChannel: (id: string, body: SaveChannel) =>
		request<NotificationChannel>('PUT', `/notifications/channels/${id}`, body),
	deleteChannel: (id: string) => request<void>('DELETE', `/notifications/channels/${id}`),
	testChannel: (id: string) =>
		request<NotificationChannel>('POST', `/notifications/channels/${id}/test`, undefined, SLOW),
	mqttInputs: () => request<MqttInputs>('GET', '/mqtt-inputs'),
	createMqttInput: (body: SaveMqttInput) => request<MqttInput>('POST', '/mqtt-inputs', body),
	deleteMqttInput: (id: string) => request<void>('DELETE', `/mqtt-inputs/${id}`),
	integrations: () => request<Integrations>('GET', '/admin/integrations'),
	saveIntegrations: (body: SaveIntegrations) =>
		request<Integrations>('PUT', '/admin/integrations', body),
	testEmail: (to: string) => request<void>('POST', '/admin/integrations/test-email', { to }, SLOW),
	mcpSettings: () => request<{ write: boolean }>('GET', '/mcp/settings'),
	saveMcpSettings: (body: { write: boolean }) =>
		request<{ write: boolean }>('PUT', '/mcp/settings', body),
	/** Months are the months on this device's clock: `tz` is its minutes ahead of UTC. */
	usage: (months = 12) =>
		request<UsageStats>(
			'GET',
			`/stats/usage${toQuery({ months, tz: -new Date().getTimezoneOffset() })}`
		),
	/** Slicer grams against the scale, for weigh-ins in the last `months` months. */
	slicerAccuracy: (months = 12) =>
		request<SlicerAccuracy>(
			'GET',
			`/stats/slicer-accuracy${toQuery({ months, tz: -new Date().getTimezoneOffset() })}`
		),
	/** G-code, or just its comment lines (see `gcodeSummary`). */
	/** Logs a print from G-code you've printed, taking its filament now. */
	logPrint: (name: string, gcode: string) =>
		request<Print>(
			'POST',
			`/prints${toQuery({ name, printed: true })}`,
			new Blob([gcode], { type: 'text/plain' })
		),
	/** Logs a print by hand, of one filament or several; all or nothing. */
	logPrintByHand: (body: ByHandPrint) => request<Print>('POST', '/prints/by-hand', body),
	assignPrintSlot: (id: string, slot: number, body: AssignSlot) =>
		request<Print>('PUT', `/prints/${id}/slots/${slot}`, body),
	undoPrintSlot: (id: string, slot: number) =>
		request<Print>('POST', `/prints/${id}/slots/${slot}/undo`),
	/** Adds a filament the slicer or printer didn't report, waiting for its grams. */
	addPrintSlot: (id: string) => request<Print>('POST', `/prints/${id}/slots`),
	/** Takes a filament that isn't logged off a print. */
	removePrintSlot: (id: string, slot: number) =>
		request<Print>('DELETE', `/prints/${id}/slots/${slot}`),
	deletePrint: (id: string) => request<void>('DELETE', `/prints/${id}`),
	/** Logs the same print once more, from the same spools. */
	printAgain: (id: string) => request<Print>('POST', `/prints/${id}/again`),
	/** A waiting slice was printed: its filament comes off the spools now. */
	markPrinted: (id: string) => request<Print>('POST', `/prints/${id}/printed`),
	slicerProfiles: (filamentId?: string) =>
		request<SlicerProfile[]>('GET', `/slicer-profiles${toQuery({ filament_id: filamentId })}`),
	saveSlicerProfile: (body: SlicerProfile) =>
		request<SlicerProfile>('PUT', '/slicer-profiles', body),
	/** What you paid for a filament before, from your own spools of it. */
	filamentPrices: (filamentId: string) =>
		request<FilamentPrices>('GET', `/filaments/${filamentId}/prices`),
	tuned: (filamentId: string) => request<TunedSettings[]>('GET', `/filaments/${filamentId}/tuned`),
	saveTuned: (filamentId: string, body: SaveTunedSettings) =>
		request<TunedSettings>('PUT', `/filaments/${filamentId}/tuned`, body),
	deleteTuned: (id: string) => request<void>('DELETE', `/tuned/${id}`),
	settings: () => request<AppSettings>('GET', '/settings'),
	/** The room your photos and uploaded model files take. */
	storage: () => request<StorageUse>('GET', '/storage'),
	updateSettings: (body: AppSettings) => request<AppSettings>('PUT', '/settings', body)
};
