import { asset } from '$app/paths';
import { newClientId } from '#lib/util/live.ts';
import { errorMessage } from '#lib/util/apiError.ts';
import type {
	AdminSettings,
	AiSettings,
	BatchResult,
	SpoolBatch,
	SaveAiSettings,
	UpdateStatus,
	BackupFile,
	BackupOverview,
	BackupSettings,
	Restored,
	LabelTemplate,
	CatalogSearch,
	SaveLabelTemplate,
	ApiToken,
	AuthStatus,
	Credentials,
	NewApiToken,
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
	Photo,
	Print,
	NotificationChannel,
	SaveChannel,
	Integrations,
	SaveIntegrations,
	MqttInput,
	MqttInputs,
	SaveMqttInput,
	PrintOutcome,
	Reorder,
	Project,
	NewProject,
	PlannedFilament,
	UsageStats,
	StorageUse,
	AssignSlot,
	SlicerProfile,
	PhotoOwner,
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
	TunedSettings,
	UpdateFilament,
	UpdateSpool,
	WeightAdjustment,
	WeightChange,
	WeightEvent,
	LibraryModel,
	LibraryModelDetail,
	SaveModel,
	ModelFilter,
	ModelFacets,
	DuplicateFiles,
	ModelBatch,
	LibraryScan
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

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
	let res: Response;
	try {
		// FormData and Blob bodies carry their own content type.
		const form = body instanceof FormData || body instanceof Blob;
		const headers: Record<string, string> = { 'x-rollcall-client': CLIENT_ID };
		if (body !== undefined && !form) headers['content-type'] = 'application/json';
		res = await fetch(serverUrl(`/api${path}`), {
			method,
			headers,
			body: body === undefined ? undefined : form ? body : JSON.stringify(body)
		});
	} catch {
		throw new ApiError(0, 'network', "Can't reach the Rollcall server.");
	}
	// Signed out (or the session expired): back to the login page.
	if (res.status === 401 && !path.startsWith('/auth/')) onSignedOut();
	if (res.status === 204) return undefined as T;
	const data = await res.json().catch(() => null);
	if (!res.ok) {
		throw new ApiError(
			res.status,
			data?.error?.code ?? 'unknown',
			errorMessage(res.status, data?.error?.code, data?.error?.message),
			data && typeof data === 'object' ? data : null
		);
	}
	return data as T;
}

let onSignedOut = () => {};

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

