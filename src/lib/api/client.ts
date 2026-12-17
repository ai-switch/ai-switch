import { Update } from "@tauri-apps/plugin-updater";
import { getTransport } from "../transport";
import type {
  AccountStatus,
  ActiveProxyAttemptSnapshot,
  AgentLaunchOption,
  AppSettings,
  AppSettingsView,
  Batch,
  BatchGroup,
  ConfigSnapshotSummary,
  CodexOAuthMethod,
  CodexOAuthStatus,
  CodexLoginState,
  ConfigWriteClientStatus,
  ConfigWriteOutcome,
  ClaudeSlotPlan,
  DirectModeStatus,
  DirectModeTarget,
  CopyRouteCredentialInput,
  CreateRoutePoolGroupInput,
  DeleteClaudeBackupGroupInput,
  DeleteRoutePoolGroupInput,
  DiskSpaceStatus,
  ExternalClientImportOutcome,
  ExternalClientImportPreview,
  FetchedRouteModel,
  ImportExternalClientAccountsInput,
  ImportJob,
  CreateApiRouteCredentialInput,
  CreateTerminalSessionInput,
  NewOfficialAccount,
  OfficialAccount,
  PlatformCapability,
  RouteProxyAccountSummary,
  ExportRouteCredentialsInput,
  RouteCredentialExportResult,
  ImportRouteCredentialsInput,
  PreviewExternalClientImportInput,
  PreviewRouteCredentialImportInput,
  RouteCredentialImportOutcome,
  RouteCredentialImportPreview,
  RouteCredential,
  RouteCredentialModelStatus,
  RouteCredentialPage,
  RouteCredentialPageRequest,
  ReorderRouteCredentialInput,
  RouteCredentialImportResult,
  QuotaRefreshOutcome,
  QuotaOverview,
  PiiModelStatusView,
  PrivacyMaskAuditRow,
  PluginPackSummary,
  PluginPreset,
  ProviderConsent, ProviderTaskInput, ProviderTaskResult, ProviderMatch, ProviderMatchInput,
  ProviderDraft, ProviderDraftInput, ProviderPreview, ProviderCatalog,
  PluginDetail,
  PluginAccountUsage,
  BuiltinAccountToggle,
  PluginRegistryIndex,
  TrafficReplayCursor,
  TrafficReplayPage,
  StagedOAuthStatus,
  StagedOAuthVendor,
  BuiltinPluginDescriptor,
  SubscriptionVendor,
  ImportedCodexAccount,
  RecoveryRule,
  RelayBalanceRefreshOutcome,
  RouteModelsFetchRequest,
  RoutePoolModelTestOutcome,
  RoutePoolModelTestRequest,
  RoutePoolModelMode,
  RoutePoolRouteOutcome,
  RoutePoolRouteRequest,
  RoutePoolState,
  SetRoutePoolBaselineModelsInput,
  SetRoutePoolGroupMembersInput,
  UpdateRoutePoolGroupInput,
  RouteProxyLiveLogEntry,
  RouteProxyHttpsOperationOutcome,
  RouteProxyHttpsStatus,
  RouteProxyStatus,
  SaveRouteCredentialExportResult,
  SaveRouteProxyDiagnosticsResult,
  SessionMessage,
  SessionMeta,
  SessionUsageStats,
  TargetApp,
  TargetConfigStatus,
  TerminalSession,
  UsageOverview,
  UsageCsv,
  UsageHistoryStorage,
  ResponseBodyCleanup,
  TailscaleFunnelStatus,
  WebServerStatus,
  WebServiceConfig,
  UpdateOfficialAccount,
  UpdateRouteCredentialInput,
  LocalMcpServer,
  MobilePairingPayload,
  ModelPriceConfig,
  McpAppType,
  McpMarketplaceItem,
  McpMarketplaceProvider,
  McpMarketplaceServerDetail,
  McpSpec,
  SkillAgentInfo,
  SkillAgentType,
  SkillContent,
  SkillItem,
  SkillLayout,
  SkillPackageDetail,
  SkillPackageInstallResult,
  SkillPackageUninstallResult,
  SkillScope,
  SkillsListResult,
  SkillsPackageListResult,
} from "./types";

function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return getTransport().call<T>(command, args);
}

export function listBatchGroups(search?: string): Promise<BatchGroup[]> {
  return invoke("list_batch_groups", { search: search || null });
}

export function createBatch(input: {
  name: string;
  source: string;
  notes?: string | null;
}): Promise<Batch> {
  return invoke("create_batch", { input });
}

export function createOfficialAccount(request: {
  account: NewOfficialAccount;
  batch_id?: string | null;
}): Promise<OfficialAccount> {
  return invoke("create_official_account", { request });
}

export function getOfficialAccount(id: string): Promise<OfficialAccount> {
  return invoke("get_official_account", { id });
}

export function updateOfficialAccount(input: {
  id: string;
  account: UpdateOfficialAccount;
}): Promise<OfficialAccount> {
  return invoke("update_official_account", { input });
}

