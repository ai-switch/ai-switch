export type ApiError = {
  code: string;
  message: string;
  details?: string | null;
  recoverable: boolean;
  operation_id?: string | null;
};

export type Batch = {
  id: string;
  name: string;
  source: string;
  notes?: string | null;
  sort_order: number;
  created_at: string;
  updated_at: string;
};

export type AccountStatus = "ok" | "warning" | "error" | "revoked" | "paused";

export type RouteCredentialKind = "official" | "api";

/** 可重试的失败类别。硬判定错误（额度/权限/内容/参数/401/403）不在此列。 */
export type RouteRetryClassKey =
  | "transport"
  | "server_error"
  | "rate_limit"
  | "capacity"
  | "semantic";

/** null / 字段缺失 = 跟随通用「额外重试次数」。 */
export type RouteRetryClassLimits = Record<RouteRetryClassKey, number | null>;

export type RouteCredentialFailurePolicy = {
  retry_count: number;
  retry_interval_ms: number;
  semantic_error_threshold: number;
  cooldown_enabled: boolean;
  cooldown_seconds: number;
  error_status_enabled: boolean;
  /** 流式上游中途断掉时是否由网关自动续写。 */
  stream_continue_enabled: boolean;
  /** 该账号允许的最大续写轮次；0 等同于关闭。 */
  stream_continue_max: number;
  /** 重试/续写都失败后，是否切到池内其它账号（仅聚合模式有效）。 */
  failover_enabled: boolean;
  /** 按错误类别单独设置额外重试次数；null 表示跟随 retry_count。 */
  retry_class_limits: RouteRetryClassLimits;
  /** 容量不足类专用重试间隔（毫秒）；0 表示跟随 retry_interval_ms。 */
  capacity_retry_interval_ms: number;
  /** 整次请求重试总时长上限（秒）；0 表示只按次数限制。 */
  max_retry_elapsed_seconds: number;
  /**
   * 流式响应开头只有零输出建流帧时，最多扣住多久等后续帧（毫秒）。
   * 0 表示收到建流帧立即提交、不再等待失败帧。
   */
  stream_prelude_wait_ms: number;
  /**
   * 已经输出正文后，上游才在 SSE 流里报容量不足 / 限流 / 5xx 时，是否扣住
   * 失败帧并复用续写管线把同一条响应接完。默认关闭；额度、内容审核、
   * 上下文超长等硬判决永远不进入这条路径。
   */
  stream_salvage_enabled: boolean;
};

export type PlatformId =
  | "codex"
  | "claude"
  | "gemini"
  | "grok"
  | "opencode"
  | "openclaw"
  | "hermes";

export type ApiDialect = "openai" | "openai-responses" | "anthropic" | "gemini";

export type CapabilityAvailability = "supported" | "partial" | "unavailable";

export type PlatformSupportLevel = "supported" | "partial";

export type CapabilityRule = {
  availability: CapabilityAvailability;
  reason_code?: string | null;
  credential_kinds: string[];
  requires_base_url: boolean;
  requires_api_dialect: boolean;
};

export type PlatformOperations = {
  route_credentials: CapabilityRule;
  generic_api_routing: CapabilityRule;
  config_write: CapabilityRule;
  official_import: CapabilityRule;
  official_account_routing: CapabilityRule;
  deeplink_import: CapabilityRule;
  official_quota: CapabilityRule;
  model_test: CapabilityRule;
  terminal_launch: CapabilityRule;
  session_resume: CapabilityRule;
};

export type PlatformCapability = {
  platform: PlatformId;
  display_name: string;
  support_level: PlatformSupportLevel;
  operations: PlatformOperations;
};

/** Free space on one volume the app writes to. */
export type DiskVolumeSpace = {
  /** `C:` on Windows, the mount point on Unix. */
  label: string;
  /** The directory that was probed. */
  path: string;
  total_bytes: number;
  available_bytes: number;
  low: boolean;
};

/**
 * Free space across the system drive and the volume holding `~/.ai-switch`.
 * `volumes` is empty when nothing could be probed, which reads as "not low".
 */
export type DiskSpaceStatus = {
  threshold_bytes: number;
  low: boolean;
  volumes: DiskVolumeSpace[];
};

/**
 * How much of the database file is unused space.
 *
 * `reclaimable_bytes` is the freelist: pages the app has stopped using but that
 * still occupy the file. Only a compaction returns them to the filesystem, and
 * it is the difference between this figure and zero that says whether one is
 * worth running.
 */
export type UsageHistoryStorage = {
  reclaimable_bytes: number;
};

/**
 * What a response-preview cleanup cleared.
 *
 * The preview is the largest thing a usage row stores; deleting it changes no
 * statistic, because those live in their own columns. `clearedRows` is how many
 * rows were stripped, `freedMetadataBytes` the logical shrink, and
 * `reclaimableBytes` how much a follow-up compaction could now return to disk.
 */
export type ResponseBodyCleanup = {
  clearedRows: number;
  freedMetadataBytes: number;
  reclaimableBytes: number;
};

import type { AudioDialect } from "../audioPlatforms";
import type { VideoDialect } from "../videoPlatforms";

/// 账号声明的线协议。
///
/// 文本平台用前四项（`ApiDialect`）；**视频平台用 `VideoDialect`**——视频的
/// 「供应商」就是线协议（可灵 / 方舟 / … 的请求体形状各不相同），而平台恒为
/// `video`。后端按平台分别校验，所以这里并成一个联合即可。
export type InterfaceFormat =
  | "openai"
  | "openai-responses"
  | "anthropic"
  | "gemini"
  | VideoDialect
  | AudioDialect;

export type AnthropicApiKeyField = "ANTHROPIC_API_KEY" | "ANTHROPIC_AUTH_TOKEN";

export type BatchChild = {
  item_type: "provider" | "official_account";
  id: string;
  title: string;
  subtitle?: string | null;
  platform?: string | null;
  status: AccountStatus;
};

export type BatchGroup = {
  batch: Batch;
  health: "ok" | "warning" | "error";
  children: BatchChild[];
};

export type Provider = {
  id: string;
  name: string;
  kind: string;
  base_url?: string | null;
  model_config_json: string;
  target_options_json: string;
  secret_ref?: string | null;
  status: string;
  sort_order: number;
  created_at: string;
  updated_at: string;
};

export type OfficialAccount = {
  id: string;
  platform: string;
  display_name: string;
  email?: string | null;
  plan?: string | null;
  account_metadata_json: string;
  secret_ref?: string | null;
  quota_snapshot_id?: string | null;
  status: AccountStatus;
  sort_order: number;
  created_at: string;
  updated_at: string;
};

export type NewOfficialAccount = {
  platform: string;
  display_name: string;
  email?: string | null;
  plan?: string | null;
  account_metadata_json: string;
  secret_ref?: string | null;
};

export type UpdateOfficialAccount = {
  display_name: string;
  email?: string | null;
  plan?: string | null;
  account_metadata_json: string;
  secret_ref?: string | null;
  status: AccountStatus;
};

export type ModelMapping = {
  from: string;
  to: string;
  capabilities?: string[] | null;
  supports_image_input?: boolean | null;
  label?: string | null;
  supports_1m?: boolean | null;
  context_window?: number | null;
  max_context_window?: number | null;
  reasoning_levels?: string[] | null;
};

export type RouteModelsFetchRequest = {
  base_url: string;
  api_key: string;
  interface_format?: InterfaceFormat | string | null;
  api_key_field?: AnthropicApiKeyField | string | null;
};

