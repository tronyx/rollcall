// The API's types.
//
// Those the server defines are generated from its OpenAPI description
// (`docs/openapi.json`, which is made from the Rust code) into `schema.d.ts`,
// and named here so the rest of the app imports them from one place. Never
// edit `schema.d.ts`: change the Rust type, then run
// `cargo run -- openapi > ../docs/openapi.json` in `backend/` and
// `npm run gen:api` here. `npm run lint` fails when it is out of date.
import type { components, operations } from './schema';

type S = components['schemas'];
/** What an operation takes after the `?`. */
type Query<Op extends keyof operations> = NonNullable<operations[Op]['parameters']['query']>;
/** `T` with some of its fields given a closer type than the server's. */
type With<T, Closer> = Omit<T, keyof Closer> & Closer;

// --- Generated: each of these is the server's own type. ---

export type SpoolStatus = S['SpoolStatus'];
export type WeightEventKind = S['WeightEventKind'];
export type LocationKind = S['LocationKind'];
export type SpecSource = S['SpecSource'];
export type AcquisitionKind = S['AcquisitionKind'];
export type Finish = S['Finish'];
export type MultiColor = S['MultiColor'];
export type Spool = S['SpoolView'];
export type FieldKind = S['FieldKind'];
export type CustomField = S['CustomField'];
export type SaveCustomField = S['SaveCustomField'];
export type CustomValue = S['CustomValue'];
/** The filters of a spool list, without the sorting and paging. */
export type SpoolFilter = Omit<
	SpoolQuery,
	'limit' | 'cursor' | 'sort' | 'hue' | 'needs_drying' | 'owner'
>;
/**
 * What `GET /api/spools` takes: the filters, and how the list is sorted and
 * given in pages. `fields` is the app's own: custom field filters by field
 * id, which go into the address as `cf_<id>`.
 */
export type SpoolQuery = Query<'spools_list'> & { fields?: Record<string, string> };
export type SpoolSummary = S['SpoolSummary'];
export type FilamentSpecs = S['FilamentSpecs'];
/** How a filament looks, as sent when adding or changing one. */
export type FilamentLook = Pick<S['NewFilament'], 'color_hexes' | 'multi_color' | 'finish'>;
export type NewFilament = S['NewFilament'];
export type Filament = S['Filament'];
export type UpdateFilament = S['NewFilament'];
export type UpdateSpool = S['UpdateSpool'];
export type CreateSpool = S['CreateSpool'];
export type WeightAdjustment = S['WeightAdjustment'];
export type CheckSpool = S['CheckSpool'];
export type ByHandPrint = S['ByHandPrint'];
export type MoveSpool = S['MoveSpool'];
export type MovedSpools = S['MovedSpools'];
export type WeightEvent = S['WeightEvent'];
export type WeightChange = S['WeightChange'];
export type InventoryStats = S['InventoryStats'];
export type MaterialStock = S['MaterialStock'];
export type Brand = S['Brand'];
export type ReusableSpool = S['ReusableSpool'];
export type NewReusableSpool = S['NewReusableSpool'];
export type KnownSpool = S['KnownSpool'];
export type Material = S['Material'];
export type MaterialDefaults = S['MaterialDefaults'];
export type NewMaterial = S['NewMaterial'];
export type Access = S['Access'];
export type ShareAccess = S['ShareAccess'];
export type Location = S['Location'];
export type LocationShare = S['LocationShare'];
export type NewLocation = S['NewLocation'];
export type NewLocations = S['NewLocations'];
export type Activity = S['Activity'];
export type Printer = S['Printer'];
export type ToolNozzle = S['ToolNozzle'];
export type NewPrinter = S['NewPrinter'];
export type ConnectionKind = S['ConnectionKind'];
export type LinkState = S['LinkState'];
export type Tray = S['Tray'];
export type PrinterLive = S['PrinterLive'];
export type AmsUnit = S['AmsUnit'];
export type PrinterFault = S['PrinterFault'];
export type PrinterTelemetry = S['PrinterTelemetry'];
export type Heater = S['Heater'];
export type PrinterSlot = S['PrinterSlot'];
export type LoadedSpool = S['LoadedSpool'];
export type PrinterConnection = S['PrinterConnection'];
export type SaveConnection = S['SaveConnection'];
export type FoundPrinter = S['FoundPrinter'];
export type DiscoveryResult = S['DiscoveryResult'];
export type ScanRange = S['ScanRange'];
/** The values you can tune per printer. Empty ones fall back to the filament's. */
export type TunedValues = Pick<
	S['TunedSettings'],
	| 'nozzle_temp_c'
	| 'first_layer_nozzle_temp_c'
	| 'bed_temp_c'
	| 'print_speed_mm_s'
	| 'max_volumetric_speed_mm3_s'
	| 'flow_ratio'
	| 'pressure_advance'
	| 'retraction_length_mm'
	| 'retraction_speed_mm_s'
	| 'fan_speed_pct'
	| 'drying_temp_c'
	| 'drying_time_min'