export function importExampleJson(request: {
  batch_name: string;
  source_label: string;
  strategy: string;
  json: string;
}): Promise<ImportJob> {
  return invoke("import_example_json", { request });
}

export function listTargetApps(): Promise<TargetApp[]> {
  return invoke("list_target_apps");
}

export function listTargetConfigStatuses(): Promise<TargetConfigStatus[]> {
  return invoke("list_target_config_statuses");
}

export function listConfigSnapshots(
  targetAppId?: string | null,
  limit?: number | null,
): Promise<ConfigSnapshotSummary[]> {
  return invoke("list_config_snapshots", {
    targetAppId: targetAppId ?? null,
    limit: limit ?? null,
  });
}

export function rollbackConfigSnapshot(id: string): Promise<ConfigWriteOutcome> {
  return invoke("rollback_config_snapshot", { id });
}

export function listPlatformCapabilities(): Promise<PlatformCapability[]> {
  return invoke("list_platform_capabilities");
}

export function getDiskSpaceStatus(): Promise<DiskSpaceStatus> {
  return invoke("get_disk_space_status");
}

export function getRoutePool(
  platform: string,
  groupId?: string | null,
  since?: string | null,
  requestPage?: number | null,
  requestPageSize?: number | null,
): Promise<RoutePoolState> {
  return invoke("get_route_pool", {
    platform,
    group_id: groupId ?? null,
    since: since ?? null,
    request_page: requestPage ?? null,
    request_page_size: requestPageSize ?? null,
  });
}

export function createRoutePoolGroup(
  input: CreateRoutePoolGroupInput,
): Promise<RoutePoolState> {
  return invoke("create_route_pool_group", { input });
}

export function updateRoutePoolGroup(
  input: UpdateRoutePoolGroupInput,
): Promise<RoutePoolState> {
  return invoke("update_route_pool_group", { input });
}

export function deleteRoutePoolGroup(
  input: DeleteRoutePoolGroupInput,
): Promise<RoutePoolState> {
  return invoke("delete_route_pool_group", { input });
}

export function deleteClaudeBackupGroup(
  input: DeleteClaudeBackupGroupInput,
): Promise<RoutePoolState> {
  return invoke("delete_claude_backup_group", { input });
}

export function setRoutePoolGroupMembers(
  input: SetRoutePoolGroupMembersInput,
): Promise<RoutePoolState> {
  return invoke("set_route_pool_group_members", { input });
}

export function moveRoutePoolGroupMembers(input: SetRoutePoolGroupMembersInput): Promise<RoutePoolState> {
  return invoke("move_route_pool_group_members", { input });
}

export function setRoutePoolMembers(input: {
  platform: string;
  account_ids: string[];
}): Promise<RoutePoolState> {
  return invoke("set_route_pool_members", { input });
}

/**
 * Switch the platform's model catalog mode. Takes effect immediately for the
 * pool's own `/v1/models`; client config files carry the new ids only after the
 * next config write.
 */
export function setRoutePoolBaselineModels(
  input: SetRoutePoolBaselineModelsInput,
): Promise<RoutePoolState> {
  return invoke("set_route_pool_baseline_models", { input });
}
export function setRoutePoolModelMode(input: {
  platform: string;
  mode: RoutePoolModelMode;
}): Promise<RoutePoolState> {
  return invoke("set_route_pool_model_mode", { input });
}

/**
 * Aggregate usage from local Claude Code / Codex CLI session transcripts.
 *
 * `since` is an RFC 3339 timestamp; pass null for the full history.
 */
export function getSessionUsageStats(since?: string | null): Promise<SessionUsageStats> {
  return invoke("get_session_usage_stats", { since: since ?? null });
}

/** Reload `~/.ai-switch/model-prices.json`, returning the entry count. */
export function getModelPriceConfigs(): Promise<Record<string, ModelPriceConfig>> {
  return invoke("get_model_price_configs");
}

export function saveModelPriceConfigs(configs: Record<string, ModelPriceConfig>): Promise<number> {
  return invoke("save_model_price_configs", { configs });
}

export function reloadModelPriceOverrides(): Promise<number> {
  return invoke("reload_model_price_overrides");
}

export function configureGeminiClient(baseUrl: string, apiKey: string): Promise<void> {
  return invoke("configure_gemini_client", { base_url: baseUrl, api_key: apiKey });
}

export function startSubscriptionOAuth(input: {
  vendor: StagedOAuthVendor;
  method: string;
  batch_name?: string | null;
}): Promise<StagedOAuthStatus> {
  return invoke("start_subscription_oauth", { input });
}

export function getSubscriptionOAuthStatus(sessionId: string): Promise<StagedOAuthStatus> {
  return invoke("get_subscription_oauth_status", { session_id: sessionId });
}

export function cancelSubscriptionOAuth(sessionId: string): Promise<StagedOAuthStatus> {
  return invoke("cancel_subscription_oauth", { session_id: sessionId });
}

export function getTrafficReplayEvents(
  since: string,
  until: string,
  cursor: TrafficReplayCursor | null,
  limit = 100,
): Promise<TrafficReplayPage> {
  return invoke("get_traffic_replay_events", { since, until, cursor, limit });
}

