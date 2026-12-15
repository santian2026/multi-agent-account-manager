export type ProviderId = string;
export type AuthState = "unknown" | "authenticated" | "logged_out";
export type ThemeMode = "system" | "light" | "dark";

export interface AccountKey {
  providerId: ProviderId;
  uuid: string;
}

export interface ProviderInfo {
  id: ProviderId;
  name: string;
  shortName: string;
  enabled: boolean;
  statusText: string;
  entryUrl: string;
  homepageUrl: string;
  callbackOrigins: string[];
  verifiedMethods: string[];
  isCustom?: boolean;
}

export type CloudSyncProvider =
  | "webdav"
  | "http"
  | "cloudflare"
  | "github_gist"
  | "self_hosted";

export interface SelfHostedSyncStatus {
  connected: boolean;
  connecting: boolean;
  latestSeq: number;
  lastError: string | null;
}

export interface SelfHostedDeviceInfo {
  deviceId: string;
  deviceName: string;
  platform: string;
  createdAtMs: number;
  lastSeenMs: number;
  current: boolean;
}

export interface BrowserBridgeConfig {
  enabled: boolean;
  port: number;
  token: string;
  maxAgentSteps: number;
  requireApprovalForSensitive: boolean;
}

export interface BrowserBridgeStatus {
  supported: boolean;
  enabled: boolean;
  running: boolean;
  port: number;
  connectedClients: number;
  lastError: string | null;
  extensionDir: string | null;
}

export interface BrowserBridgeUpdateResponse {
  snapshot: ManagerSnapshot;
  status: BrowserBridgeStatus;
}

export type ImChannelKind = "wechat_ilink" | "qq_bot";
export type ImChannelTargetKind = "group" | "direct";
export type ImChannelReplyMode = "summary" | "all";

export interface ImChannelConfig {
  id: string;
  name: string;
  kind: ImChannelKind;
  enabled: boolean;
  targetKind: ImChannelTargetKind;
  targetGroupId?: string | null;
  targetAccount?: AccountKey | null;
  replyMode: ImChannelReplyMode;
  allowAllSenders: boolean;
  allowedSenders: string[];
  wechatBaseUrl: string;
  wechatBotToken: string;
  wechatBotId: string;
  wechatUserId: string;
  wechatUpdatesBuf: string;
  qqAppId: string;
  qqClientSecret: string;
  qqSandbox: boolean;
}

export interface ImChannelRuntimeStatus {
  id: string;
  running: boolean;
  connected: boolean;
  stateLabel: string;
  lastError: string | null;
  lastInboundAtMs: number | null;
  lastSenderId: string | null;
  handledCount: number;
}

export interface ImChannelSaveResponse {
  snapshot: ManagerSnapshot;
  statuses: ImChannelRuntimeStatus[];
}

export interface DispatchBridgeConfig {
  enabled: boolean;
  serverUrl: string;
  tokenSet?: boolean;
  clearToken?: boolean;
  token: string;
  pollIntervalSecs: number;
}

export interface DispatchBridgeStatus {
  running: boolean;
  connected: boolean;
  stateLabel: string;
  lastError?: string | null;
  lastPollAtMs?: number | null;
  handledCount: number;
}

export interface DispatchSaveResponse {
  snapshot: ManagerSnapshot;
  status: DispatchBridgeStatus;
}

export interface ImWechatQrStartResult {
  qrcode: string;
  qrSvgDataUrl: string;
  qrcodeUrl: string;
  baseUrl: string;
}

export interface ImWechatQrPollResult {
  status: string;
  botToken: string | null;
  botId: string | null;
  userId: string | null;
  baseUrl: string | null;
  message: string | null;
}

export interface WebDavConfig {
  provider?: CloudSyncProvider;
  url: string;
  username: string;
  password: string;
  filename: string;
  authHeaderName?: string;
  authToken?: string;
  gistId?: string;
  slotId?: string;
  autoSyncEnabled?: boolean;
  autoPullOnStartup?: boolean;
  autoPushOnAuth?: boolean;
  autoPullOnResume?: boolean;
  autoPushIntervalMins?: number;
  autoIncludeProxy?: boolean;
  syncDeviceId?: string;
  syncEventsCursor?: number;
  syncRealtimeEnabled?: boolean;
  syncPassphrase?: string;
  lastSyncAtMs?: number;
  lastRemoteExportedAtMs?: number;
  lastSyncStatus?: string;
}