export type FetchedRouteModelReasoningLevel = {
  effort: string;
  description?: string | null;
};

export type FetchedRouteModel = {
  id: string;
  /** Only the local management catalog returns the merged upstream targets. */
  upstream_models?: string[];
  owned_by?: string | null;
  supports_1m?: boolean | null;
  supported_reasoning_levels?: FetchedRouteModelReasoningLevel[];
  default_reasoning_level?: string | null;
  /** Codex advertises a per-model context window; absent means the client's own
   * default applies. */
  context_window?: number | null;
};

export type RouteCredentialModelStatus = "ok" | "error" | "paused";

export type RouteCredentialModelState = {
  route_credential_id: string;
  model_key: string;
  aliases: string[];
  status: RouteCredentialModelStatus;
  transient_failure_count: number;
  cooldown_until?: string | null;
  semantic_failure_streak_count: number;
  last_failure_kind?: string | null;
  last_failure_message?: string | null;
  last_failure_response_json?: string | null;
  created_at: string;
  updated_at: string;
};

export type RouteCredential = {
  id: string;
  platform: string;
  kind: RouteCredentialKind;
  provider?: string;
  display_name: string;
  email?: string | null;
  status: AccountStatus;
  sort_order: number;
  route_priority: number;
  max_concurrency: number;
  batch_id?: string | null;
  batch_name?: string | null;
  secret_payload_json: string;
  config_json: string;
  preview_json: string;
  subscription_type?: string | null;
  primary_remain?: number | null;
  weekly_remain?: number | null;
  reset_primary?: string | null;
  reset_weekly?: string | null;
  quota_remaining?: number | null;
  quota_limit?: number | null;
  quota_used?: number | null;
  quota_updated_at?: string | null;
  archived_at?: string | null;
  transient_failure_count?: number;
  next_retry_at?: string | null;
  cooldown_until?: string | null;
  last_failure_kind?: string | null;
  last_failure_message?: string | null;
  last_failure_response_json?: string | null;
  active_request_count?: number;
  model_states?: RouteCredentialModelState[];
  request_count?: number;
  success_count?: number;
  failure_count?: number;
  success_rate?: number | null;
  /** Duration in milliseconds of the most recent request (success or failure). */
  last_duration_ms?: number | null;
  /** Average duration in milliseconds of the most recent 10 successful requests. */
  avg_recent_duration_ms?: number | null;
  /** Output tokens/s over the most recent 10 successful requests, ×1000. */
  recent_tps_milli?: number | null;
  created_at: string;
  updated_at: string;
};

export type QuotaRefreshOutcome = {
  credential: RouteCredential;
  updated: boolean;
  source: string;
  message?: string | null;
};

/** Which relay panel dialect an account's balance is read with. */
export type RelayBalanceProvider = "new_api" | "sub2api" | "ai-switch-saas" | "custom";

/** Mirrors a built-in `config_json.relay_balance` block. */
export type RelayBalanceConfig = {
  provider: RelayBalanceProvider;
  endpoint?: string;
  remaining_path?: string;
  used_path?: string;
  limit_path?: string;
  plan_path?: string;
  unit?: string;
  divisor?: number | null;
};

/** A provider-owned driver is deliberately opaque to the generic form. */
export type ProviderBalanceConfig = {
  driver_id: string;
  settings?: Record<string, unknown>;
};

export type RelayBalanceSelectionConfig = RelayBalanceConfig | ProviderBalanceConfig;

/** Mirrors `config_json.relay_balance_snapshot`. Money is a float, not a quota int. */
export type RelayBalanceSnapshot = {
  /** Present for the built-in relay dialects. */
  provider?: RelayBalanceProvider;
  /** Present for a provider-owned balance driver. */
  driver_id?: string;
  plan_name?: string | null;
  group_name?: string | null;
  remaining?: number | null;
  used?: number | null;
  limit?: number | null;
  unit: string;
  unlimited?: boolean;
  /**
   * The figures describe the relay panel account rather than this one key, which is
   * what an uncapped new-api token forces. Every account on the same panel then
   * reports the same number, so the badge has to say so.
   */
  account_level?: boolean;
  expires_at?: string | null;
  source_url: string;
  checked_at: string;
  notes?: string[];
};

export type RelayBalanceRefreshOutcome = {
  credential: RouteCredential;
  updated: boolean;
  source: string;
  message?: string | null;
};

export type CreateApiRouteCredentialInput = {
  platform: string;
  provider?: string | null;
  display_name: string;
  api_key: string;
  base_url: string;
  interface_format: InterfaceFormat;
  model_mappings_json: string;
  fetched_models_json?: string | null;
  api_key_field?: AnthropicApiKeyField | string | null;
  preview_json?: string | null;
  batch_id?: string | null;
  responses_custom_tool_compat?: boolean | null;
  responses_plaintext_reasoning_compat?: "auto" | "on" | "off" | null;
  request_brotli_compression?: "auto" | "on" | "off" | null;
  responses_encrypted_content_cleanup?: boolean | null;
  responses_cross_resource_strip?: "auto" | "on" | "off" | null;
  force_reasoning_content?: boolean | null;
  content_rejection_compat?: "trim_old_tool_outputs" | "off" | null;
  user_agent?: string | null;
  relay_balance_provider?: RelayBalanceProvider | null;
  /** Relay panel account access token, stored beside the api_key in the secret. */
  relay_balance_access_token?: string | null;
  /** Numeric panel user id that goes with the access token (New-Api-User header). */
  relay_balance_access_token_user_id?: string | null;
};

export type CopyRouteCredentialInput = {
  target_platform: PlatformId;
  api_key?: string | null;
};

export type UpdateRouteCredentialInput = {
  provider?: string | null;
  display_name: string;
  email?: string | null;
  status: AccountStatus;
  route_priority: number;
  max_concurrency: number;
  secret_payload_json: string;
  config_json: string;
  preview_json: string;
};

export type RouteCredentialImportResult = {
  imported: RouteCredential[];
  failed: Array<{ label: string; error: string }>;
};

export type RouteCredentialFilterOption = {
  key: string;
  label: string;
};

export type RouteCredentialPoolScope = "in_pool" | "out_of_pool" | "archived";

export type RecoveryMode = "off" | "scheduled" | "healthcheck";

export type RecoveryRule = {
  mode: RecoveryMode;
  times: string[];
  probe_interval_minutes?: number | null;
};

export type TransferPlatformChoice = {
  item_index: number;
  platform: string;
  interface_format?: string | null;
};

export type RouteCredentialSelectionContext = {
  group_id?: string | null;
  /** 只读多组合并视图（备份分组）：导出覆盖任一列出分组的成员。 */
  group_ids?: string[] | null;
  platform: string;
  pool_scope: RouteCredentialPoolScope;
};

export type ExportRouteCredentialsInput = {
  selection_context: RouteCredentialSelectionContext;
  credential_ids: string[];
  include_enhanced_metadata?: boolean;
};

export type RouteCredentialTransferIssue = {
  item_index?: number | null;
  display_name?: string | null;
  code: string;
  field?: string | null;
};

export type RouteCredentialExportCounts = {
  total: number;
  official: number;
  api: number;
};

export type RouteCredentialSchemeLink = {
  credential_id: string;
  display_name: string;
  url?: string | null;
  issue_code?: string | null;
};

export type RouteCredentialExportResult = {
  json_text: string | null;
  suggested_file_name: string;
  counts: RouteCredentialExportCounts;
  scheme_links: RouteCredentialSchemeLink[];
  warnings: RouteCredentialTransferIssue[];
  errors: RouteCredentialTransferIssue[];
};