export function listPluginPacks(): Promise<PluginPackSummary[]> {
  return invoke("list_plugin_packs");
}

export function getPluginPackDetail(id: string): Promise<PluginDetail> {
  return invoke("get_plugin_pack_detail", { id });
}

export function installPluginPackFolder(folder: string): Promise<PluginPackSummary> {
  return invoke("install_plugin_pack_folder", { folder });
}

export function installPluginPackUrl(url: string, advisoryHash?: string | null): Promise<PluginPackSummary> {
  return invoke("install_plugin_pack_url", { url, advisoryHash: advisoryHash ?? null });
}

export function uninstallPluginPack(id: string): Promise<void> {
  return invoke("uninstall_plugin_pack", { id });
}

export function setPluginPackEnabled(id: string, enabled: boolean): Promise<void> {
  return invoke("set_plugin_pack_enabled", { id, enabled });
}

/** Read-only enumeration of the actual pool catalog, independent of listener state. */
export function listRouteProxyModels(platform: string): Promise<Array<{ id: string }>> {
  return invoke("list_route_proxy_models", { platform });
}

// Aliases matching the upstream plugin's naming, used by the ported PluginsSettings UI.
export const pluginPackList = listPluginPacks;
export const pluginPackGetDetail = getPluginPackDetail;
export const pluginPackInstallFolder = installPluginPackFolder;
export const pluginPackInstallUrl = installPluginPackUrl;
export const pluginPackSetEnabled = setPluginPackEnabled;
export const pluginPackUninstall = uninstallPluginPack;

export function listEnabledPluginPresets(): Promise<PluginPreset[]> {
  return invoke("list_enabled_plugin_presets");
}

export function listBuiltinPlugins(): Promise<BuiltinPluginDescriptor[]> {
  return invoke("list_builtin_plugins");
}

export function accountProviderConsent(credentialId: string, featureId: string): Promise<ProviderConsent> {
  return invoke("account_provider_consent", { credentialId, featureId });
}

export function grantAccountProviderFeature(credentialId: string, featureId: string, revision: string): Promise<boolean> {
  return invoke("account_provider_grant", { credentialId, featureId, revision });
}

export function revokeAccountProviderFeature(credentialId: string, featureId: string): Promise<boolean> {
  return invoke("account_provider_revoke", { credentialId, featureId });
}

export function runAccountProviderFeature(input: ProviderTaskInput): Promise<ProviderTaskResult> {
  return invoke("account_provider_run", { input });
}

export function cancelAccountProviderFeature(requestId: string): Promise<boolean> {
  return invoke("account_provider_cancel", { requestId });
}

export function applyAccountProvider(providerDraft: ProviderDraft): Promise<string> {
  return invoke("account_provider_apply", { providerDraft });
}

export function previewAccountProvider(input: ProviderDraftInput): Promise<ProviderPreview> {
  return invoke("account_provider_preview", { input });
}

export function matchAccountProvider(input: ProviderMatchInput): Promise<ProviderMatch> {
  return invoke("account_provider_match", { input });
}

export function accountProviderCatalog(): Promise<ProviderCatalog> {
  return invoke("account_provider_catalog");
}

export function pluginAccountUsage(): Promise<PluginAccountUsage[]> {
  return invoke("plugin_account_usage");
}

export function setBuiltinAccountPlugin(input: BuiltinAccountToggle): Promise<PluginAccountUsage> {
  return invoke("set_builtin_account_plugin", { input });
}

/** Reads a community plugin index only after the user explicitly requests it. */
export function readPluginRegistry(repository: string): Promise<PluginRegistryIndex> {
  return invoke("plugin_registry_read", { repository });
}

export function getPrivacyMaskInsights(limit = 50): Promise<PrivacyMaskAuditRow[]> {
  return invoke("get_privacy_mask_insights", { limit });
}

export function getPiiModelStatus(): Promise<PiiModelStatusView> {
  return invoke("get_pii_model_status");
}

export function startPiiModelDownload(mirror?: string | null): Promise<void> {
  return invoke("start_pii_model_download", { mirror: mirror ?? null });
}

export function cancelPiiModelDownload(): Promise<void> {
  return invoke("cancel_pii_model_download");
}

export function deletePiiModel(): Promise<void> {
  return invoke("delete_pii_model");
}

export function warmPiiModel(): Promise<PiiModelStatusView> {
  return invoke("warm_pii_model");
}

/** Read-only aggregate of official accounts' last-refreshed quota windows. */
export function getQuotaOverview(): Promise<QuotaOverview> {
  return invoke("get_quota_overview");
}

/** Returns a path only; detection never opens the credentials file. */
export function detectSubscriptionLogin(
  vendor: SubscriptionVendor,
): Promise<string | null> {
  return invoke("detect_subscription_login", { vendor });
}

/** Explicit import; the source credentials file is never rewritten. */
export function importSubscriptionLogin(
  vendor: SubscriptionVendor,
  batchName: string,
  path?: string | null,
): Promise<ImportedCodexAccount[]> {
  return invoke("import_subscription_login", { vendor, batchName, path: path ?? null });
}