export interface DirectChatTopic {
  id: string;
  title: string;
  threadUrl?: string | null;
  lastRemoteEventId?: string | null;
  updatedAtMs: number;
  messages: GroupChatMessage[];
}

export interface PromptTemplate {
  id: string;
  shortcut: string;
  title: string;
  content: string;
}

export interface CustomProviderRecord {
  id: string;
  name: string;
  shortName: string;
  entryUrl: string;
  allowedHosts: string[];
  createdAtMs: number;
}

export interface NotificationClickTarget {
  kind: "direct" | "group" | "test" | string;
  providerId: string | null;
  accountUuid: string | null;
  groupId: string | null;
}

export interface RelayProxyConfig {
  enabled: boolean;
  poolId?: string | null;
  nodeId?: string | null;
  manualUrl?: string | null;
  bypassTun?: boolean;
  enableIpv6?: boolean;
}

export type ComputerUseApprovalMode = "always_ask" | "auto_gui_ask_shell" | "auto_all";

export interface ComputerUseSettings {
  enabled: boolean;
  approvalMode: ComputerUseApprovalMode;
  maxSteps: number;
  appBlocklist: string[];
  appAllowlist: string[];
  allowRemoteControl?: boolean;
  localBrainAgentId?: string | null;
}

export interface RemoteHostPresence {
  deviceId: string;
  deviceName: string;
  platform: string;
  remoteControlEnabled: boolean;
  hostedAgentIds: string[];
  lastSeenMs: number;
}

export interface DesktopPermissionStatus {
  screenRecording: boolean;
  accessibility: boolean;
  platform: string;
}

export interface DesktopControlProgressPayload {
  active: boolean;
  step: number;
  maxSteps: number;
  action: string;
  targetName: string;
}

export type McpTransportKind = "stdio" | "http";

export interface McpServerConfig {
  id: string;
  name: string;
  enabled: boolean;
  transport: McpTransportKind;
  command: string;
  args: string[];
  url: string;
  bearerToken?: string;
}

export interface LocalMcpServerConfig {
  enabled: boolean;
  port: number;
  token: string;
}

export interface LocalMcpStatus {
  supported: boolean;
  enabled: boolean;
  running: boolean;
  port: number;
  token: string;
  endpoint: string;
  lastError?: string | null;
}

export interface McpDiscoveredToolInfo {
  name: string;
  description: string;
}

export interface McpToolTestResult {
  ok: boolean;
  tools: McpDiscoveredToolInfo[];
  error?: string | null;
}

export interface AppSettings {
  minimizeToTray: boolean;
  autostartEnabled?: boolean;
  globalShortcut: string;
  autoApprove: boolean;
  isolateSameProxyKeepAlive: boolean;
  maxWarmDesktopViews?: number;
  idleReclaimMins?: number;
  silentSyncIntervalMins: number;
  enableProtocolTransport?: boolean;
  uiZoomPercent?: number;
  downloadDirectory?: string;
  replyNotificationEnabled?: boolean;
  replySoundEnabled?: boolean;
  replySoundPreset?: string;
  replySoundVolume?: number;
  replySoundCustomName?: string | null;
  replySoundCustomDataUrl?: string | null;
  notifyOnlyWhenBackground?: boolean;
  aiNoteAccessEnabled?: boolean;
  relayProxy?: RelayProxyConfig;
  webdav?: WebDavConfig;
  browserBridge?: BrowserBridgeConfig;
  computerUse?: ComputerUseSettings;
  imChannels?: ImChannelConfig[];
  dispatchBridge?: DispatchBridgeConfig;
  mcpServers?: McpServerConfig[];
  localMcp?: LocalMcpServerConfig;
  providerOrder?: string[];
}

export type AppearanceDensity = "comfortable" | "compact";