>;
export type TunedSettings = S['TunedSettings'];
export type FilamentPrices = S['FilamentPrices'];
export type PricePoint = S['PricePoint'];
export type SaveTunedSettings = S['SaveTunedSettings'];
export type AppSettings = S['AppSettings'];
export type FieldSource = S['FieldSource'];
export type ParseDraft = S['ParseDraft'];
export type ParseResult = S['ParseResult'];
export type LabelPhoto = S['LabelPhoto'];
export type AiStatus = S['AiStatus'];
export type HumidityReading = S['HumidityReading'];
export type NewHumidityReading = S['NewHumidityReading'];
export type EquipmentCategory = S['EquipmentCategory'];
export type Equipment = S['Equipment'];
export type SaveEquipment = S['SaveEquipment'];
/** `category` may be empty in the filter form, for every category. */
export type EquipmentFilter = With<
	Query<'equipment_list'>,
	{
		category?: EquipmentCategory | '';
		/** Only the items running low. The page's own filter; the server doesn't take it. */
		low?: boolean;
	}
>;
export type Photo = S['Photo'];
export type PrintSlotStatus = S['PrintSlotStatus'];
export type Print = S['Print'];
export type PrintOrder = S['PrintOrder'];
export type PrintOutcome = S['PrintOutcome'];
export type PrintFailureReason = S['PrintFailureReason'];
export type FailureReasonCount = S['FailureReasonCount'];
export type Project = S['Project'];
export type Customer = S['Customer'];
export type NewCustomer = S['NewCustomer'];
export type CustomerMatch = S['CustomerMatch'];
export type CustomersImported = S['CustomersImported'];
export type ImportOrder = S['ImportOrder'];
export type OrdersImported = S['OrdersImported'];
export type Product = S['Product'];
export type ProductOption = S['ProductOption'];
export type NewProduct = S['NewProduct'];
export type Address = S['Address'];
export type NewAddress = S['NewAddress'];
export type Payment = S['Payment'];
export type OrderDocument = S['OrderDocument'];
export type OrderFilament = S['OrderFilament'];
export type UncountedReason = S['UncountedReason'];
export type PaymentKind = S['PaymentKind'];
export type ShopAccess = S['ShopAccess'];
export type ShopMember = S['ShopMember'];
export type ShopInvite = S['ShopInvite'];
export type ShopInvitation = S['ShopInvitation'];
export type NewShopMember = S['NewShopMember'];
export type NewPayment = S['NewPayment'];
export type Package = S['Package'];
export type NewPackage = S['NewPackage'];
export type NewParcel = S['NewParcel'];
export type Credit = S['Credit'];
export type CreditItem = S['CreditItem'];
export type NewCredit = S['NewCredit'];
export type TaxReport = S['TaxReport'];
export type CurrencyTaxReport = S['CurrencyTaxReport'];
export type TaxCheckWhy = S['TaxCheckWhy'];
export type PaymentMethod = S['PaymentMethod'];
export type InvoiceSettings = S['InvoiceSettings'];
export type InvoiceEmailSettings = S['InvoiceEmailSettings'];
/** What an email to a customer is about. */
export type EmailKind = S['EmailKind'];
export type EtsyStatus = S['EtsyStatus'];
export type SaveEtsy = S['SaveEtsy'];
export type EtsySync = S['EtsySync'];
export type WooStatus = S['WooStatus'];
export type SaveWoo = S['SaveWoo'];
export type WooSync = S['WooSync'];
export type StripeStatus = S['StripeStatus'];
export type SaveStripe = S['SaveStripe'];
export type StripeAsks = S['StripeAsks'];
export type StripeLink = S['StripeLink'];
export type NewStripeLink = S['NewStripeLink'];
export type QuoteLink = S['QuoteLink'];
export type QuoteLinksEnabled = S['QuoteLinksEnabled'];
export type MadeQuoteLink = S['MadeQuoteLink'];
export type CustomerQuoteView = S['CustomerQuoteView'];
export type EmailInvoice = S['EmailInvoice'];
export type NewPaymentMethod = S['NewPaymentMethod'];
export type SetOrderCosts = S['SetOrderCosts'];
export type ShopCosts = S['ShopCosts'];
export type TaxSettings = S['TaxSettings'];
export type TaxRate = S['TaxRate'];
export type TaxRatePart = S['TaxRatePart'];
export type NewTaxRate = S['NewTaxRate'];
export type TaxChoice = S['TaxChoice'];
export type TaxMode = S['TaxMode'];
export type UntaxedReason = S['UntaxedReason'];
export type CustomerTax = S['CustomerTax'];
export type CustomerTaxStatus = S['CustomerTaxStatus'];
export type ExemptReason = S['ExemptReason'];
export type OrderTax = S['OrderTax'];
export type OrderTotals = S['OrderTotals'];
export type TaxSuggestion = S['TaxSuggestion'];
export type Order = S['Order'];
export type PrintSuggestion = S['PrintSuggestion'];
export type SuggestedPart = S['SuggestedPart'];
export type OrderLine = S['OrderLine'];
export type OrderPrint = S['OrderPrint'];
export type OrderEvent = S['OrderEvent'];
export type CustomerDetails = S['CustomerDetails'];
export type HistoryEntry = S['HistoryEntry'];
export type OrderStatus = S['OrderStatus'];
export type DeliveryMethod = S['DeliveryMethod'];
export type NewOrder = S['NewOrder'];
export type NewOrderLine = S['NewOrderLine'];
export type OrderFilter = Query<'orders_list'>;
export type OrderBoard = S['OrderBoard'];
export type OrderView = NonNullable<OrderFilter['view']>;
export type OrderSort = NonNullable<OrderFilter['sort']>;
export type ItemSuggestion = S['ItemSuggestion'];
export type PlannedFilament = S['PlannedFilament'];
export type QueueEntry = S['QueueEntry'];
export type QueueNeed = S['QueueNeed'];
export type NewQueueEntry = S['NewQueueEntry'];
export type UpdateQueueEntry = S['UpdateQueueEntry'];
export type NewProject = S['NewProject'];
export type UsageStats = S['UsageStats'];
export type UsageGroup = S['UsageGroup'];
export type SlicerAccuracy = S['SlicerAccuracy'];
export type SlicerAccuracyRow = S['SlicerAccuracyRow'];
export type UsageRecords = S['UsageRecords'];
export type PrintRecord = S['PrintRecord'];
export type ModelRecord = S['ModelRecord'];
export type FilamentRecord = S['FilamentRecord'];
export type PrintSlot = S['PrintSlot'];
export type MixedLot = S['MixedLot'];
export type AssignSlot = S['AssignSlot'];
export type SlicerProfile = S['SlicerProfile'];
export type Role = S['Role'];
export type User = S['User'];
export type NewUser = S['NewUser'];
export type AuthStatus = S['AuthStatus'];
export type Credentials = S['Credentials'];
export type Registration = S['Registration'];
export type TokenScope = S['TokenScope'];
export type ApiToken = S['ApiToken'];
export type CreateApiToken = S['CreateApiToken'];
export type NewApiToken = S['NewApiToken'];
export type SpoolmanToken = S['SpoolmanToken'];
export type SpoolmanClient = S['SpoolmanClient'];
export type NewSpoolmanToken = S['NewSpoolmanToken'];
export type Helper = S['Helper'];
export type PairingCode = S['PairingCode'];
export type RemovedHelper = S['RemovedHelper'];
export type AdminSettings = S['AdminSettings'];
export type StorageUse = S['StorageUse'];
export type BackupSettings = S['BackupSettings'];
export type BackupCheck = S['BackupCheck'];
export type BackupFile = S['BackupFile'];
export type BackupRemote = S['BackupRemote'];
export type SaveBackupRemote = S['SaveBackupRemote'];
export type BackupOverview = S['BackupOverview'];
/**
 * Work the server does in the background. `T` is what it makes: a
 * `LibraryScan`, a `BackupFile` or a `BackupCheck`.
 */