/** Restore a client's pre-AI-Switch config from the earliest write snapshot. */
export function restoreNativeConfig(targetKey: string): Promise<ConfigWriteOutcome> {
  return invoke("restore_native_config", { targetKey });
}

/** Export the whole `[since, until]` window, not just the visible overview page. */
export function exportUsageCsv(
  since: string | null,
  until: string | null,
): Promise<UsageCsv> {
  return invoke("export_usage_csv", {
    since,
    until,
    utc_offset_minutes: -new Date().getTimezoneOffset(),
  });
}

/** Unused space in the database file that a compaction could return. */
export function getUsageHistoryStorage(): Promise<UsageHistoryStorage> {
  return invoke("get_usage_history_storage");
}

/**
 * Rebuild the database file compactly.
 *
 * Slow on purpose and never automatic: `VACUUM` copies the whole database under
 * an exclusive lock, so this belongs behind a button the user pressed.
 */
export function compactUsageHistory(): Promise<UsageHistoryStorage> {
  return invoke("compact_usage_history");
}

/**
 * Delete stored response previews older than `olderThanDays`, keeping every row
 * and statistic.
 *
 * The preview is the largest thing a usage row holds and is never pruned, so
 * this is what actually bounds the database file. Pass `0` to clear every
 * preview regardless of age. The freed space becomes reclaimable and is handed
 * back to the filesystem by a follow-up `compactUsageHistory`.
 */
export function clearUsageResponseBodies(olderThanDays: number): Promise<ResponseBodyCleanup> {
  return invoke("clear_usage_response_bodies", { older_than_days: olderThanDays });
}

/**
 * Local CLI transcript usage merged with proxied requests, deduplicated on the
 * upstream response id.
 *
 * Spans every platform: the figures answer "my total spend", so a per-platform
 * view comes from the returned groups rather than from a filter. `since` is an
 * RFC 3339 timestamp; pass null for the full history.
 */
export function getUsageOverview(
  since: string | null,
  page: number,
  pageSize: number,
  until: string | null = null,
  includeSessionOnly = true,
  clientKey?: string | null,
  accountKey?: string | null,
): Promise<UsageOverview> {
  return invoke("get_usage_overview", {
    since: since ?? null,
    until: until ?? null,
    page,
    page_size: pageSize,
    // Older statistics callers keep the full window; the log explicitly opts out.
    include_session_only: includeSessionOnly,
    client_key: clientKey?.trim() || null,
    account_key: accountKey?.trim() || null,
    // The chart's buckets are cut at *this* client's midnight. `since` is already
    // computed from this calendar, so letting the server use its own offset
    // instead sliced the first and last bucket at a different instant and shifted
    // every hour label — invisible on the desktop, wrong on a paired phone in
    // another timezone. getTimezoneOffset is minutes *behind* UTC, hence the sign.
    utc_offset_minutes: -new Date().getTimezoneOffset(),
  });
}

export function routePoolRouteOnce(request: RoutePoolRouteRequest): Promise<RoutePoolRouteOutcome> {
  return invoke("route_pool_route_once", { request });
}

export function routePoolTestModel(request: RoutePoolModelTestRequest): Promise<RoutePoolModelTestOutcome> {
  return invoke("route_pool_test_model", { request });
}

export function fetchRouteModels(request: RouteModelsFetchRequest): Promise<FetchedRouteModel[]> {
  return invoke("fetch_route_models", { request });
}

export function subscribeRouteProxyLiveLog(platform: string): Promise<RouteProxyLiveLogEntry[]> {
  return invoke("subscribe_route_proxy_live_log", { platform });
}

export function unsubscribeRouteProxyLiveLog(): Promise<void> {
  return invoke("unsubscribe_route_proxy_live_log");
}

/** One host viewer per mount. Listen before loading the snapshot so no events are lost. */
export async function watchRouteProxyLiveLog(
  platform: string,
  update: (entries: RouteProxyLiveLogEntry[]) => void,
): Promise<() => Promise<void>> {
  let active = true;
  let entries: RouteProxyLiveLogEntry[] = [];
  const merge = (incoming: RouteProxyLiveLogEntry[]) => {
    entries = [...new Map(incoming.map((entry) => [entry.id, entry])).values()].slice(-1000);
    if (active) update(entries);
  };
  const unlisten = await getTransport().subscribe<RouteProxyLiveLogEntry>(
    "route-proxy-live-log",
    (entry) => {
      if (active && entry.platform === platform) merge([...entries, entry]);
    },
  );
  try {
    const snapshot = await subscribeRouteProxyLiveLog(platform);
    merge([...snapshot, ...entries]);
  } catch (error) {
    active = false;
    unlisten();
    throw error;
  }
  return async () => {
    if (!active) return;
    active = false;
    unlisten();
    await unsubscribeRouteProxyLiveLog();
  };
}