export interface AppearanceConfig {
  accent: string;
  density: AppearanceDensity;
  glassBlurPx: number;
  reduceMotion: boolean;
  performanceMode: boolean;
}

export interface AiReplyNotificationPayload {
  kind: "direct" | "group" | "alert" | "test";
  title: string;
  body: string;
  providerId: string | null;
  accountUuid: string | null;
  groupId: string | null;
  playSound: boolean;
  showPopup: boolean;
  onlyWhenBackground: boolean;
  windowFocused?: boolean;
}

export interface ProxyTestResult {
  ok: boolean;
  latencyMs: number;
  statusCode: number | null;
  targetHost: string;
  usedProxy: boolean;
  message: string;
  exitIp?: string;
  exitLocation?: string;
  routeLabel?: string;
}

export interface QuotaDetail {
  planLabel: string;
  planValue: string;
  planSubtext: string | null;
  planUsedPercent: number | null;
  extraLabel: string | null;
  extraValue: string | null;
  extraSubtext: string | null;
  extraUsedPercent: number | null;
}

export interface SubscriptionNode {
  id: string;
  name: string;
  protocol: string;
  server: string;
  port: number;
  outbound: unknown;
  enabled: boolean;
}

export interface ProxyPool {
  id: string;
  name: string;
  proxies: string[];
  timezone: string | null;
  subscriptionUrl?: string | null;
  nodeFilter?: string | null;
  subscriptionNodes?: SubscriptionNode[];
  subscriptionUpdatedAtMs?: number | null;
  bypassTun?: boolean;
  dynamicRotating?: boolean;
}

export interface CueAgentProfile {
  agentUid: string;
  sessionUid: string;
  name: string;
  description?: string | null;
  avatarUrl?: string | null;
  isManus: boolean;
  isCustom?: boolean;
  rolePrompt?: string | null;
}

export interface AccountRecord {
  providerId: ProviderId;
  uuid: string;
  alias: string;
  createdAtMs: number;
  autoAlias: boolean;
  proxyUrl: string | null;
  proxyViaRelay?: boolean;
  proxyPoolId?: string | null;
  proxyPoolNodeId?: string | null;
  proxySessionNonce?: string | null;
  timezone: string | null;
  avatarUrl: string | null;
  quotaText: string | null;
  quotaPercent: number | null;
  quotaDetail: QuotaDetail | null;
  authState: AuthState;
  cookieExpiresAtMs: number | null;
  cookieSessionOnly: boolean;
  lightweightChat?: boolean;
  cueAgents?: CueAgentProfile[];
  activeCueAgentUid?: string | null;
}

export interface ConflictItem {
  uuid: string;
  providers: ProviderId[];
}

export type GroupReplyStatus =
  | "queued"
  | "sending"
  | "streaming"
  | "waiting_approval"
  | "done"
  | "needs_auth"
  | "error";

export interface GroupSharedSkill {
  id: string;
  name: string;
  description: string;
  content: string;
  enabled: boolean;
}

export interface GroupMemberRole {
  member: AccountKey;
  role: string;
  cueAgentUid?: string | null;
}

export type GroupWorkflowMode = "parallel" | "review" | "a2a_relay" | "commander";

export interface GroupThreadBinding {
  member: AccountKey;
  threadUrl: string;
  updatedAtMs: number;
}

export type ExternalAgentKind = "openai_api" | "local_cli";

export interface ExternalAgentRecord {
  id: string;
  kind: ExternalAgentKind;
  name: string;
  baseUrl: string;
  apiKey: string;
  model: string;
  command: string;
  args: string[];
  workdir: string | null;
  createdAtMs: number;
  providerPreset?: string;
  supportsVision?: boolean;
  enableComputerUse?: boolean;
  hostDeviceId?: string | null;
  hostDeviceName?: string | null;
}

export interface SiteAdapterConfig {
  id: string;
  name: string;
  hostPatterns: string[];
  composerSelectors: string[];
  sendButtonSelectors: string[];
  stopButtonSelectors: string[];
  messageListSelectors: string[];
  assistantMessageSelectors: string[];
  newChatSelectors: string[];
  newChatUrl: string | null;
  threadUrlPatterns: string[];
  transientStatusWords: string[];
  chatApiPatterns: string[];
  preferEnterSubmit: boolean;
  asyncAgent?: boolean;
}