export type SaveRouteCredentialExportResult = {
  cancelled: boolean;
  file_name?: string | null;
};

/** 排错数据导出（实时日志 + 环境与设置摘要 + 账号概况，brotli 压缩）。 */
export type SaveRouteProxyDiagnosticsResult = {
  cancelled: boolean;
  file_name?: string | null;
  /** 打包进去的实时日志条数。 */
  entries: number;
  /** 压缩后的大小（字节），用来告诉用户发出去的文件多大。 */
  byte_size: number;
};

export type PreviewRouteCredentialImportInput = {
  text: string;
  ambiguous_platform_choices: TransferPlatformChoice[];
};

export type RouteCredentialImportPreviewItem = {
  item_index: number;
  display_name_masked: string;
  platform?: string | null;
  kind?: string | null;
  cpa_section?: string | null;
  disposition: string;
  issue_codes: string[];
};

export type RouteCredentialImportPreviewCounts = {
  total: number;
  official: number;
  api: number;
  importable: number;
  duplicates: number;
  conflicts: number;
  errors: number;
  restorable_pool_count: number;
  batch_count: number;
  platform_counts: Record<string, number>;
  cpa_section_counts: Record<string, number>;
  legacy_type_counts: Record<string, number>;
  restorable_pool_counts: Record<string, number>;
};

export type RouteCredentialImportPreview = {
  counts: RouteCredentialImportPreviewCounts;
  items: RouteCredentialImportPreviewItem[];
};

export type ImportRouteCredentialsInput = {
  text: string;
  ambiguous_platform_choices: TransferPlatformChoice[];
  restore_pool_membership: boolean;
};

export type RouteCredentialImportOutcome = {
  imported: number;
  skipped_duplicates: number;
  conflicts: number;
  failed: number;
  restored_pool_members: number;
};

/** Third-party desktop clients whose accounts AI Switch can read. */
export type ExternalImportClient = "cc-switch" | "codex-plus" | "magpie";

export type PreviewExternalClientImportInput = {
  client: ExternalImportClient;
  platform: string;
  /** `null` means "look in the client's default config location". */
  source_path?: string | null;
};

export type ImportExternalClientAccountsInput = {
  client: ExternalImportClient;
  platform: string;
  source_path?: string | null;
  /** The source client's own record ids, taken verbatim from the preview. */
  source_ids: string[];
};

export type ExternalClientAccountPreviewItem = {
  source_id: string;
  display_name: string;
  platform: string;
  /** `api` (relay/provider) or `official` (OAuth subscription). */
  kind: "api" | "official";
  interface_format?: string | null;
  base_url?: string | null;
  api_key_masked?: string | null;
  model_mapping_count: number;
  /** `create` | `overwrite` | `error`. */
  disposition: string;
  existing_credential_id?: string | null;
  existing_display_name?: string | null;
  issue_codes: string[];
};

export type ExternalClientImportPreviewCounts = {
  total: number;
  importable: number;
  create: number;
  overwrite: number;
  errors: number;
  official: number;
  other_platform: number;
  other_platform_counts: Record<string, number>;
  unsupported: number;
  unsupported_counts: Record<string, number>;
};

export type ExternalClientImportPreview = {
  client: string;
  source_path: string;
  counts: ExternalClientImportPreviewCounts;
  items: ExternalClientAccountPreviewItem[];
};

export type ExternalClientImportOutcome = {
  created: number;
  overwritten: number;
  skipped: number;
  failed: number;
  imported: RouteCredential[];
  /** Ids of newly created accounts; overwrites keep their existing pool state. */
  created_ids: string[];
};

export type RouteCredentialPage = {
  items: RouteCredential[];
  total: number;
  page: number;
  page_count: number;
  page_size: number;
  previous_page_account_id?: string | null;
  next_page_account_id?: string | null;
  filter_options: RouteCredentialFilterOption[];
  official_account_count: number;
};

export type RouteCredentialPageRequest = {
  platform: string;
  provider?: string | null;
  kind?: RouteCredentialKind | null;
  page: number;
  page_size: number;
  filters: string[];
  pool_scope: RouteCredentialPoolScope;
  group_id?: string | null;
  /** 搜索账号名称、邮箱、供应商和批次名；在分页前由服务端执行。 */
  keyword?: string | null;
  /** 只读多组合并视图（备份分组）：成员属于任一列出分组即命中；与 group_id 互斥。 */
  group_ids?: string[] | null;
  /// 只列声明了该能力的账号（`model_mappings[*].capabilities`）。codex 页的
  /// 「生图」段靠它把生图账号从池里筛出来；不传则与从前完全一致。
  capability?: string | null;
};

export type ReorderRouteCredentialInput = {
  provider?: string | null;
  kind?: RouteCredentialKind | null;
  group_id?: string | null;
  keyword?: string | null;
  platform: string;
  moved_account_id: string;
  previous_account_id?: string | null;
  next_account_id?: string | null;
  filters: string[];
  pool_scope: RouteCredentialPoolScope;
  page_size: number;
  /// 与分页请求同义：拖拽排序后要回到同一批账号。
  capability?: string | null;
};

export type RoutePoolUsageLog = {
  id: string;
  account_id?: string | null;
  account_name?: string | null;
  source_label: string;
  metric_type: string;
  amount: number;
  unit: string;
  metadata_json: string;
  created_at: string;
  input_tokens?: number | null;
  output_tokens?: number | null;
  cache_tokens?: number | null;
  price_usd_micros?: number | null;
  price_cny_micros?: number | null;
  price_currency?: "usd" | "cny" | null;
  /**
   * `upstream` when the response carried a real price, `estimated` when it was
   * computed locally from tokens, null when the request has no price at all.
   */
  price_source?: "upstream" | "estimated" | null;
};

export type RoutePoolStats = {
  member_count: number;
  request_count: number;
  token_count: number;
  input_token_count: number;
  output_token_count: number;
  cache_token_count: number;
  cost_micros: number;
  recent_logs: RoutePoolUsageLog[];
  requests: RoutePoolUsageLog[];
  request_row_count: number;
  request_page: number;
  request_page_size: number;
};

/**
 * How a platform names the models its pool advertises. `aggregate` merges the
 * pool into one word list and rotates; `precise` gives every API account its own
 * `账号/模型` entries and merges subscription accounts under their vendor prefix (`openai/`, `claude/`, `grok/`, `gemini/`).
 */
export type RoutePoolModelMode = "aggregate" | "precise";

export type RoutePoolState = {
  platform: string;
  groups: RoutePoolGroup[];
  group_id?: string | null;
  active_group_id?: string | null;
  account_ids: string[];
  model_mode: RoutePoolModelMode;
  /** Ordered baseline model ids used when an account has no explicit mapping. */
  baseline_models: string[];
  /** Built-in defaults for the platform, used by the editor's reset action. */
  default_baseline_models: string[];
  stats: RoutePoolStats;
};

export type RoutePoolGroup = {
  id: string;
  platform: string;
  name: string;
  sort_order: number;
  is_internal: boolean;
  is_active: boolean;
  account_count: number;
  created_at: string;
  updated_at: string;
};

export type CreateRoutePoolGroupInput = {
  platform: string;
  name: string;
  is_internal: boolean;
};

export type UpdateRoutePoolGroupInput = {
  platform: string;
  id: string;
  name?: string | null;
  is_internal?: boolean | null;
  activate: boolean;
  sort_order?: number | null;
};