/**
 * 把实时日志连同环境、设置摘要和账号概况导出成一个文件，交给用户反馈。
 *
 * 桌面端专用：它要走原生保存对话框。文件由后端组装并压缩，所以这里不传任何
 * 数据——146MB 的原始日志不该为了落盘先过一次 IPC。
 */
export function saveRouteProxyDiagnosticsExport(): Promise<SaveRouteProxyDiagnosticsResult> {
  return invoke("save_route_proxy_diagnostics_export");
}

export function getSettings(): Promise<AppSettingsView> {
  return invoke("get_settings");
}

export function saveSettings(settings: AppSettings): Promise<AppSettingsView> {
  return invoke("save_settings", { settings });
}

type UpdateMetadata = ConstructorParameters<typeof Update>[0];

/** Keep the plugin's download/install resource protocol after a channel-aware check. */
export async function checkUpdate(): Promise<Update | null> {
  const metadata = await invoke<UpdateMetadata | null>("check_update");
  return metadata ? new Update(metadata) : null;
}

/**
 * Whether this machine has a ChatGPT login Codex can fall back on.
 *
 * Only meaningful for the "keep Codex login state" switch: enabling it without a
 * login would leave the client unable to authenticate.
 */
export function getCodexLoginState(): Promise<CodexLoginState> {
  return invoke("get_codex_login_state");
}

export function startRouteProxy(): Promise<RouteProxyStatus> {
  return invoke("start_route_proxy");
}

export function stopRouteProxy(): Promise<RouteProxyStatus> {
  return invoke("stop_route_proxy");
}

export function getRouteProxyStatus(): Promise<RouteProxyStatus> {
  return invoke("get_route_proxy_status");
}

export function getRouteProxyKey(platform: string): Promise<string> {
  return invoke("get_route_proxy_key", { platform });
}

export function getRouteProxyPoolMemberIds(): Promise<string[]> {
  return invoke("get_route_proxy_pool_member_ids");
}

export function getRouteProxyActiveAttempts(): Promise<ActiveProxyAttemptSnapshot> {
  return invoke("get_route_proxy_active_attempts");
}

export function listRouteProxyAccountSummaries(platform: string): Promise<RouteProxyAccountSummary[]> {
  return invoke("list_route_proxy_account_summaries", { platform });
}

export function getRouteProxyHttpsStatus(): Promise<RouteProxyHttpsStatus> {
  return invoke("get_route_proxy_https_status");
}

export function enableRouteProxyHttps(): Promise<RouteProxyHttpsOperationOutcome> {
  return invoke("enable_route_proxy_https");
}

export function disableRouteProxyHttps(): Promise<RouteProxyHttpsOperationOutcome> {
  return invoke("disable_route_proxy_https");
}

export function reimportRouteProxyRootCa(): Promise<RouteProxyHttpsOperationOutcome> {
  return invoke("reimport_route_proxy_root_ca");
}

export function regenerateRouteProxyHttpsCertificates(): Promise<RouteProxyHttpsOperationOutcome> {
  return invoke("regenerate_route_proxy_https_certificates");
}

export function uninstallRouteProxyRootCa(): Promise<RouteProxyHttpsOperationOutcome> {
  return invoke("uninstall_route_proxy_root_ca");
}

export function deleteRouteProxyHttpsCertificates(): Promise<RouteProxyHttpsStatus> {
  return invoke("delete_route_proxy_https_certificates");
}

export function openRouteProxyHttpsCertificateDirectory(): Promise<void> {
  return invoke("open_route_proxy_https_certificate_dir");
}

export function writeRouteProxyConfigs(
  baseUrl: string | null | undefined,
  platform: string,
  clientKeys?: string[] | null,
  codexDefaultModel?: string | null,
): Promise<ConfigWriteOutcome[]> {
  return invoke("write_route_proxy_configs", {
    baseUrl: baseUrl ?? null,
    platform,
    clientKeys: clientKeys ?? null,
    ...(codexDefaultModel == null ? {} : { codexDefaultModel }),
  });
}

/// Whether writing config now would change the file on disk. Config is written
/// on demand, so model-slot and global-client-config edits sit unapplied until
/// the user asks for a write.
export function routeConfigWriteIsStale(
  baseUrl: string | null | undefined,
  platform: string,
  clientKeys?: string[] | null,
  codexDefaultModel?: string | null,
): Promise<boolean> {
  return invoke("route_config_write_is_stale", {
    baseUrl: baseUrl ?? null,
    platform,
    clientKeys: clientKeys ?? null,
    ...(codexDefaultModel == null ? {} : { codexDefaultModel }),
  });
}

/// Read-only preview of what the next Claude config write would put into the
/// `/model` slots; resolved by the same code as the write itself.
export function getClaudeSlotPlan(): Promise<ClaudeSlotPlan> {
  return invoke("get_claude_slot_plan");
}

/// Save the six Claude role mappings of one account (shared with the account
/// form's ClaudeCode tab). `mappings_json` is the full desired set of role rows.
export function updateClaudeAccountSlotMappings(
  accountId: string,
  mappingsJson: string,
): Promise<RouteCredential> {
  return invoke("update_claude_account_slot_mappings", {
    account_id: accountId,
    mappings_json: mappingsJson,
  });
}