export interface SiteAdaptersSnapshot {
  adapters: SiteAdapterConfig[];
  overridePath: string;
  hasOverrides: boolean;
  overrideJson: string;
}

export interface GroupMediaAttachment {
  kind: "image" | "video" | "audio" | "document" | "file" | string;
  url: string;
  mimeType?: string | null;
  name?: string | null;
  localPath?: string | null;
  textPreview?: string | null;
  sizeBytes?: number | null;
  syncBlobSha256?: string | null;
}

export interface CachedMediaPayload {
  filename: string;
  mimeType: string;
  sizeBytes: number;
  dataBase64: string;
  textContent?: string | null;
}

export interface DirectApprovalOption {
  label: string;
  decision: string;
  destructive: boolean;
}

export interface DirectApprovalRequest {
  provider: string;
  approvalId: string;
  conversationId?: string | null;
  dispatchId?: string | null;
  displayHint?: string | null;
  messageRevision?: number | null;
  inputMode?: "password" | "text" | string | null;
  inputPlaceholder?: string | null;
  summary: string;
  options: DirectApprovalOption[];
}

export interface DirectUploadAttachment {
  name: string;
  mimeType: string;
  dataBase64: string;
  size: number;
  localPath?: string;
}

export interface PickedLocalAttachment {
  name: string;
  mimeType: string;
  size: number;
  isBinary: boolean;
  textContent?: string;
  dataBase64?: string;
  previewDataUrl?: string;
  localPath?: string;
}

export type AiNoteActionKind = "create" | "append" | "replace" | "delete" | "read";

export type AiNoteActionStatus =
  | "executed"
  | "pending_approval"
  | "rejected"
  | "undone"
  | "error";

export interface AiNoteActionRecord {
  id: string;
  kind: AiNoteActionKind;
  status: AiNoteActionStatus;
  noteId?: string | null;
  title: string;
  content?: string;
  tags?: string[];
  pinned?: boolean | null;
  summary?: string | null;
  error?: string | null;
}

export interface GroupChatMessage {
  id: string;
  role: "user" | "assistant" | string;
  sender: AccountKey | null;
  senderName: string;
  content: string;
  createdAtMs: number;
  status: GroupReplyStatus;
  targets: AccountKey[];
  error: string | null;
  stageLabel?: string | null;
  hopDepth?: number;
  autoRoutedChannel?: string | null;
  media?: GroupMediaAttachment[];
  pendingApproval?: DirectApprovalRequest | null;
  noteActions?: AiNoteActionRecord[];
  replyToId?: string | null;
  task?: {
    userMsgId: string;
    kind: "reply" | "a2a_relay" | "commander_plan" | "commander_worker" | "commander_summary";
    submissionUnconfirmed?: boolean;
    dotReceipt?: object;
    awaitDispatch?: boolean;
    hasDispatch?: boolean;
  };
}

export interface GroupChatRecord {
  id: string;
  name: string;
  members: AccountKey[];
  createdAtMs: number;
  messages: GroupChatMessage[];
  sharedContext: string;
  sharedSkills: GroupSharedSkill[];
  memberRoles: GroupMemberRole[];
  workflowMode?: GroupWorkflowMode;
  maxRelayHops?: number;
  commander?: AccountKey | null;
  threadBindings?: GroupThreadBinding[];
  crossMemberContext?: boolean;
}

export interface NoteRecord {
  id: string;
  title: string;
  content: string;
  tags?: string[];
  pinned: boolean;
  sourceLabel?: string | null;
  createdAtMs: number;
  updatedAtMs: number;
}

export interface CueDirectChatRecord {
  providerId?: ProviderId | null;
  accountUuid: string;
  threadUrl?: string | null;
  activeTopicId?: string | null;
  activeTopicTitle?: string | null;
  archivedTopics?: DirectChatTopic[];
  messages: GroupChatMessage[];
}

export interface AccountPageError {
  providerId: ProviderId;
  uuid: string;
  message: string;
}