export type DeleteRoutePoolGroupInput = {
  platform: string;
  id: string;
};

export type DeleteClaudeBackupGroupInput = {
  platform: string;
};

export type SetRoutePoolBaselineModelsInput = {
  platform: string;
  /** Ordered model ids; blank rows are ignored and an all-blank list resets defaults. */
  models: string[];
};
export type SetRoutePoolGroupMembersInput = {
  platform: string;
  group_id: string;
  account_ids: string[];
};

/** Aggregated token counts and estimated cost for one grouping. */
export type SessionUsageTotals = {
  request_count: number;
  input_tokens: number;
  output_tokens: number;
  cache_write_tokens: number;
  cache_read_tokens: number;
  /** Estimated cost in USD micros (1 USD = 1_000_000). */
  cost_micros: number;
  /**
   * Requests whose model has no known rate and therefore contribute no cost.
   * Non-zero means the total is a lower bound, not a complete figure.
   */
  unpriced_request_count: number;
};

/**
 * One provider or model row. The Rust side flattens `SessionUsageTotals` into
 * this object, so the totals fields appear inline rather than nested.
 */
export type SessionUsageRow = SessionUsageTotals & {
  /** `claude` or `codex`. */
  provider: string;
  /** Empty string on provider rollup rows. */
  model: string;
  priced: boolean;
};

/** Usage aggregated from local Claude Code and Codex CLI session transcripts. */
export type SessionUsageStats = {
  totals: SessionUsageTotals;
  by_provider: SessionUsageRow[];
  by_model: SessionUsageRow[];
  scanned_file_count: number;
  /** True when the file cap was hit, so the totals are incomplete. */
  truncated: boolean;
};

/** Where a merged usage row's data came from; also the "source" grouping key. */
export type UsageRowSource = "matched" | "session_only" | "proxy_only";

/** Aggregated counts for one grouping, or for the whole window. */
export type UsageOverviewTotals = {
  request_count: number;
  input_tokens: number;
  output_tokens: number;
  cache_write_tokens: number;
  cache_read_tokens: number;
  /** USD micros (1 USD = 1_000_000). */
  cost_micros: number;
};

/** One merged request: a transcript entry, a proxied row, or both. */
export type UsageOverviewRow = {
  id: string;
  source: UsageRowSource;
  /** RFC 3339; null when a transcript entry carried no timestamp. */
  occurred_at?: string | null;
  provider: string;
  model: string;
  account_id?: string | null;
  account_name?: string | null;
  source_label?: string | null;
  path?: string | null;
  /** Only ever present on a row that has a proxy side. */
  status?: string | null;
  success: boolean;
  /** Proxy wall time and time-to-first-token; absent on transcript-only rows. */
  duration_ms?: number | null;
  ttft_ms?: number | null;
  input_tokens: number;
  output_tokens: number;
  cache_write_tokens: number;
  cache_read_tokens: number;
  cost_micros: number;
  /**
   * `upstream` when a real upstream price was used, `estimated` when the local
   * price table was, null when the model has no known rate.
   */
  price_source?: "upstream" | "estimated" | null;
  upstream_response_id?: string | null;
  metadata_json?: string | null;
};

/**
 * One group row. The Rust side flattens the totals into this object, so their
 * fields appear inline rather than nested.
 */
export type UsageOverviewGroupRow = UsageOverviewTotals & {
  key: string;
};

export type UsageOverviewGroups = {
  by_model: UsageOverviewGroupRow[];
  by_platform: UsageOverviewGroupRow[];
  by_account: UsageOverviewGroupRow[];
  by_source: UsageOverviewGroupRow[];
};

/** How wide one trend bucket is; picked by the Rust side from the window span. */
export type UsageBucketUnit = "hour" | "day" | "week" | "month";

/** One column of the trend chart: a time slice plus its own totals. */
export type UsageTrendBucket = UsageOverviewTotals & {
  /** Bucket start, RFC 3339 in the offset the bucketing used. */
  start: string;
  /** Short axis label — `14:00`, `09-03`, `2026-09`. */
  label: string;
  /** The full slice in words, for a tooltip heading. */
  title: string;
};

/** One stacked series of the trend chart. */
export type UsageTrendRow = {
  /** A group key, or `其他` on the folded tail row. */
  key: string;
  /**
   * Input + output tokens per bucket, positionally aligned to `buckets`. Cache
   * tokens are excluded on purpose — see the Rust doc comment.
   */
  tokens: number[];
};

/** The same four dimensions as {@link UsageOverviewGroups}, sliced over time. */
export type UsageTrendSeries = {
  unit: UsageBucketUnit;
  buckets: UsageTrendBucket[];
  by_model: UsageTrendRow[];
  by_platform: UsageTrendRow[];
  by_account: UsageTrendRow[];
  by_source: UsageTrendRow[];
  /** Rows counted in `totals` that carried no timestamp, so sit in no bucket. */
  undated_request_count: number;
};

/** Facts for the data-completeness note beneath the summary cards. */
export type UsageOverviewIntegrity = {
  scanned_file_count: number;
  /** True when the transcript file cap was hit, so the totals are a floor. */
  truncated: boolean;
  unpriced_request_count: number;
  estimated_price_request_count: number;
  /**
   * Proxy rows with no recoverable response id. These could not be merged, so a
   * request may be counted on both sides.
   */
  unmatchable_proxy_row_count: number;
};

/**
 * Local CLI transcript usage merged with proxied requests, deduplicated on the
 * upstream response id. `totals`, `groups` and `series` cover the whole window;
 * `rows` is one page.
 */
export type DirectModeTarget = {
  client_key: string;
  client_name: string;
  platform: string;
  restart_required: boolean;
};

export type OAuthCredentialDraft = Record<string, unknown>;
/** Alias used by the upstream plugin's OAuth panels. */
export type OAuthVendor = "codex" | "claude" | "gemini" | "grok";
export type StagedOAuthVendor = OAuthVendor;
export type StagedOAuthStatus = {
  session_id: string;
  vendor: StagedOAuthVendor;
  method: string;
  phase: "starting" | "waiting" | "succeeded" | "cancelled" | "expired" | "failed";
  authorization_url?: string | null;
  user_code?: string | null;
  expires_at?: string;
  credential_json?: OAuthCredentialDraft | null;
  error?: string | null;
};

export type TrafficReplayCursor = {
  created_at: string;
  id: string;
};

export type TrafficReplayEvent = {
  id: string;
  created_at: string;
  platform: string;
  client_key: string | null;
  account_id: string | null;
  account_name: string | null;
  success: number | null;
  attempt: number | null;
  duration_ms: number | null;
  requested_model: string | null;
  upstream_model: string | null;
  price_usd_micros: number | null;
  price_cny_micros: number | null;
  price_currency: string | null;
  price_source: string | null;
};

export type TrafficReplayPage = {
  events: TrafficReplayEvent[];
  next_cursor: TrafficReplayCursor | null;
  has_more: boolean;
};