/// Clients this platform can write config for, with each one's current file
/// state. Drives the write dialog's checkbox list.
export function listConfigWriteClients(platform: string): Promise<ConfigWriteClientStatus[]> {
  return invoke("list_config_write_clients", { platform });
}

export function listRouteCredentials(platform: string): Promise<RouteCredential[]> {
  return invoke("list_route_credentials", { platform });
}

export function exportRouteCredentials(
  input: ExportRouteCredentialsInput,
): Promise<RouteCredentialExportResult> {
  return invoke("export_route_credentials", { input });
}

export function saveRouteCredentialExport(input: {
  suggested_file_name: string;
  json_text: string;
}): Promise<SaveRouteCredentialExportResult> {
  return invoke("save_route_credential_export", {
    suggested_file_name: input.suggested_file_name,
    json_text: input.json_text,
  });
}

export function previewRouteCredentialImport(
  input: PreviewRouteCredentialImportInput,
): Promise<RouteCredentialImportPreview> {
  return invoke("preview_route_credential_import", { input });
}

export function importRouteCredentials(
  input: ImportRouteCredentialsInput,
): Promise<RouteCredentialImportOutcome> {
  return invoke("import_route_credentials", { input });
}

export function previewExternalClientImport(
  input: PreviewExternalClientImportInput,
): Promise<ExternalClientImportPreview> {
  return invoke("preview_external_client_import", { input });
}

export function importExternalClientAccounts(
  input: ImportExternalClientAccountsInput,
): Promise<ExternalClientImportOutcome> {
  return invoke("import_external_client_accounts", { input });
}

export function listRouteCredentialPage(input: RouteCredentialPageRequest): Promise<RouteCredentialPage> {
  return invoke("list_route_credentials_page", { input });
}

export function reorderRouteCredentials(input: ReorderRouteCredentialInput): Promise<RouteCredentialPage> {
  return invoke("reorder_route_credentials", { input });
}

export function createApiRouteCredential(input: CreateApiRouteCredentialInput, providerDraft?: ProviderDraft): Promise<RouteCredential> {
  return invoke("create_api_route_credential", providerDraft ? { input, providerDraft } : { input });
}

export function startCodexOAuth(input: {
  method: CodexOAuthMethod;
  batch_name: string;
}): Promise<CodexOAuthStatus> {
  return invoke("start_codex_oauth", { input });
}

export function getCodexOAuthStatus(sessionId: string): Promise<CodexOAuthStatus> {
  return invoke("get_codex_oauth_status", { session_id: sessionId });
}

export function cancelCodexOAuth(sessionId: string): Promise<CodexOAuthStatus> {
  return invoke("cancel_codex_oauth", { session_id: sessionId });
}

export function importOfficialRouteCredentialsFromText(input: {
  text: string;
  batch_name?: string | null;
}): Promise<RouteCredentialImportResult> {
  return invoke("import_official_route_credentials_from_text", { input });
}

export function importOfficialRouteCredentialsFromFiles(input: {
  file_paths: string[];
  batch_name?: string | null;
}): Promise<RouteCredentialImportResult> {
  return invoke("import_official_route_credentials_from_files", { input });
}

export function updateRouteCredential(
  id: string,
  input: UpdateRouteCredentialInput,
  providerDraft?: ProviderDraft,
): Promise<RouteCredential> {
  return invoke("update_route_credential", providerDraft ? { id, input, providerDraft } : { id, input });
}

export function copyRouteCredential(
  id: string,
  input?: CopyRouteCredentialInput,
): Promise<RouteCredential> {
  return invoke("copy_route_credential", input ? { id, input } : { id });
}

export function setRouteCredentialRecovery(
  id: string,
  rule: RecoveryRule,
): Promise<RouteCredential> {
  return invoke("set_route_credential_recovery", { id, rule });
}

export function setRouteCredentialModelStatus(
  id: string,
  modelKey: string,
  status: RouteCredentialModelStatus,
): Promise<RouteCredential> {
  return invoke("set_route_credential_model_status", {
    id,
    model_key: modelKey,
    status,
  });
}

export function clearRouteCredentialModelState(
  id: string,
  modelKey: string,
): Promise<RouteCredential> {
  return invoke("clear_route_credential_model_state", { id, model_key: modelKey });
}

/** `seconds = 0` lifts the account's backoff without clearing its failure count. */
export function setRouteCredentialCooldown(
  id: string,
  seconds: number,
): Promise<RouteCredential> {
  return invoke("set_route_credential_cooldown", { id, seconds });
}

export function clearRouteCredentialFailureState(id: string): Promise<RouteCredential> {
  return invoke("clear_route_credential_failure_state", { id });
}

export function deleteRouteCredential(id: string): Promise<void> {
  return invoke("delete_route_credential", { id });
}

export function archiveRouteCredentials(ids: string[]): Promise<void> {
  return invoke("archive_route_credentials", { ids });
}

export function restoreRouteCredentials(ids: string[]): Promise<void> {
  return invoke("restore_route_credentials", { ids });
}