export interface ManagerSnapshot {
  platform: string;
  providers: ProviderInfo[];
  accounts: AccountRecord[];
  selectedProviderId: ProviderId;
  activeAccount: AccountKey | null;
  switchingAccount: AccountKey | null;
  warmAccounts: AccountKey[];
  lastCommitted: AccountKey | null;
  pendingCleanup: AccountKey[];
  conflicts: ConflictItem[];
  notice: string | null;
  modalActive: boolean;
  settings: AppSettings;
  globalShortcutActive: boolean;
  globalShortcutError: string | null;
  groupChats: GroupChatRecord[];
  historyStarts?: Record<string, number>;
  activeGroupId: string | null;
  externalAgents: ExternalAgentRecord[];
  cueDirectChats?: CueDirectChatRecord[];
  proxyPools?: ProxyPool[];
  accountErrors?: AccountPageError[];
  cueBrowserWaitingUuid?: string | null;
  harkBrowserWaitingUuid?: string | null;
  dotBrowserWaitingUuid?: string | null;
  dotOauthAuthorizeUrl?: string | null;
  officialRelayUrl?: string | null;
  protocolCaptureEnabled?: boolean;
  customProviders?: CustomProviderRecord[];
  promptTemplates?: PromptTemplate[];
  notes?: NoteRecord[];
  selfHostedSyncStatus?: SelfHostedSyncStatus;
  localDeviceId?: string;
  localDeviceName?: string;
  remoteHosts?: RemoteHostPresence[];
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseNotes: string;
  pubDate: string | null;
  downloadUrl: string | null;
  sha256: string | null;
  filename: string | null;
  size: number | null;
  releasePageUrl: string;
}

export interface UpdateProgressEvent {
  stage: string;
  downloaded: number;
  total: number | null;
  percent: number | null;
  message: string;
}

export interface InstallUpdateOutcome {
  status: string;
  message: string;
}

export interface DownloadNoticeEvent {
  id: number;
  filename: string;
  status: "started" | "completed" | "failed";
  error?: string | null;
}

export interface ExportSyncBundleResponse {
  filename: string;
  savedPath: string | null;
  downloadId: number | null;
  bundleJson: string;
  accountCount: number;
  cookieAccountCount: number;
}

export interface SyncImportSummary {
  addedAccounts: number;
  updatedAccounts: number;
  importedCookieAccounts: number;
  skippedCookieAccounts: number;
  mergedGroups: number;
  mergedExternalAgents: number;
  mergedProxyPools?: number;
}

export interface ImportSyncBundleResponse {
  snapshot: ManagerSnapshot;
  summary: SyncImportSummary;
}

export interface LanSyncShareInfo {
  mode?: "lan" | "relay";
  relayUrl?: string | null;
  address: string;
  passphrase: string;
  syncUri: string;
  qrSvg: string;
  expiresAtMs: number;
  maxDownloads: number;
  accountCount: number;
  cookieAccountCount: number;
}

export interface ScanQrResult {
  content: string;
  cancelled: boolean;
}

export interface CloudSyncTestResult {
  ok: boolean;
  remoteUrl: string;
  fileExists: boolean;
  resolvedGistId?: string | null;
  message: string;
}

export interface CloudSyncPushResult {
  remoteUrl: string;
  resolvedGistId?: string | null;
  accountCount: number;
  cookieAccountCount: number;
  sizeBytes: number;
}

export interface CloudSyncConfigQrResult {
  configUri: string;
  qrSvg: string;
}

export interface WebDavTestResult {
  ok: boolean;
  remoteUrl: string;
  fileExists: boolean;
  message: string;
}

export interface WebDavPushResult {
  remoteUrl: string;
  accountCount: number;
  cookieAccountCount: number;
  sizeBytes: number;
}

export interface CommunityQrInfo {
  title: string;
  subtitle: string;
  qrDataUrl: string | null;
  wechatQrDataUrl: string | null;
  wechatId: string;
  telegramUrl: string;
  groupTip: string;
  githubUrl: string;
  updatedAt: string | null;
  source: string;
}