export type ProviderHost = { hostname: string; include_subdomains: boolean };
export type PipelineTarget = {
  lane: "request" | "response" | "recovery";
  plugin_id: string;
  fields: string[];
};
export type ProviderScript = { file: "provider.js"; api_version: 1 };
export type ProviderRequestTemplate = {
  id: string;
  method: "GET" | "POST";
  origin: string;
  path: string;
  auth: "none" | "api_key";
  params: Record<string, string[]>;
  response_fields: string[];
};
export type ProviderTaskInput = { credential_id: string; feature_id: string; request_id: string };
export type UsageReading = {
  metric: "tokens" | "requests" | "cost" | "billing" | "quota";
  value: number; unit: string; scope: "account" | "key" | "workspace" | "plan";
  start: string; end: string;
};
export type ProviderTaskResult = {
  request_id: string;
  status: "completed" | "failed" | "cancelled" | "stale" | "unknown";
  error_code?: string | null;
  result?: { kind: "models"; value: FetchedRouteModel[] }
    | { kind: "balance"; value: RelayBalanceSnapshot }
    | { kind: "usage"; value: UsageReading }
    | { kind: "action"; value: { status: "completed" | "already_done" | "rejected" } };
};
export type ProviderConsent = {
  feature_id: string; kind: "balance" | "models" | "usage" | "action";
  granted: boolean; revision: string; origins: string[]; requests: ProviderRequestTemplate[];
  last?: (Pick<ProviderTaskResult, "status" | "error_code"> & { checked_at: string }) | null;
};
type ProviderCallback = { handler: string; requests: ProviderRequestTemplate[] };
export type ProviderFeature = {
  id: string;
  label?: string | null;
  help?: string;
  enabled_by_default: boolean;
} & (
  | ({ kind: "balance"; setting_choices?: Record<string, string[]>; drivers: string[]; recommended?: string | null } & (ProviderCallback | { handler?: never; requests?: never }))
  | ({ kind: "models" | "usage" | "action" } & ProviderCallback)
  | { kind: "pipeline"; targets: PipelineTarget[] }
);
export type ProviderDeclaration = {
  id: string;
  label: string;
  template_version: number;
  hosts: ProviderHost[];
  presets: string[];
  features: ProviderFeature[];
};
export type RegisteredProvider = ProviderDeclaration & {
  kind: "api";
  pack_id: string | null;
  available: boolean;
};
export type ProviderFeatureChange = {
  id: string;
  enabled: boolean;
  driver?: string;
  /** Built-in settings or opaque settings owned by the selected provider driver. */
  settings?: Record<string, unknown>;
};
export type ProviderDraftInput = {
  provider: string;
  base_url: string;
  selection: "auto" | "manual";
  template_version: number;
  credential_id?: string;
  changes: ProviderFeatureChange[];
};
export type ProviderPreview = {
  revision: string;
  base_revision: string;
  template_version: number;
  changes: Array<{ id: string; before: string | null; after: string }>;
  conflicts: string[];
};
export type ProviderDraft = ProviderDraftInput & Pick<ProviderPreview, "revision" | "base_revision"> & { pipeline_materialized?: boolean };
export type ProviderMatchInput = { base_url: string; manual?: string | null };
export type ProviderMatch = {
  revision: string;
  status: "manual" | "unique" | "ambiguous" | "none" | "unavailable" | "invalid";
  candidates: string[];
  selected: string | null;
  reason: string;
};
export type ProviderCatalog = {
  revision: string;
  providers: RegisteredProvider[];
  warnings: string[];
  stored_ids: string[];
};

export type PluginAccountUsage = {
  id: string;
  name: string;
  provider: string;
  revision: string;
  editable: boolean;
  enabled: string[];
  disabled: string[];
  bypassed: string[];
};

export type BuiltinAccountToggle = {
  id: string;
  plugin_id: string;
  revision: string;
  enabled: boolean;
};

export type PluginRegistryEntry = {
  id: string;
  name: string;
  version: string;
  description: string;
  repository: string;
  tags: string[];
  downloads: number | null;
  downloads_7d: number | null;
};

export type PluginRegistryIndex = {
  schema_version: number;
  generated_at: string;
  plugins: PluginRegistryEntry[];
};

export type PluginPackSummary = {
  schema_version?: number;
  id: string;
  name: string;
  version: string;
  enabled: boolean;
  preset_count: number;
  description?: string;
  author?: string;
  license?: string;
  source?: string;
  warnings?: string[];
  has_middleware?: boolean;
  middleware_descriptor?: BuiltinPluginDescriptor | null;
};

export type PluginPresetDetail = {
  id: string;
  platform: string;
  label: string;
  provider: string;
  default_name: string;
  base_url: string;
  interface_format: string;
  model_mappings: Array<{ from: string; to: string }>;
};

export type PluginPreset = PluginPresetDetail & { plugin_id: string };

export type PluginSummary = PluginPackSummary;
export type PluginDetail = {
  manifest: Record<string, unknown> & {
    name?: string;
    author?: string;
    license?: string;
    contributes?: {
      provider_script?: ProviderScript;
      providers?: ProviderDeclaration[];
      provider_presets?: PluginPresetDetail[];
      middleware?: unknown;
    } | null;
  };
  summary?: PluginPackSummary;
  advisory_hash_mismatch?: boolean;
  enabled?: boolean;
  source?: string;
  path?: string;
};

export type PluginConfigField = {
  key: string;
  label: string;
  kind: string;
  default?: unknown;
  min?: number;
  max?: number;
};
export type BuiltinPluginDescriptor = {
  id: string;
  name: string;
  description: string;
  lane: "request" | "response" | "recovery" | "both";
  kind: "transform" | "schedule";
  config_fields: PluginConfigField[];
  stage?: string;
  defaults?: Record<string, unknown>;
  legacy_rules?: unknown[];
  limitations?: string;
  api_version?: number;
  hooks?: string[];
  stages?: string[];
  capabilities?: string[];
  policy_domain?: string;
  rule_editor?: "" | "retry" | "stream" | "health";
  class_limits_editor?: boolean;
};

export type PipelineMode = "process" | "passthrough";
export type PluginInstance = {
  id: string;
  enabled: boolean;
  config: Record<string, unknown>;
};
export type PipelineDirection = {
  mode: PipelineMode;
  chain: PluginInstance[];
};
/** Alias used by the upstream plugin's pipeline editor. */
export type DirectionConfig = PipelineDirection;
export type PipelineConfig = {
  version: number;
  catalog_revision?: number;
  request: PipelineDirection;
  response: PipelineDirection;
  recovery?: PipelineDirection;
};

export type PrivacyMaskAuditRow = {
  occurred_at: string;
  platform: string;
  rule_kind: string;
  placeholder: string;
  direction: string;
  char_length: number;
  prefix: string;
};

export type PiiDownloadState =
  | "idle"
  | { downloading: { bytes: number; total: number } }
  | { failed: string }
  | "ready";

export type PiiModelStatusView = {
  supported: boolean;
  file_state: "missing" | "partial" | "ready";
  downloaded_bytes: number;
  total_bytes: number;
  model_size: number;
  ort_size: number;
  device: string;
  last_error: string | null;
  installed: boolean;
  runtime_available: boolean;
  runtime_state: "stopped" | "loading" | "ready" | "degraded";
  load_ms: number;
  download: PiiDownloadState;
  message: string;
};
/** Flat progress shape used by the upstream plugin's PII settings panel. */
export type PiiDownloadProgress = {
  state: "idle" | "downloading" | "verifying" | "extracting" | "ready" | "failed" | "cancelled";
  artifact: string;
  completed: number;
  total: number;
  percent: number;
  error?: string | null;
};

export type SubscriptionVendor = "claude" | "copilot" | "gemini" | "grok";

export type QuotaOverviewRow = {
  id: string;
  display_name: string;
  provider: string;
  subscription_type?: string | null;
  primary_remain?: number | null;
  weekly_remain?: number | null;
  reset_primary?: string | null;
  reset_weekly?: string | null;
  quota_limit?: number | null;
  quota_used?: number | null;
  quota_updated_at?: string | null;
};