export function setRouteCredentialStatuses(
  ids: string[],
  status: AccountStatus,
): Promise<void> {
  return invoke("set_route_credential_statuses", { ids, status });
}

export function refreshRouteCredentialQuota(id: string): Promise<QuotaRefreshOutcome> {
  return invoke("refresh_route_credential_quota", { id });
}

export function refreshRouteCredentialsQuota(platform: string): Promise<QuotaRefreshOutcome[]> {
  return invoke("refresh_route_credentials_quota", { platform });
}

export function refreshRouteCredentialRelayBalance(
  id: string,
): Promise<RelayBalanceRefreshOutcome> {
  return invoke("refresh_route_credential_relay_balance", { id });
}

export function refreshRouteCredentialsRelayBalance(
  platform: string,
): Promise<RelayBalanceRefreshOutcome[]> {
  return invoke("refresh_route_credentials_relay_balance", { platform });
}

export function listSessions(platform?: string | null): Promise<SessionMeta[]> {
  return invoke("list_sessions", { platform: platform ?? null });
}

export function getSessionMessages(input: {
  providerId: string;
  sourcePath: string;
}): Promise<SessionMessage[]> {
  return invoke("get_session_messages", {
    providerId: input.providerId,
    sourcePath: input.sourcePath,
  });
}

export function openSessionTerminal(input: { cwd: string; command: string }): Promise<void> {
  return invoke("open_session_terminal", { input });
}

export function createTerminalSession(
  input: CreateTerminalSessionInput,
): Promise<TerminalSession> {
  return invoke("create_terminal_session", { input });
}

export function writeTerminalInput(sessionId: string, data: string): Promise<void> {
  return invoke("write_terminal_input", { sessionId, data });
}

export function resizeTerminal(
  sessionId: string,
  cols: number,
  rows: number,
): Promise<void> {
  return invoke("resize_terminal", { sessionId, cols, rows });
}

export function killTerminalSession(sessionId: string): Promise<void> {
  return invoke("kill_terminal_session", { sessionId });
}

export function listTerminalSessions(): Promise<TerminalSession[]> {
  return invoke("list_terminal_sessions");
}

export function listAgentLaunchOptions(): Promise<AgentLaunchOption[]> {
  return invoke("list_agent_launch_options");
}

export function getWebServiceConfig(): Promise<WebServiceConfig> {
  return invoke("get_web_service_config");
}

export function saveWebServiceConfig(config: WebServiceConfig): Promise<WebServiceConfig> {
  return invoke("save_web_service_config", { config });
}

export function getWebServerStatus(): Promise<WebServerStatus> {
  return invoke("get_web_server_status");
}

export function startWebServer(): Promise<WebServerStatus> {
  return invoke("start_web_server");
}

export function stopWebServer(): Promise<WebServerStatus> {
  return invoke("stop_web_server");
}

export function setRouteAccess(enabled: boolean): Promise<RouteProxyStatus> {
  return invoke("set_route_access", { enabled });
}

export function getTailscaleFunnelStatus(): Promise<TailscaleFunnelStatus> {
  return invoke("get_tailscale_funnel_status");
}

export function createMobilePairing(force = false): Promise<MobilePairingPayload> {
  return invoke("create_mobile_pairing", { force });
}

export function startTailscaleLogin(): Promise<TailscaleFunnelStatus> {
  return invoke("start_tailscale_login");
}

export function startTailscaleWithAuthKey(authKey: string): Promise<TailscaleFunnelStatus> {
  return invoke("start_tailscale_with_auth_key", { authKey });
}

export function enableTailscaleFunnel(): Promise<TailscaleFunnelStatus> {
  return invoke("enable_tailscale_funnel");
}

export function disableTailscaleFunnel(): Promise<TailscaleFunnelStatus> {
  return invoke("disable_tailscale_funnel");
}

export function cancelTailscaleFunnelOperation(): Promise<TailscaleFunnelStatus> {
  return invoke("cancel_tailscale_funnel_operation");
}

export function mcpScanLocal(): Promise<LocalMcpServer[]> {
  return invoke("mcp_scan_local");
}

export function mcpListMarketplaces(): Promise<McpMarketplaceProvider[]> {
  return invoke("mcp_list_marketplaces");
}

export function mcpSearchMarketplace(input: {
  providerId: string;
  query?: string | null;
  limit?: number | null;
}): Promise<McpMarketplaceItem[]> {
  return invoke("mcp_search_marketplace", {
    providerId: input.providerId,
    query: input.query ?? null,
    limit: input.limit ?? null,
  });
}

export function mcpGetMarketplaceServerDetail(
  providerId: string,
  serverId: string,
): Promise<McpMarketplaceServerDetail> {
  return invoke("mcp_get_marketplace_server_detail", { providerId, serverId });
}

export function mcpInstallFromMarketplace(input: {
  providerId: string;
  serverId: string;
  apps: McpAppType[];
  optionId?: string | null;
  protocol?: string | null;
  parameterValues?: Record<string, unknown> | null;
}): Promise<LocalMcpServer> {
  return invoke("mcp_install_from_marketplace", {
    providerId: input.providerId,
    serverId: input.serverId,
    apps: input.apps,
    optionId: input.optionId ?? null,
    protocol: input.protocol ?? null,
    parameterValues: input.parameterValues ?? null,
  });
}