export type Job<T = unknown> = With<
	S['Job'],
	{ kind: JobKind | (string & {}); state: JobState; result: T | null }
>;
export type Restored = S['Restored'];
export type LabelTemplate = S['LabelTemplate'];
export type SaveLabelTemplate = S['SaveLabelTemplate'];
export type CatalogSource = S['CatalogSource'];
export type CatalogEntry = S['CatalogEntry'];
export type CatalogSize = S['CatalogSize'];
export type CatalogMatch = S['CatalogMatch'];
export type CatalogStatus = S['CatalogStatus'];
export type CatalogSearch = S['CatalogResults'];
export type AiSettings = With<S['AiSettings'], { provider: AiProvider }>;
export type SaveAiSettings = S['SaveAiSettings'];
export type LoggingSettings = S['LoggingSettings'];
export type UpdateLoggingSettings = S['UpdateLoggingSettings'];
export type RetentionSettings = S['RetentionSettings'];
export type UpdateRetentionSettings = S['UpdateRetentionSettings'];
export type ExchangeRates = S['ExchangeRates'];
export type ExchangeRate = S['ExchangeRate'];
export type UpdateExchangeRates = S['UpdateExchangeRates'];
export type HomeCosts = S['HomeCosts'];
export type LogLevel = S['LogLevel'];
export type LogRotation = S['LogRotation'];
export type NotificationChannel = With<
	S['NotificationChannel'],
	{ kind: ChannelKind; events: NotificationEvent[] }