export type QuotaReminder = {
  credential_id: string;
  display_name: string;
  window: string;
  reset_at: string;
  minutes_left: number;
  remaining: number;
  message: string;
};

export type QuotaOverview = {
  rows: QuotaOverviewRow[];
  reminders: QuotaReminder[];
  official_account_count: number;
  with_quota_count: number;
};

/** Window-wide speed percentiles. TPS is tokens/s × 1000 (integer-safe). */
export type UsageOverviewSpeed = {
  ttft_sample_count: number;
  ttft_p50_ms: number | null;
  ttft_p95_ms: number | null;
  tps_sample_count: number;
  tps_p50_milli: number | null;
  tps_p95_milli: number | null;
};

/** Bounded CSV export. `content` is UTF-8 with a BOM for Excel. */
export type UsageCsv = {
  content: string;
  row_count: number;
  truncated: boolean;
};

/** Stable credential id, name-prefixed fallback, or __unassigned__. */
export type UsageAccountOption = {
  key: string;
  label: string;
  request_count: number;
};

export type UsageOverview = {
  totals: UsageOverviewTotals;
  /** Older cached responses may omit this; the UI treats it as no samples. */
  speed?: UsageOverviewSpeed;
  rows: UsageOverviewRow[];
  groups: UsageOverviewGroups;
  /** Options computed before filtering by account, across the full window. */
  account_options?: UsageAccountOption[];
  series: UsageTrendSeries;
  row_count: number;
  page: number;
  page_size: number;
  integrity: UsageOverviewIntegrity;
};

export type RouteProxyLiveLogEntry = {
  id: string;
  trace_id?: string | null;
  platform: string;
  client_key?: string | null;
  credential_id: string;
  credential_name: string;
  attempt: number;
  path: string;
  target_url?: string | null;
  upstream_headers?: string | null;
  requested_model?: string | null;
  upstream_model?: string | null;
  status?: number | null;
  success: boolean;
  error_message?: string | null;
  duration_ms: number;
  bridge?: string | null;
  client_request?: string | null;
  upstream_request?: string | null;
  upstream_response?: string | null;
  final_response?: string | null;
  /** 上游流里携带思考文本的帧数，仅在代理从头到尾看完这条流时才有值。
   *
   *  `undefined` / `null` 表示**没人数过**（缓冲应答，或这条记录早于该字段），
   *  不能当成 0。`0` 才是结论：上游被完整观察了，全程没有思考——这是关于上游
   *  的事实，不是日志的缺口。
   *
   *  之所以单独计数而不是从 `upstream_response` 里读：那段字符串有 64KB 上限、
   *  会被回显剔除、还会被头尾截断，思考增量完全可能真实发生却不在里面。 */
  upstream_reasoning_deltas?: number | null;
  notes?: string[] | null;
  truncated: boolean;
  /** 命中单阶段 64KB 上限的阶段名，取值 client_request / upstream_request /
   *  upstream_response / final_response。`truncated` 是四者的或，无法区分是哪
   *  个阶段被截；判断「某阶段没有 X」时必须看这里。不在列表里只说明没有为省预算
   *  丢内容，不等于逐字节原样（回显字段可能已被摘要化）。旧数据可能缺失。 */
  truncated_stages?: string[] | null;
  created_at: string;
};

export type ActiveProxyAttempt = {
  requested_model?: string | null;
  upstream_model?: string | null;
  request_id: string;
  attempt_id: string;
  platform: string;
  client_key: string;
  credential_id: string;
  credential_name: string;
  started_at: string;
};

export type ActiveProxyAttemptSnapshot = {
  epoch: string;
  sequence: number;
  active: ActiveProxyAttempt[];
};

export type ActiveProxyAttemptEvent = {
  epoch: string;
  sequence: number;
  action: "started" | "finished";
  attempt: ActiveProxyAttempt;
  charge?: RecordedCharge | null;
};

export type RouteProxyAccountBalance = {
  account_level?: boolean;
  remaining: number | null;
  unit: string;
  unlimited: boolean;
};

export type RecordedCharge = {
  amount_micros: number;
  currency: "usd" | "cny";
};

export type RouteProxyAccountSummary = {
  balance?: RouteProxyAccountBalance | null;
  id: string;
  platform: string;
  display_name: string;
  route_priority: number;
  kind: string;
  status: string;
  max_concurrency: number;
  active_request_count: number;
  active_models?: Array<{ model: string | null; count: number }>;
};

export type RoutePoolRouteRequest = {
  platform: string;
  token_count?: number | null;
  cost_micros?: number | null;
  metadata_json?: string | null;
};

export type RoutePoolRouteOutcome = {
  platform: string;
  selected_account_id: string;
  selected_account_name: string;
  stats: RoutePoolStats;
};

export type RoutePoolModelTestRequest = {
  platform: string;
  account_id?: string | null;
  model?: string | null;
  interface_format?: InterfaceFormat | null;
  test_tool_call?: boolean;
};

export type RoutePoolModelTestOutcome = {
  platform: string;
  selected_account_id: string;
  selected_account_name: string;
  via_route_proxy?: boolean;
  route_proxy_entry_url?: string | null;
  route_proxy_entry_path?: string | null;
  route_proxy_trace_id?: string | null;
  interface_format: string;
  request_path: string;
  base_url?: string | null;
  target_url?: string | null;
  request_body_json: string;
  response_status?: number | null;
  response_body: string;
  response_text?: string | null;
  error_message?: string | null;
  success: boolean;
  duration_ms: number;
  stats: RoutePoolStats;
};

export type ModelPriceConfig = {
  display_name: string;
  input_per_mtok: number;
  output_per_mtok: number;
  cache_read_per_mtok?: number | null;
  cache_write_per_mtok?: number | null;
};

export type RouteProxyStatus = {
  running: boolean;
  /** True when compute-pool model routes are accepted. */
  route_access_enabled?: boolean;
  /** True when Web pages and model APIs share the same listener. */
  shared_listener?: boolean;
  bind_host: string;
  port?: number | null;
  /** Shared Web endpoint, or the HTTP endpoint in legacy independent mode. */
  base_url?: string | null;
  https_port?: number | null;
  /** HTTPS endpoint; uses the same port for a TLS-enabled shared listener. */
  https_base_url?: string | null;
  /** Why HTTPS is absent. HTTP keeps serving when this is set. */
  https_error?: string | null;
};

export type RouteProxyTrustStatus =
  | "systemTrusted"
  | "nssTrusted"
  | "partiallyTrusted"
  | "untrusted"
  | "unknown";

export type RouteProxyHttpsStatus = {
  enabled: boolean;
  certReady: boolean;
  trustStatus: RouteProxyTrustStatus;
  trustAdapter?: string | null;
  rootFingerprint?: string | null;
  expiresAt?: string | null;
  certificateDir: string;
  rootCertificatePath?: string | null;
  proxyBaseUrl?: string | null;
  message?: string | null;
  manualInstructions: string[];
};

export type WebServiceConfig = {
  host: string;
  port: number;
  token?: string | null;
  routeAccessEnabled: boolean;
  /** Internal one-time marker for resetting legacy Web-only ports. */
  sharedPortMigrated?: boolean;
  tlsEnabled?: boolean;
  tlsCertPath?: string | null;
  tlsKeyPath?: string | null;
};