export const api = {
	authStatus: () => request<AuthStatus>('GET', '/auth/status'),
	updateStatus: () => request<UpdateStatus>('GET', '/update'),
	login: (body: Credentials) => request<User>('POST', '/auth/login', body),
	register: (body: Credentials) => request<User>('POST', '/auth/register', body),
	logout: () => request<void>('POST', '/auth/logout'),
	changePassword: (current_password: string, new_password: string) =>
		request<void>('PUT', '/account/password', { current_password, new_password }),
	tokens: () => request<ApiToken[]>('GET', '/account/tokens'),
	createToken: (name: string) => request<NewApiToken>('POST', '/account/tokens', { name }),
	deleteToken: (id: string) => request<void>('DELETE', `/account/tokens/${id}`),
	users: () => request<User[]>('GET', '/users'),
	addUser: (body: Credentials) => request<User>('POST', '/users', body),
	setAdmin: (id: string, is_admin: boolean) => request<User>('PUT', `/users/${id}`, { is_admin }),
	resetPassword: (id: string, password: string) =>
		request<void>('PUT', `/users/${id}/password`, { password }),
	deleteUser: (id: string) => request<void>('DELETE', `/users/${id}`),
	adminSettings: () => request<AdminSettings>('GET', '/admin/settings'),
	updateAdminSettings: (body: Partial<AdminSettings>) =>
		request<AdminSettings>('PUT', '/admin/settings', body),
	backups: () => request<BackupOverview>('GET', '/admin/backups'),
	aiSettings: () => request<AiSettings>('GET', '/admin/ai'),
	saveAiSettings: (body: SaveAiSettings) => request<AiSettings>('PUT', '/admin/ai', body),
	/** Asks the chosen model to read a short sample. */
	testAi: () => request<{ draft: ParseDraft }>('POST', '/admin/ai/test'),
	updateBackupSettings: (body: BackupSettings) =>
		request<BackupSettings>('PUT', '/admin/backups/settings', body),
	createBackup: () => request<BackupFile>('POST', '/admin/backups'),
	deleteBackup: (name: string) =>
		request<void>('DELETE', `/admin/backups/${encodeURIComponent(name)}`),
	/** `withoutSecrets` restores a backup whose saved secrets this server's `SECRET_KEY` can't read, leaving them out. */
	restoreBackup: (name: string, withoutSecrets = false) =>
		request<Restored>(
			'POST',
			`/admin/backups/${encodeURIComponent(name)}/restore${withoutSecrets ? '?without_secrets=true' : ''}`
		),
	restoreUpload: (file: Blob, withoutSecrets = false) =>
		request<Restored>(
			'POST',
			`/admin/restore${withoutSecrets ? '?without_secrets=true' : ''}`,
			file
		),
	/** Where the browser downloads a backup from. */
	backupUrl: (name: string) => serverUrl(`/api/admin/backups/${encodeURIComponent(name)}`),
	stats: () => request<InventoryStats>('GET', '/stats'),
	spools: (filter: SpoolFilter = {}) => request<Spool[]>('GET', `/spools${toQuery(filter)}`),
	spool: (id: string) => request<Spool>('GET', `/spools/${id}`),
	createSpool: (body: CreateSpool) => request<Spool>('POST', '/spools', body),
	/** Your other entries of the same filament and spool size. */
	spoolDuplicates: (id: string) => request<Spool[]>('GET', `/spools/${id}/duplicates`),
	/** Folds `from` into spool `id` and deletes them; returns the merged spool. */
	splitSpool: (id: string) => request<Spool>('POST', `/spools/${id}/split`),
	setFavorite: (id: string, favorite: boolean) =>
		request<Spool>('PUT', `/spools/${id}/favorite`, { favorite }),
	batchSpools: (body: SpoolBatch) => request<BatchResult>('POST', '/spools/batch', body),
	mergeSpools: (id: string, from: string[]) =>
		request<Spool>('POST', `/spools/${id}/merge`, { spool_ids: from }),
	/** Forgets the printer RFID tag linked to the spool. */
	unlinkPrinterTag: (id: string) => request<Spool>('DELETE', `/spools/${id}/printer-tag`),
	/** Adds spools from a CSV file; all or nothing. */
	importSpools: (file: Blob) => request<{ created: number }>('POST', '/spools/import', file),
	/** Where the browser downloads your spools as CSV. */
	spoolsCsvUrl: () => serverUrl('/api/spools/export.csv'),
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
	catalog: (q: string, limit = 20) =>
		request<CatalogSearch>('GET', `/catalog${toQuery({ q, limit })}`),
	labelTemplates: () => request<LabelTemplate[]>('GET', '/label-templates'),
	createLabelTemplate: (body: SaveLabelTemplate) =>
		request<LabelTemplate>('POST', '/label-templates', body),
	updateLabelTemplate: (id: string, body: SaveLabelTemplate) =>
		request<LabelTemplate>('PUT', `/label-templates/${id}`, body),
	deleteLabelTemplate: (id: string) => request<void>('DELETE', `/label-templates/${id}`),
	deleteSpool: (id: string) => request<void>('DELETE', `/spools/${id}`),
	adjustWeight: (id: string, body: WeightAdjustment) =>
		request<WeightChange>('POST', `/spools/${id}/weight`, body),
	weightEvents: (id: string, limit = 50) =>
		request<WeightEvent[]>('GET', `/spools/${id}/weight-events?limit=${limit}`),
	filament: (id: string) => request<Filament>('GET', `/filaments/${id}`),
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
	parseUrl: (url: string) => request<ParseResult>('POST', '/filaments/parse-url', { url }),
	/** The filament in a pasted order email; saves nothing. */
	parseOrder: (text: string) => request<{ items: OrderItem[] }>('POST', '/orders/parse', { text }),
	brands: () => request<Brand[]>('GET', '/brands'),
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
	updateLocation: (id: string, body: NewLocation) =>
		request<Location>('PUT', `/locations/${id}`, body),
	deleteLocation: (id: string) => request<void>('DELETE', `/locations/${id}`),
	locationShares: (id: string) => request<LocationShare[]>('GET', `/locations/${id}/shares`),
	shareLocation: (id: string, username: string, access: ShareAccess) =>
		request<LocationShare[]>('PUT', `/locations/${id}/shares`, { username, access }),
	unshareLocation: (id: string, userId: string) =>
		request<void>('DELETE', `/locations/${id}/shares/${userId}`),
	printers: () => request<Printer[]>('GET', '/printers'),
	createPrinter: (body: NewPrinter) => request<Printer>('POST', '/printers', body),
	updatePrinter: (id: string, body: NewPrinter) => request<Printer>('PUT', `/printers/${id}`, body),
	deletePrinter: (id: string) => request<void>('DELETE', `/printers/${id}`),
	printerConnections: () => request<PrinterConnection[]>('GET', '/printer-connections'),
	saveConnection: (printerId: string, body: SaveConnection) =>
		request<PrinterConnection>('PUT', `/printers/${printerId}/connection`, body),
	deleteConnection: (printerId: string) =>
		request<void>('DELETE', `/printers/${printerId}/connection`),
	setPrinterSlot: (printerId: string, slot: number, spoolId: string | null) =>
		request<PrinterSlot[]>('PUT', `/printers/${printerId}/slots/${slot}`, { spool_id: spoolId }),
	equipment: (filter: EquipmentFilter = {}) =>
		request<Equipment[]>('GET', `/equipment${toQuery(filter)}`),
	createEquipment: (body: SaveEquipment) => request<Equipment>('POST', '/equipment', body),
	updateEquipment: (id: string, body: SaveEquipment) =>
		request<Equipment>('PUT', `/equipment/${id}`, body),
	deleteEquipment: (id: string) => request<void>('DELETE', `/equipment/${id}`),
	humidity: (spoolId: string) => request<HumidityReading[]>('GET', `/spools/${spoolId}/humidity`),
	addHumidity: (spoolId: string, body: NewHumidityReading) =>
		request<HumidityReading>('POST', `/spools/${spoolId}/humidity`, body),
	deleteHumidity: (id: string) => request<void>('DELETE', `/humidity/${id}`),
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
	prints: (
		filter: { pending?: boolean; project_id?: string; model_id?: string; limit?: number } = {}
	) => request<Print[]>('GET', `/prints${toQuery(filter)}`),
	/** Sets what the print was for and whether it failed. */
	updatePrint: (
		id: string,
		body: { project_id: string | null; outcome: PrintOutcome; duration_s?: number | null }
	) => request<Print>('PUT', `/prints/${id}`, body),
	/** What the project plans to use, against what's in stock. */
	plannedFilaments: (projectId: string) =>
		request<PlannedFilament[]>('GET', `/projects/${projectId}/filaments`),
	/** Replaces what the project plans to use. */
	setPlannedFilaments: (projectId: string, plan: { filament_id: string; grams: number }[]) =>
		request<PlannedFilament[]>('PUT', `/projects/${projectId}/filaments`, plan),
	models: (filter: ModelFilter = {}) => request<LibraryModel[]>('GET', `/models${toQuery(filter)}`),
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
	modelFacets: () => request<ModelFacets>('GET', '/models/facets'),
	modelDuplicates: () => request<DuplicateFiles[]>('GET', '/models/duplicates'),
	batchModels: (body: ModelBatch) => request<{ changed: number }>('POST', '/models/batch', body),
	scanLibrary: () => request<LibraryScan>('POST', '/models/scan'),
	/** A link a slicer can open the file from, for a few minutes. */
	modelFileOpenLink: (id: string) =>
		request<{ url: string; expires_at: string }>('POST', `/model-files/${id}/open-link`),
	setPrintModel: (printId: string, modelId: string | null) =>
		request<Print>('PUT', `/prints/${printId}/model`, { model_id: modelId }),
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
		request<NotificationChannel>('POST', `/notifications/channels/${id}/test`),
	mqttInputs: () => request<MqttInputs>('GET', '/mqtt-inputs'),
	createMqttInput: (body: SaveMqttInput) => request<MqttInput>('POST', '/mqtt-inputs', body),
	deleteMqttInput: (id: string) => request<void>('DELETE', `/mqtt-inputs/${id}`),
	integrations: () => request<Integrations>('GET', '/admin/integrations'),
	saveIntegrations: (body: SaveIntegrations) =>
		request<Integrations>('PUT', '/admin/integrations', body),
	mcpSettings: () => request<{ write: boolean }>('GET', '/mcp/settings'),
	saveMcpSettings: (body: { write: boolean }) =>
		request<{ write: boolean }>('PUT', '/mcp/settings', body),
	/** Months are the months on this device's clock: `tz` is its minutes ahead of UTC. */
	usage: (months = 12) =>
		request<UsageStats>(
			'GET',
			`/stats/usage${toQuery({ months, tz: -new Date().getTimezoneOffset() })}`
		),
	/** G-code, or just its comment lines (see `gcodeSummary`). */
	/** Logs a print from G-code you've printed, taking its filament now. */
	logPrint: (name: string, gcode: string) =>
		request<Print>(
			'POST',
			`/prints${toQuery({ name, printed: true })}`,
			new Blob([gcode], { type: 'text/plain' })
		),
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
	tuned: (filamentId: string) => request<TunedSettings[]>('GET', `/filaments/${filamentId}/tuned`),
	saveTuned: (filamentId: string, body: SaveTunedSettings) =>
		request<TunedSettings>('PUT', `/filaments/${filamentId}/tuned`, body),
	deleteTuned: (id: string) => request<void>('DELETE', `/tuned/${id}`),
	settings: () => request<AppSettings>('GET', '/settings'),
	/** The room your photos and uploaded model files take. */
	storage: () => request<StorageUse>('GET', '/storage'),
	updateSettings: (body: AppSettings) => request<AppSettings>('PUT', '/settings', body)
};