>;
export type SaveChannel = With<
	S['SaveChannel'],
	{ kind: ChannelKind; events?: NotificationEvent[] | null }
>;
export type Integrations = S['Integrations'];
export type SaveIntegrations = S['SaveIntegrations'];
export type MqttInput = S['MqttInput'];
export type MqttInputs = S['MqttInputs'];
export type SaveMqttInput = S['SaveMqttInput'];
export type Reorder = S['Reorder'];
export type StockForecast = S['StockForecast'];
export type MaterialForecast = S['MaterialForecast'];
export type ReorderOutlook = S['ReorderOutlook'];
export type LocationHumidity = S['LocationHumidity'];
export type WearPeriod = S['WearPeriod'];
export type Wear = S['Wear'];
export type SaveWear = S['SaveWear'];
export type MaintenanceTask = S['MaintenanceTask'];
export type SaveMaintenanceTask = S['SaveMaintenanceTask'];
export type MaintenanceEntry = S['MaintenanceEntry'];
export type NewMaintenanceEntry = S['NewMaintenanceEntry'];
export type MaintenanceDone = S['MaintenanceDone'];
export type DryingSession = S['DryingSession'];
export type StartDrying = S['StartDrying'];
export type Dryer = S['Dryer'];
export type NewDryer = S['NewDryer'];
export type SpoolSlot = S['SpoolSlot'];
export type SpoolDrying = S['SpoolDrying'];
export type UpdateStatus = S['UpdateStatus'];
export type Release = S['Release'];
export type About = S['About'];
export type ServerTime = S['ServerTime'];
export type AboutDetails = S['AboutDetails'];
export type SoftwareComponent = S['Component'];
export type BatchChange = S['BatchChange'];
export type SpoolBatch = S['SpoolBatch'];
export type BatchResult = S['BatchResult'];
export type OrderItem = S['OrderItem'];
export type ScanResult = S['ScanResult'];
export type LibraryModel = S['LibraryModel'];
export type ModelFile = S['ModelFile'];
export type SlicedPlate = S['SlicedPlate'];
export type LibraryModelDetail = S['LibraryModelDetail'];
export type SaveModel = S['SaveModel'];
export type ModelFilter = With<
	Omit<Query<'models_list'>, 'limit' | 'cursor'>,
	{ sort?: 'name' | 'newest' | 'oldest' | 'size' }
>;
export type FacetCount = S['FacetCount'];
export type ModelFacets = S['ModelFacets'];
export type DuplicateFiles = S['DuplicateFiles'];
export type UploadDuplicate = S['UploadDuplicate'];
export type UploadConflict = S['UploadConflict'];
export type ModelBatch = S['ModelBatch'];
export type LibraryScan = S['LibraryScan'];

// --- Frontend only: the server has no type of these. ---

/** Whose photo it is: exactly one of these. */
export type PhotoOwner =
	| { spool_id: string }
	| { filament_id: string }
	| { equipment_id: string }
	| { print_id: string }
	| MachineOwner;

/** Whose picture it is: a printer or a dryer has one at most. */
export type MachineOwner = { printer_id: string } | { dryer_id: string };

/** Amounts by currency code, e.g. `{ USD: 12.5 }`. */
export type Costs = Record<string, number>;

// --- Not generated yet: the server sends these as plain text, so the values
// it uses are listed by hand and have to be kept in step with it. (`Job`,
// `AiSettings`, `NotificationChannel` and `SaveChannel` above are the
// server's types with these put in.) ---

export type JobKind = 'library_scan' | 'backup' | 'backup_check';

export type JobState = 'running' | 'done' | 'failed' | 'cancelled' | 'interrupted';

export type AiProvider = 'none' | 'local' | 'claude';

export type ChannelKind =
	| 'ntfy'
	| 'webhook'
	| 'email'
	| 'home_assistant'
	| 'slack'
	| 'discord'
	| 'telegram'
	| 'pushover'
	| 'gotify';

/** The events a channel picks one by one, besides low stock, prints that wait and drying due. */
export type NotificationEvent =
	| 'print_finished'
	| 'print_failed'
	| 'printer_offline'
	| 'printer_error'
	| 'humidity_high'
	| 'spool_emptied'
	| 'drying_finished'
	| 'maintenance_due'
	| 'equipment_low'
	| 'etsy_order'
	| 'quote_accepted'
	| 'order_due'
	| 'payment_late'
	| 'order_paid'
	| 'order_status'
	| 'backup_failed'
	| 'backup_ok'
	| 'update_available';