export type WebServerStatus = {
  running: boolean;
  host: string;
  port?: number | null;
  baseUrl?: string | null;
};

export type TailscaleFunnelPrerequisite =
  | "install"
  | "startDaemon"
  | "connect"
  | "login"
  | "approveDevice"
  | "configureDns"
  | "startWebService";

export type TailscaleFunnelStatus = {
  state: string;
  installed: boolean;
  enabled: boolean;
  desiredEnabled: boolean;
  owned: boolean;
  url?: string | null;
  authUrl?: string | null;
  error?: string | null;
  prerequisite?: TailscaleFunnelPrerequisite | null;
};

export type MobilePairingPayload = {
  v: 1;
  publicUrl?: string | null;
  privateUrl?: string | null;
  pairingCode: string;
  expiresAt: number;
};

export type MobilePairingRedeemResponse = {
  token: string;
  expiresAt: number;
};

export type ConfigWriteOutcome = {
  operation_id: string;
  snapshot_id?: string | null;
  target_app_id?: string | null;
  target_key: string;
  platform: string;
  path: string;
  status: string;
  before_hash?: string | null;
  after_hash?: string | null;
  error_code?: string | null;
};

export type RouteProxyHttpsOperationOutcome = {
  https: RouteProxyHttpsStatus;
  routeProxy: RouteProxyStatus;
  configWrites: ConfigWriteOutcome[];
};

export type ImportJob = {
  id: string;
  source_type: string;
  source_label: string;
  batch_id?: string | null;
  strategy: string;
  status: string;
  success_count: number;
  failure_count: number;
  conflict_count: number;
  summary_json: string;
  created_at: string;
  completed_at?: string | null;
};

export type TargetApp = {
  id: string;
  key: string;
  platform?: string | null;
  display_name: string;
  enabled: number;
  sort_order: number;
  created_at: string;
  updated_at: string;
};

export type RouteCredentialActivityEvent = {
  platform: string;
  credential_id: string;
  active_request_count: number;
  max_concurrency: number;
};

export type ConfigSnapshotSummary = {
  id: string;
  target_app_id?: string | null;
  platform?: string | null;
  operation: string;
  operation_group_id?: string | null;
  source_snapshot_id?: string | null;
  path: string;
  before_hash?: string | null;
  after_hash?: string | null;
  original_file_existed: number;
  status: string;
  error_code?: string | null;
  created_at: string;
  updated_at: string;
};

export type TargetConfigStatus = {
  target: TargetApp;
  support_level?: string | null;
  adapter_available: boolean;
  config_path?: string | null;
  file_status: string;
  last_write_status?: string | null;
  last_error_code?: string | null;
  last_written_at?: string | null;
  snapshot_count: number;
  latest_snapshot?: ConfigSnapshotSummary | null;
};

/** One client the platform can write config for, plus that file's current state. */
export type ConfigWriteClientStatus = {
  client_key: string;
  display_name: string;
  native: boolean;
  restart_required: boolean;
  target_key: string;
  platform: string;
  config_path?: string | null;
  file_status: string;
  error_code?: string | null;
};

/** One Claude `/model` slot as the next config write would render it. */
export type ClaudeSlotPlanSlot = {
  /** The pool alias a client requests (e.g. `claude-sonnet-alias`). */
  alias: string;
  /** The `ANTHROPIC_DEFAULT_*_MODEL` env key this slot lands in. */
  model_env_key: string;
  /** Alias plus the `[1M]` suffix when every pool account supports it; null clears the keys. */
  model: string | null;
  /** Display name shown in Claude Code's `/model` menu, when the pool agrees. */
  display_name: string | null;
};

/** One Claude role mapping an individual pool account has configured. */
export type ClaudeAccountSlotMapping = {
  alias: string;
  model: string;
  label: string | null;
  supports_1m: boolean;
};

/** A pool account and its configured Claude role mappings. */
export type ClaudeSlotAccount = {
  id: string;
  display_name: string;
  /** Prefixes the proxy accepts for `<prefix>/<alias>` ids of this account. */
  model_prefixes: string[];
  /** This account's actual upstream ids from saved mappings and fetched models. */
  upstream_models?: string[];
  mappings: ClaudeAccountSlotMapping[];
};

/** Aggregate-mode view: one role and the accounts/models it maps to. */
export type ClaudeAggregateRow = {
  alias: string;
  label: string;
  accounts: ClaudeSlotAccount[];
  consensus_model: string | null;
  consensus_display_name: string | null;
};

/** Read-only preview of the Claude slot plan, resolved by the write path itself. */
export type ClaudeSlotPlan = {
  slots: ClaudeSlotPlanSlot[];
  subagent_model: string | null;
  fallback_model: string | null;
  /** `precise`（路由模式）或 `aggregate`（聚合模式）；决定可选模型 id 的形态。 */
  model_mode: string;
  /** 当前模式下代理接受的模型别名；路由模式带 `<账号>/` 前缀。 */
  available_models: string[];
  /** 池内账号及其已配置的 Claude 角色映射（精确模式预填 / 聚合查看用）。 */
  accounts: ClaudeSlotAccount[];
  /** 聚合模式：每个角色聚合到哪些账号的哪些模型。 */
  aggregate_rows: ClaudeAggregateRow[];
};

export type AppSettings = {
  privacy_masking_enabled?: boolean;
  privacy_mask_rules_json?: string | null;
  long_conversation_enabled?: boolean;
  long_conversation_compact_window?: number;
  /** Route pipeline config; absent on older settings files. */
  pipeline?: PipelineConfig | null;
  /** PII masking switches used by the upstream plugin's PII settings panel. */
  pii_model_enabled?: boolean;
  pii_model_threshold_percent?: number;
  pii_model_mirror_base_url?: string | null;
  language: string;
  theme: string;
  copy_import_sources: boolean;
  logging_enabled: boolean;
  secret_storage: string;
  data_dir: string;
  ccswitch_deeplink_compat_enabled: boolean;
  /**
   * Close-button behavior: hide to the tray (true) or quit the app (false).
   * On macOS the Dock icon follows the main window while this is enabled.
   */
  close_to_tray: boolean;
  image_generation_enabled: boolean;
  /**
   * Pool-wide Claude Code client behavior switches as a JSON object string.
   * Claude Code reads these from its own settings file, which the whole pool
   * shares, so unlike model mappings they cannot be per-account.
   */
  claude_client_config_json?: string | null;
  /**
   * Per-model-mode Claude Code `/model` slot overrides, as
   * `{"aggregate":{...},"precise":{...}}`. Routing mode pins
   * `<account>/<alias>` while aggregate mode exposes the bare `<alias>`, so the
   * two branches must never share a saved choice.
   */
  claude_slot_overrides_json?: string | null;
  /**
   * Which clients each platform writes config for, as
   * `{"codex":["codex","zcode"]}`. Recorded per platform because the dialog
   * always opens in one platform's context. Absent or empty means the
   * platform's native CLI only.
   */
  config_write_clients_json?: string | null;
  deepseek_harness_config_path?: string | null;
  notification_config_json?: string | null;
  /**
   * Whether outbound requests from the app process go through the configured
   * HTTP proxy. Off leaves externally-set proxy env vars untouched.
   */
  proxy_enabled: boolean;
  /**
   * Proxy endpoint applied to the process environment while enabled,
   * e.g. `http://127.0.0.1:7890`.
   */
  proxy_url?: string | null;
  /** Model proxy request body limit in MiB. Defaults to 128; 0 disables the limit. */
  route_proxy_request_body_limit_mib?: number;
  /**
   * Write the Codex provider so the client keeps authenticating with its own
   * ChatGPT login instead of the local proxy key, keeping login-gated features
   * (web search, remote compaction) working behind the gateway. Off by default:
   * it only works when a login exists, and it removes the bearer token from the
   * provider entry.
   */
  codex_keep_login_state?: boolean;
  /** Opt into the beta update channel (release candidates included). */
  beta_updates_enabled?: boolean;
};