export function mcpUpsertLocalServer(input: {
  serverId: string;
  spec: McpSpec;
  apps: McpAppType[];
}): Promise<LocalMcpServer> {
  return invoke("mcp_upsert_local_server", input);
}

export function mcpSetServerApps(serverId: string, apps: McpAppType[]): Promise<LocalMcpServer | null> {
  return invoke("mcp_set_server_apps", { serverId, apps });
}

export function mcpRemoveServer(serverId: string, apps?: McpAppType[] | null): Promise<boolean> {
  return invoke("mcp_remove_server", { serverId, apps: apps ?? null });
}

export function skillsListAgents(): Promise<SkillAgentInfo[]> {
  return invoke("skills_list_agents");
}

export function skillsList(input: {
  agentType: SkillAgentType;
  scope: SkillScope;
  workspacePath?: string | null;
}): Promise<SkillsListResult> {
  return invoke("skills_list", { ...input, workspacePath: input.workspacePath ?? null });
}

export function skillsRead(input: {
  agentType: SkillAgentType;
  scope: SkillScope;
  skillId: string;
  workspacePath?: string | null;
}): Promise<SkillContent> {
  return invoke("skills_read", { ...input, workspacePath: input.workspacePath ?? null });
}

export function skillsSave(input: {
  agentType: SkillAgentType;
  scope: SkillScope;
  skillId: string;
  content: string;
  layout?: SkillLayout | null;
  workspacePath?: string | null;
}): Promise<SkillItem> {
  return invoke("skills_save", { ...input, workspacePath: input.workspacePath ?? null });
}

export function skillsDelete(input: {
  agentType: SkillAgentType;
  scope: SkillScope;
  skillId: string;
  workspacePath?: string | null;
}): Promise<boolean> {
  return invoke("skills_delete", { ...input, workspacePath: input.workspacePath ?? null });
}

export function skillsListPackages(input?: {
  agentType?: SkillAgentType;
  scope?: SkillScope;
  workspacePath?: string | null;
}): Promise<SkillsPackageListResult> {
  return invoke("skills_list_packages", {
    agentType: input?.agentType ?? null,
    scope: input?.scope ?? null,
    workspacePath: input?.workspacePath ?? null,
  });
}

export function skillsReadPackage(input: {
  packageId: string;
  agentType?: SkillAgentType;
  scope?: SkillScope;
  workspacePath?: string | null;
}): Promise<SkillPackageDetail> {
  return invoke("skills_read_package", {
    packageId: input.packageId,
    agentType: input.agentType ?? null,
    scope: input.scope ?? null,
    workspacePath: input.workspacePath ?? null,
  });
}

/// `skillIds` null installs every missing member; pass ids to install just those.
export function skillsInstallPackage(input: {
  packageId: string;
  agentType?: SkillAgentType;
  scope?: SkillScope;
  workspacePath?: string | null;
  skillIds?: string[] | null;
}): Promise<SkillPackageInstallResult> {
  return invoke("skills_install_package", {
    packageId: input.packageId,
    agentType: input.agentType ?? null,
    scope: input.scope ?? null,
    workspacePath: input.workspacePath ?? null,
    skillIds: input.skillIds ?? null,
  });
}

export function skillsUninstallPackage(input: {
  packageId: string;
  agentType?: SkillAgentType;
  scope?: SkillScope;
  workspacePath?: string | null;
  skillIds?: string[] | null;
}): Promise<SkillPackageUninstallResult> {
  return invoke("skills_uninstall_package", {
    packageId: input.packageId,
    agentType: input.agentType ?? null,
    scope: input.scope ?? null,
    workspacePath: input.workspacePath ?? null,
    skillIds: input.skillIds ?? null,
  });
}

export type NotificationChannelKind =
  | { type: "feishu"; webhook_url: string }
  | { type: "bark"; server_url: string; device_key: string }
  | { type: "webhook"; url: string };

export function testNotification(kind: NotificationChannelKind): Promise<void> {
  return invoke("test_notification", { kind });
}

// 仅注册为桌面命令，不向远端 Web/租户开放宿主认证写入。
export function getClientDirectModes(): Promise<DirectModeStatus[]> {
  return invoke("get_client_direct_modes");
}

export function getClientDirectTargets(credentialId: string): Promise<DirectModeTarget[]> {
  return invoke("get_client_direct_targets", { credentialId });
}

export function enableClientDirectMode(
  credentialId: string,
  clientKey: string,
  platform: string,
): Promise<DirectModeStatus> {
  return invoke("enable_client_direct_mode", { credentialId, clientKey, platform });
}

/** Read local credentials into an in-memory review draft, without importing. */
export function prepareSubscriptionLogin(vendor: SubscriptionVendor): Promise<Record<string,unknown>[]> {
    return invoke("prepare_subscription_login", { vendor });
}