export type AppSettingsView = AppSettings & {
  ccswitch_deeplink_compat_supported?: boolean;
};


/**
 * Whether `codex_keep_login_state` can work on this machine.
 *
 * The write path refuses to produce a provider that cannot authenticate, so the
 * settings card checks first instead of letting the user find out on a failed
 * write.
 */
export type CodexLoginState = {
  usable: boolean;
  /** `chatgpt` | `missing` | `unreadable` | `not_chatgpt` */
  state: string;
  /** The `auth_mode` Codex recorded, when the file was readable. */
  auth_mode?: string | null;
};

export type SessionMeta = {
  providerId: string;
  sessionId: string;
  title?: string | null;
  projectDir?: string | null;
  createdAt?: number | null;
  lastActiveAt?: number | null;
  sourcePath: string;
  resumeCommand?: string | null;
};

export type SessionMessage = {
  role: string;
  content: string;
  ts?: number | null;
};

export type TerminalLaunchKind = "shell" | "agent" | "resume";

export type TerminalStatus = "running" | "exited" | "error";

export type CreateTerminalSessionInput = {
  kind: TerminalLaunchKind;
  platform?: string | null;
  command?: string | null;
  title?: string | null;
  cwd: string;
  cols?: number | null;
  rows?: number | null;
  model?: string | null;
  reasoningEffort?: string | null;
};

export type TerminalSession = {
  id: string;
  title: string;
  platform?: string | null;
  cwd: string;
  command: string;
  status: TerminalStatus;
  createdAt: number;
};

export type AgentReasoningLevel = {
  effort: string;
  description: string;
};

export type AgentLaunchModel = {
  id: string;
  reasoningLevels: AgentReasoningLevel[];
  defaultReasoningLevel?: string | null;
};

export type AgentLaunchOption = {
  platform: string;
  displayName: string;
  program: string;
  installed: boolean;
  npmPackage: string;
  installCommand: string;
  supportsModelSelection: boolean;
  supportsReasoning: boolean;
  models: AgentLaunchModel[];
};

export type TerminalOutputEvent = {
  sessionId: string;
  data: string;
};

export type TerminalExitEvent = {
  sessionId: string;
  exitCode?: number | null;
};

export type TerminalErrorEvent = {
  sessionId: string;
  message: string;
};

export type McpAppType =
  | "claude_code"
  | "codex"
  | "gemini"
  | "grok"
  | "open_claw"
  | "open_code"
  | "hermes"
  | "cline"
  | "cursor"
  | "kimi_code"
  | "code_buddy";

export type McpSpec = Record<string, unknown>;

export type LocalMcpServer = {
  id: string;
  spec: McpSpec;
  apps: McpAppType[];
};

export type McpMarketplaceProvider = {
  id: string;
  name: string;
  description: string;
};

export type McpMarketplaceItem = {
  provider_id: string;
  server_id: string;
  name: string;
  description: string;
  homepage?: string | null;
  remote: boolean;
  verified: boolean;
  icon_url?: string | null;
  latest_version?: string | null;
  protocols: string[];
  owner?: string | null;
  namespace?: string | null;
  downloads?: number | null;
  score?: number | null;
  is_deployed?: boolean | null;
};

export type McpMarketplaceInstallParameter = {
  key: string;
  label: string;
  description?: string | null;
  required: boolean;
  secret: boolean;
  kind: string;
  default_value?: unknown;
  placeholder?: string | null;
  enum_values: string[];
  location?: string | null;
};

export type McpMarketplaceInstallOption = {
  id: string;
  protocol: string;
  label: string;
  description?: string | null;
  spec: McpSpec;
  parameters: McpMarketplaceInstallParameter[];
};

export type McpMarketplaceServerDetail = McpMarketplaceItem & {
  default_option_id?: string | null;
  install_options: McpMarketplaceInstallOption[];
  spec: McpSpec;
};

export type SkillAgentType = McpAppType;
export type SkillScope = "global" | "project";
export type SkillLayout = "markdown_file" | "skill_directory";
export type SkillSource = "builtin" | "codex" | "agents" | "project" | "unknown";

export type SkillLocation = {
  scope: SkillScope;
  path: string;
  exists: boolean;
};

export type SkillItem = {
  id: string;
  name: string;
  scope: SkillScope;
  layout: SkillLayout;
  path: string;
  description?: string | null;
  read_only: boolean;
  package_id?: string | null;
  package_name?: string | null;
  category?: string | null;
  tags?: string[];
  language?: string | null;
  source?: SkillSource;
  version?: string | null;
  installed_at?: string | null;
  target_clients?: SkillAgentType[];
};

export type SkillsListResult = {
  supported: boolean;
  message?: string | null;
  locations: SkillLocation[];
  skills: SkillItem[];
};

export type SkillContent = {
  skill: SkillItem;
  content: string;
};

export type SkillAgentInfo = {
  agent_type: SkillAgentType;
  display_name: string;
  skills_capable: boolean;
};

export type SkillPackage = {
  id: string;
  name: string;
  description?: string | null;
  source: SkillSource;
  version?: string | null;
  manifest_path?: string | null;
  skill_ids: string[];
  skill_count: number;
  installed_skill_ids: string[];
  installed_count: number;
  installed_at?: string | null;
  read_only: boolean;
  target_clients: SkillAgentType[];
};

export type SkillPackageMember = {
  id: string;
  name: string;
  description?: string | null;
  category?: string | null;
  tags: string[];
  language?: string | null;
  installed: boolean;
  skill?: SkillItem | null;
};

export type SkillScanWarning = {
  code: string;
  path: string;
  message: string;
};

export type SkillsPackageListResult = {
  packages: SkillPackage[];
  skills: SkillItem[];
  warnings: SkillScanWarning[];
};

export type SkillPackageInstallResult = {
  package_id: string;
  installed_skill_ids: string[];
  skipped_skill_ids: string[];
};

export type SkillPackageUninstallResult = {
  package_id: string;
  removed_skill_ids: string[];
  skipped_skill_ids: string[];
};

export type SkillPackageDetail = {
  package: SkillPackage;
  skills: SkillItem[];
  members: SkillPackageMember[];
};

export type CodexOAuthMethod = "browser" | "device_code";
export type CodexOAuthPhase =
  | "starting"
  | "waiting"
  | "importing"
  | "succeeded"
  | "cancelled"
  | "failed"
  | "expired";
export interface ImportedCodexAccount {
  id: string;
  display_name: string;
  email: string | null;
}
export interface CodexOAuthStatus {
  session_id: string;
  method: CodexOAuthMethod;
  status: CodexOAuthPhase;
  authorization_url: string | null;
  user_code: string | null;
  expires_at: string;
  account: ImportedCodexAccount | null;
  error: ApiError | null;
}

/** 原生客户端直连的配置状态；不携带登录凭据或备份内容。 */
export type DirectModeStatus = {
  client_key: string;
  credential_id: string;
  platform: string;
  credential_kind: string;
  status: "active" | "changed" | "unavailable";
  updated_at: string;
  restart_required: boolean;
};
