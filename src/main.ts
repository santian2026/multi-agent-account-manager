/// <reference types="vite/client" />
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { escapeHtml, getLanguage, setLanguage, t, tBackend, tHtml } from "./i18n";

function localizeProviderName(prov: Pick<ProviderInfo, "name"> | null | undefined): string {
  const raw = prov?.name ?? "";
  return raw ? t(raw) : "";
}

function localizeProviderShortName(prov: Pick<ProviderInfo, "shortName"> | null | undefined): string {
  const raw = prov?.shortName ?? "";
  return raw ? t(raw) : "";
}

function localizeAccountAlias(alias: string | null | undefined): string {
  const clean = (alias ?? "").trim();
  return clean === "已登录账号" ? t("已登录账号") : (alias ?? "");
}
import "./styles.css";
import {
  attachLiquidLens,
  animateModalMorphClose,
  animateModalMorphOpen,
  ensureGooFilter,
  isLiquidPerfMode,
} from "./liquid_glass";
import {
  closeActiveExtensionModal,
  collectExtensionPreservedInputIds,
  findDesktopExtensionTab,
  getDesktopExtensions,
  getDesktopExtensionTabs,
  hasActiveExtensionModal,
  type DesktopExtensionContext,
} from "./extensions";
import type {
  AccountKey,
  AccountRecord,
  AiReplyNotificationPayload,
  AppearanceConfig,
  AppearanceDensity,
  BrowserBridgeStatus,
  BrowserBridgeUpdateResponse,
  CachedMediaPayload,
  CommunityQrInfo,
  ComputerUseApprovalMode,
  CueDirectChatRecord,
  CustomProviderRecord,
  DesktopControlProgressPayload,
  DesktopPermissionStatus,
  DirectChatTopic,
  DirectUploadAttachment,
  DispatchBridgeConfig,
  DispatchBridgeStatus,
  DispatchSaveResponse,
  DownloadNoticeEvent,
  ExternalAgentKind,
  ExternalAgentRecord,
  ExportSyncBundleResponse,
  GroupChatMessage,
  GroupChatRecord,
  GroupMemberRole,
  GroupSharedSkill,
  GroupWorkflowMode,
  ImChannelConfig,
  ImChannelKind,
  ImChannelReplyMode,
  ImChannelRuntimeStatus,
  ImChannelSaveResponse,
  ImChannelTargetKind,
  ImWechatQrPollResult,
  ImWechatQrStartResult,
  ImportSyncBundleResponse,
  InstallUpdateOutcome,
  CloudSyncConfigQrResult,
  CloudSyncProvider,
  CloudSyncPushResult,
  CloudSyncTestResult,
  LanSyncShareInfo,
  ManagerSnapshot,
  NotificationClickTarget,
  PromptTemplate,
  LocalMcpStatus,
  McpServerConfig,
  McpToolTestResult,
  McpTransportKind,
  PickedLocalAttachment,
  ProviderId,
  ProviderInfo,
  ProxyPool,
  ProxyTestResult,
  QuotaDetail,
  ScanQrResult,
  SelfHostedDeviceInfo,
  SiteAdaptersSnapshot,
  SubscriptionNode,
  SyncImportSummary,
  ThemeMode,
  UpdateCheckResult,
  UpdateProgressEvent,
} from "./types";

type AccountDraft = {
  draft: string;
  proxyDraft: string;
  proxyViaRelayDraft?: boolean;
  proxyPoolIdDraft: string;
  proxyPoolNodeIdDraft: string;
  timezoneDraft: string;
  cookieDraft?: string;
  cookieImporting?: boolean;
  error?: string;
  saving?: boolean;
  proxyTesting?: boolean;
  proxyRotating?: boolean;
  proxyTestResult?: ProxyTestResult | null;
  confirmClear?: boolean;
  lightweightChat?: boolean;
};

const TIMEZONE_PRESETS: Array<{ label: string; value: string }> = [
  { label: "跟随系统", value: "" },
  { label: "纽约", value: "America/New_York" },
  { label: "洛杉矶", value: "America/Los_Angeles" },
  { label: "伦敦", value: "Europe/London" },
  { label: "东京", value: "Asia/Tokyo" },
  { label: "新加坡", value: "Asia/Singapore" },
  { label: "上海", value: "Asia/Shanghai" },
  { label: "UTC", value: "UTC" },
];

type ProxyPoolNodeTestResult = {
  nodeId?: string;
  proxy: string;
  ok: boolean;
  latencyMs: number;
  message: string;
};

type ProxyPoolSubLatency = {
  ok: boolean;
  latencyMs: number;
  message: string;
};

type AccountProxyHealthResult = {
  providerId: ProviderId;
  uuid: string;
  configured: boolean;
  ok: boolean;
  latencyMs: number | null;
  message: string;
  routeLabel?: string;
};

const proxyHealthMap = new Map<string, AccountProxyHealthResult>();
let proxyHealthInFlight = false;

function proxyHealthKey(providerId: ProviderId, uuid: string): string {
  return `${providerId}:${uuid}`;
}

function resolvePoolNodeDisplayName(pool: ProxyPool, nodeId: string | null | undefined): string | null {
  const clean = (nodeId ?? "").trim();
  if (!clean) return null;
  if (clean.startsWith("manual:")) {
    return clean.slice("manual:".length);
  }
  const found = (pool.subscriptionNodes ?? []).find((n) => n.enabled && n.id === clean);
  return found ? found.name : null;
}

function resolveAccountPoolSummary(
  snapshot: ManagerSnapshot,
  acc: AccountRecord
): { poolName: string; pinnedNodeName: string | null } | null {
  if (!acc.proxyPoolId) return null;
  const pool = (snapshot.proxyPools ?? []).find((pl) => pl.id === acc.proxyPoolId);
  if (!pool) return null;
  return {
    poolName: pool.name,
    pinnedNodeName: resolvePoolNodeDisplayName(pool, acc.proxyPoolNodeId),
  };
}

function resolveProxyPoolTestProviderId(
  selected: AccountKey[],
  fallback: ProviderId,
  isSubTab: boolean,
  providers: ProviderInfo[]
): ProviderId {
  if (selected.length > 0) {
    const overseas = selected.find((a) => a.providerId !== "xiaodou");
    return overseas ? overseas.providerId : selected[0].providerId;
  }
  if (isSubTab && fallback === "xiaodou") {
    const overseasProvider = providers.find((p) => p.id !== "xiaodou");
    return overseasProvider ? overseasProvider.id : fallback;
  }
  return fallback;
}

async function refreshProxyHealth(providerId: ProviderId): Promise<void> {
  if (proxyHealthInFlight) return;
  proxyHealthInFlight = true;
  try {
    const list = await invoke<AccountProxyHealthResult[]>("check_accounts_proxy_health", {
      providerId,
    });
    for (const item of list) {
      proxyHealthMap.set(proxyHealthKey(item.providerId, item.uuid), item);
    }
    if (modal.kind === "none") {
      rerenderPreservingScroll();
    }
  } catch {
  } finally {
    proxyHealthInFlight = false;
  }
}

const ICON_PROXY_STATUS = `<svg viewBox="0 0 16 16" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M2.3 8h11.4"/><path d="M8 2a8.6 8.6 0 0 1 2.4 6A8.6 8.6 0 0 1 8 14a8.6 8.6 0 0 1-2.4-6A8.6 8.6 0 0 1 8 2z"/></svg>`;

type SettingsTab = "general" | "appearance" | "automation" | "notifications" | "integrations" | "network";

type ModalMode =
  | { kind: "none" }
  | ({ kind: "add"; providerId: ProviderId } & AccountDraft)
  | ({ kind: "rename"; account: AccountRecord } & AccountDraft)
  | { kind: "remove"; account: AccountRecord }
  | {
      kind: "proxy-pool";
      poolId: string | null;
      createOnly?: boolean;
      nameDraft: string;
      proxiesDraft: string;
      timezoneDraft: string;
      bypassTunDraft: boolean;
      dynamicRotatingDraft: boolean;
      selectedAccounts: AccountKey[];
      sourceTab: "sub" | "manual";
      subUrlDraft: string;
      subFilterDraft: string;
      subNodes: SubscriptionNode[];
      subFetching?: boolean;
      subError?: string;
      subTestMap?: Record<string, ProxyPoolSubLatency>;
      testing?: boolean;
      testResults?: ProxyPoolNodeTestResult[];
      saving?: boolean;
      error?: string;
      relayEnabledDraft: boolean;
      relayPoolIdDraft: string;
      relayNodeIdDraft: string;
      relayManualUrlDraft: string;
      relayBypassTunDraft: boolean;
      relayEnableIpv6Draft: boolean;
      relaySaving?: boolean;
      relayError?: string;
      relaySavedMsg?: string;
    }
  | {
      kind: "group";
      group?: GroupChatRecord;
      nameDraft: string;
      selectedMembers: AccountKey[];
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "group-knowledge";
      group: GroupChatRecord;
      tab: "context" | "skills" | "roles" | "adapters";
      contextDraft: string;
      skillsDraft: GroupSharedSkill[];
      rolesDraft: GroupMemberRole[];
      skillNameDraft: string;
      skillDescDraft: string;
      skillContentDraft: string;
      editingSkillId: string | null;
      adaptersSnap?: SiteAdaptersSnapshot | null;
      adaptersJsonDraft: string;
      adaptersLoaded?: boolean;
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "brain";
      tab: "model" | "computer" | "mcp";
      nameDraft: string;
      baseUrlDraft: string;
      apiKeyDraft: string;
      modelDraft: string;
      providerPresetDraft: string;
      supportsVisionDraft: boolean;
      fetchedModels: string[];
      fetchingModels?: boolean;
      cuEnabledDraft: boolean;
      cuApprovalModeDraft: ComputerUseApprovalMode;
      cuMaxStepsDraft: number;
      cuBlocklistDraft: string;
      cuAllowRemoteControlDraft: boolean;
      localBrainIdDraft: string;
      cuPerms?: DesktopPermissionStatus | null;
      localMcpEnabledDraft: boolean;
      localMcpPortDraft: number;
      localMcpStatus?: LocalMcpStatus | null;
      mcpNameDraft: string;
      mcpTransportDraft: McpTransportKind;
      mcpCommandDraft: string;
      mcpArgsDraft: string;
      mcpUrlDraft: string;
      mcpTokenDraft: string;
      mcpTestingId?: string | null;
      mcpTestResults: Record<string, McpToolTestResult>;
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "external-agents";
      editingId: string | null;
      formKind: ExternalAgentKind;
      nameDraft: string;
      baseUrlDraft: string;
      apiKeyDraft: string;
      modelDraft: string;
      commandDraft: string;
      argsDraft: string;
      workdirDraft: string;
      providerPresetDraft: string;
      supportsVisionDraft: boolean;
      enableComputerUseDraft: boolean;
      fetchedModels: string[];
      fetchingModels?: boolean;
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "chat-filter-config";
      orderDraft: string[];
      hiddenDraft: string[];
    }
  | { kind: "delete-group"; group: GroupChatRecord }
  | { kind: "notes-mobile"; query: string }
  | {
      kind: "note-editor";
      noteId: string | null;
      titleDraft: string;
      contentDraft: string;
      tagsDraft: string;
      pinnedDraft: boolean;
      sourceLabelDraft: string | null;
      previewMode: boolean;
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "note-picker";
      target: "direct" | "group";
      query: string;
    }
  | {
      kind: "settings";
      tab: SettingsTab;
      minimizeToTray: boolean;
      globalShortcut: string;
      autoApprove: boolean;
      isolateSameProxyKeepAlive: boolean;
      maxWarmDesktopViews: number;
      idleReclaimMins: number;
      silentSyncIntervalMins: number;
      enableProtocolTransport: boolean;
      uiZoomPercent: number;
      downloadDirectory: string;
      pickingDownloadDirectory?: boolean;
      replyNotificationEnabled: boolean;
      replySoundEnabled: boolean;
      replySoundPreset: string;
      replySoundVolume: number;
      replySoundCustomName: string | null;
      replySoundCustomDataUrl: string | null;
      clearReplySoundCustom: boolean;
      notifyOnlyWhenBackground: boolean;
      bridgeEnabled: boolean;
      bridgePort: number;
      bridgeMaxSteps: number;
      bridgeRequireApproval: boolean;
      bridgeStatus?: BrowserBridgeStatus | null;
      bridgeSaving?: boolean;
      bridgeMessage?: string | null;
      imStatuses?: ImChannelRuntimeStatus[];
      dispatchStatus?: DispatchBridgeStatus | null;
      dispatchDraft?: DispatchBridgeConfig | null;
      dispatchSaving?: boolean;
      dispatchMessage?: string | null;
      imEditing?: ImChannelConfig | null;
      imSaving?: boolean;
      imMessage?: string | null;
      imWechatQr?: ImWechatQrStartResult | null;
      imWechatQrStatus?: string | null;
      imWechatQrPolling?: boolean;
      error?: string;
      saving?: boolean;
    }
  | {
      kind: "sync";
      tab: "lan" | "webdav" | "file";
      includeProxy: boolean;
      selectedAccountKeys: string[];
      accountPickerExpanded: boolean;
      relayEnabled: boolean;
      relayUrlDraft: string;
      lanSharePassDraft: string;
      lanShareInfo?: LanSyncShareInfo | null;
      lanShareBusy?: boolean;
      lanPullAddrDraft: string;
      lanPullPassDraft: string;
      lanPullBusy?: boolean;
      lanScanBusy?: boolean;
      cloudProvider: CloudSyncProvider;
      cloudDraftsByProvider?: Partial<
        Record<
          CloudSyncProvider,
          {
            url: string;
            username: string;
            password: string;
            filename: string;
            authHeaderName: string;
            authToken: string;
            gistId: string;
            slotId: string;
          }
        >
      >;
      webdavUrlDraft: string;
      webdavUserDraft: string;
      webdavPassDraft: string;
      webdavFilenameDraft: string;
      cloudAuthHeaderDraft: string;
      cloudAuthTokenDraft: string;
      cloudGistIdDraft: string;
      cloudSlotIdDraft: string;
      webdavSyncPassDraft: string;
      webdavAutoEnabled: boolean;
      webdavAutoPullStartup: boolean;
      cloudAutoPushOnAuth: boolean;
      cloudAutoPullOnResume: boolean;
      webdavAutoIntervalMins: number;
      webdavAutoIncludeProxy: boolean;
      selfHostedAuthMode: "login" | "register";
      selfHostedPassDraft: string;
      selfHostedInviteDraft: string;
      selfHostedRealtimeEnabled: boolean;
      selfHostedAuthBusy?: boolean;
      selfHostedPullEventsBusy?: boolean;
      selfHostedDevicesBusy?: boolean;
      selfHostedDevicesOpen?: boolean;
      selfHostedDevices?: SelfHostedDeviceInfo[] | null;
      selfHostedRevokingId?: string | null;
      selfHostedLogoutBusy?: boolean;
      webdavTestBusy?: boolean;
      webdavPushBusy?: boolean;
      webdavPullBusy?: boolean;
      webdavAutoSaving?: boolean;
      cloudConfigQr?: CloudSyncConfigQrResult | null;
      cloudConfigQrBusy?: boolean;
      cloudConfigImportDraft: string;
      cloudConfigImportBusy?: boolean;
      webdavHint?: string;
      fileExportPassDraft: string;
      fileExportResult?: ExportSyncBundleResponse | null;
      fileExportBusy?: boolean;
      fileImportJsonDraft: string;
      fileImportFileName?: string;
      fileImportPassDraft: string;
      fileImportBusy?: boolean;
      importSummary?: SyncImportSummary | null;
      copyHint?: string;
      error?: string;
    }
  | { kind: "update" }
  | { kind: "community"; loading: boolean; data: CommunityQrInfo | null; error?: string }
  | { kind: "sponsor" }
  | { kind: "cue-auth"; providerId?: ProviderId; uuid: string }
  | {
      kind: "custom-provider";
      nameDraft: string;
      shortNameDraft: string;
      entryUrlDraft: string;
      allowedHostsDraft: string;
      saving?: boolean;
      error?: string;
    }
  | {
      kind: "prompt-templates";
      editingId: string | null;
      shortcutDraft: string;
      titleDraft: string;
      contentDraft: string;
      saving?: boolean;
      error?: string;
    }
  | {
      kind: "dashboard";
      providerFilter: string;
      statusFilter: "all" | "alerts" | "available";
      refreshingAll?: boolean;
    }
  | {
      kind: "media-preview";
      mediaKind: "image" | "video" | "audio" | "document" | "file";
      url: string;
      localPath?: string | null;
      mimeType?: string | null;
      name: string;
      textPreview?: string | null;
      sizeBytes?: number | null;
      loading?: boolean;
      loadedText?: string | null;
      loadedBlobUrl?: string | null;
      pdfPages?: string[] | null;
      pdfPageCount?: number | null;
      error?: string | null;
    }
  | {
      kind: "command-palette";
      query: string;
    };

const groupApprovalInputDrafts: Record<string, string> = {};
const mediaObjectUrlCache = new Map<string, string>();
const mediaLoadingPromises = new Map<string, Promise<CachedMediaPayload>>();
const mediaImageDimensions = new Map<string, { width: number; height: number }>();
const pdfPreviewPagesCache = new Map<string, { pageCount: number; pages: string[] }>();
const pdfPreviewLoadingPromises = new Map<string, Promise<{ pageCount: number; pages: string[] }>>();
let pdfWorkerConfigured = false;

function isSafeExternalHttpUrl(raw: string): boolean {
  return /^https?:\/\//i.test(raw.trim());
}

function base64ToUint8Array(dataBase64: string): Uint8Array {
  const binStr = atob(dataBase64);
  const bytes = new Uint8Array(binStr.length);
  for (let i = 0; i < binStr.length; i += 1) {
    bytes[i] = binStr.charCodeAt(i);
  }
  return bytes;
}

async function renderPdfPagesFromBytes(
  cacheKey: string,
  bytes: Uint8Array
): Promise<{ pageCount: number; pages: string[] }> {
  const cached = pdfPreviewPagesCache.get(cacheKey);
  if (cached) {
    setPdfPreviewCached(cacheKey, cached);
    return cached;
  }
  const inflight = pdfPreviewLoadingPromises.get(cacheKey);
  if (inflight) return inflight;

  const taskPromise = (async () => {
    const [pdfjs, workerMod] = await Promise.all([
      import("pdfjs-dist"),
      import("pdfjs-dist/build/pdf.worker.min.mjs?url"),
    ]);
    if (!pdfWorkerConfigured) {
      pdfjs.GlobalWorkerOptions.workerSrc = workerMod.default;
      pdfWorkerConfigured = true;
    }
    const loadingTask = pdfjs.getDocument({ data: bytes });
    const pages: string[] = [];
    try {
      const pdf = await loadingTask.promise;
      const pageCount = pdf.numPages;
      const limit = Math.min(pageCount, 30);
      for (let pageNum = 1; pageNum <= limit; pageNum += 1) {
        const page = await pdf.getPage(pageNum);
        try {
          const baseVp = page.getViewport({ scale: 1 });
          const scale = Math.min(2.2, Math.max(1.5, 1100 / Math.max(baseVp.width, 1)));
          const viewport = page.getViewport({ scale });
          const canvas = document.createElement("canvas");
          canvas.width = Math.max(1, Math.round(viewport.width));
          canvas.height = Math.max(1, Math.round(viewport.height));
          await page.render({ canvas, viewport }).promise;
          const pageUrl = await new Promise<string>((resolve) => {
            canvas.toBlob(
              (blob) => {
                resolve(blob ? URL.createObjectURL(blob) : canvas.toDataURL("image/png"));
              },
              "image/png"
            );
          });
          pages.push(pageUrl);
        } finally {
          page.cleanup();
        }
      }
      const result = { pageCount, pages };
      setPdfPreviewCached(cacheKey, result);
      return result;
    } catch (err) {
      for (const p of pages) {
        if (p.startsWith("blob:")) URL.revokeObjectURL(p);
      }
      throw err;
    } finally {
      await loadingTask.destroy().catch(() => {});
    }
  })().finally(() => {
    pdfPreviewLoadingPromises.delete(cacheKey);
  });

  pdfPreviewLoadingPromises.set(cacheKey, taskPromise);
  return taskPromise;
}

async function renderPdfPagesFromBase64(
  cacheKey: string,
  dataBase64: string
): Promise<{ pageCount: number; pages: string[] }> {
  const cached = pdfPreviewPagesCache.get(cacheKey);
  if (cached) return cached;
  return renderPdfPagesFromBytes(cacheKey, base64ToUint8Array(dataBase64));
}

async function renderPdfPagesFromUrl(
  url: string
): Promise<{ pageCount: number; pages: string[] }> {
  const cached = pdfPreviewPagesCache.get(url);
  if (cached) return cached;
  if (url.startsWith("data:")) {
    const commaIdx = url.indexOf(",");
    if (commaIdx > 0 && url.slice(0, commaIdx).includes(";base64")) {
      return renderPdfPagesFromBase64(url, url.slice(commaIdx + 1));
    }
  }
  const resp = await fetch(url);
  const buf = await resp.arrayBuffer();
  return renderPdfPagesFromBytes(url, new Uint8Array(buf));
}

function computeMediaImgDisplaySize(
  naturalWidth: number,
  naturalHeight: number
): { width: number; height: number } {
  if (!naturalWidth || !naturalHeight || naturalWidth <= 0 || naturalHeight <= 0) {
    return { width: 260, height: 180 };
  }
  const scale = Math.min(260 / naturalWidth, 220 / naturalHeight, 1);
  return {
    width: Math.max(1, Math.round(naturalWidth * scale)),
    height: Math.max(1, Math.round(naturalHeight * scale)),
  };
}

function fetchCachedMediaPayload(cacheFile: string): Promise<CachedMediaPayload> {
  const existing = mediaLoadingPromises.get(cacheFile);
  if (existing) return existing;
  const p = invoke<CachedMediaPayload>("load_cached_media", { cacheFile }).finally(() => {
    mediaLoadingPromises.delete(cacheFile);
  });
  mediaLoadingPromises.set(cacheFile, p);
  return p;
}

async function rebuildAttachmentsFromMessageMedia(
  media?: GroupChatMessage["media"]
): Promise<DirectUploadAttachment[]> {
  if (!media || media.length === 0) return [];
  const out: DirectUploadAttachment[] = [];
  for (const m of media) {
    if (m.textPreview?.startsWith("本地大文件路径：")) {
      const absPath = m.textPreview.slice("本地大文件路径：".length).trim();
      if (absPath) {
        out.push({
          name: m.name?.trim() || "attachment",
          mimeType: m.mimeType || "application/octet-stream",
          dataBase64: "",
          size: m.sizeBytes ?? 0,
          localPath: absPath,
        });
        continue;
      }
    }
    if (m.localPath) {
      const payload = await fetchCachedMediaPayload(m.localPath);
      if (payload.dataBase64) {
        out.push({
          name: m.name?.trim() || payload.filename || "attachment",
          mimeType: payload.mimeType || m.mimeType || "application/octet-stream",
          dataBase64: payload.dataBase64,
          size: payload.sizeBytes || m.sizeBytes || Math.floor((payload.dataBase64.length * 3) / 4),
        });
      }
      continue;
    }
    if (m.url.startsWith("data:")) {
      const comma = m.url.indexOf(",");
      if (comma > 5) {
        const meta = m.url.slice(5, comma);
        const mime = meta.split(";")[0]?.trim() || m.mimeType || "application/octet-stream";
        const b64 = m.url.slice(comma + 1).trim();
        if (b64) {
          out.push({
            name: m.name?.trim() || "attachment",
            mimeType: mime,
            dataBase64: b64,
            size: m.sizeBytes ?? Math.floor((b64.length * 3) / 4),
          });
        }
      }
    }
  }
  return out;
}

function setMediaObjectUrlCached(cacheFile: string, blobUrl: string): void {
  if (mediaObjectUrlCache.has(cacheFile)) {
    mediaObjectUrlCache.delete(cacheFile);
  }
  mediaObjectUrlCache.set(cacheFile, blobUrl);
  if (mediaObjectUrlCache.size <= 60) return;

  const activeCacheFiles = new Set<string>();
  document.querySelectorAll<HTMLElement>("[data-cache-file]").forEach((el) => {
    const cf = el.dataset.cacheFile;
    if (cf) activeCacheFiles.add(cf);
  });
  if (modal.kind === "media-preview" && modal.localPath) {
    activeCacheFiles.add(modal.localPath);
  }
  for (const [k, url] of mediaObjectUrlCache) {
    if (mediaObjectUrlCache.size <= 60) break;
    if (k === cacheFile || activeCacheFiles.has(k)) continue;
    mediaObjectUrlCache.delete(k);
    URL.revokeObjectURL(url);
  }
}

function setPdfPreviewCached(
  cacheKey: string,
  value: { pageCount: number; pages: string[] }
): void {
  if (pdfPreviewPagesCache.has(cacheKey)) {
    pdfPreviewPagesCache.delete(cacheKey);
  }
  pdfPreviewPagesCache.set(cacheKey, value);
  if (pdfPreviewPagesCache.size <= 12) return;

  const activeKey =
    modal.kind === "media-preview" ? modal.localPath || modal.url : "";
  for (const [k, entry] of pdfPreviewPagesCache) {
    if (pdfPreviewPagesCache.size <= 12) break;
    if (k === cacheKey || k === activeKey) continue;
    pdfPreviewPagesCache.delete(k);
    for (const pageUrl of entry.pages) {
      if (pageUrl.startsWith("blob:")) {
        URL.revokeObjectURL(pageUrl);
      }
    }
  }
}

async function getOrCreateMediaBlobUrl(cacheFile: string): Promise<string> {
  const cached = mediaObjectUrlCache.get(cacheFile);
  if (cached) {
    setMediaObjectUrlCached(cacheFile, cached);
    return cached;
  }
  const payload = await fetchCachedMediaPayload(cacheFile);
  const binStr = atob(payload.dataBase64);
  const bytes = new Uint8Array(binStr.length);
  for (let i = 0; i < binStr.length; i += 1) {
    bytes[i] = binStr.charCodeAt(i);
  }
  const blob = new Blob([bytes], { type: payload.mimeType || "application/octet-stream" });
  const blobUrl = URL.createObjectURL(blob);
  setMediaObjectUrlCached(cacheFile, blobUrl);
  return blobUrl;
}

function hydrateCachedMediaElements(): void {
  document.querySelectorAll<HTMLElement>("[data-cache-file]").forEach((el) => {
    const cacheFile = el.dataset.cacheFile;
    if (!cacheFile) return;
    if (
      (el instanceof HTMLImageElement ||
        el instanceof HTMLVideoElement ||
        el instanceof HTMLAudioElement) &&
      !el.getAttribute("src")
    ) {
      const readyUrl = mediaObjectUrlCache.get(cacheFile);
      if (readyUrl) {
        el.src = readyUrl;
        return;
      }
      if (el.dataset.cacheLoading === "1") return;
      el.dataset.cacheLoading = "1";
      void getOrCreateMediaBlobUrl(cacheFile)
        .then((blobUrl) => {
          if (el.isConnected) {
            el.src = blobUrl;
          }
        })
        .catch((err) => {
          console.warn("[media-cache] hydrate failed:", cacheFile, err);
        })
        .finally(() => {
          if (el.isConnected) {
            delete el.dataset.cacheLoading;
          }
        });
    }
  });
}

function formatFileBytes(bytes?: number | null): string {
  if (!bytes || bytes <= 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function mediaFileExtBadge(item: { name?: string | null; url: string; mimeType?: string | null; kind: string }): string {
  const raw = (item.name || item.url.split("?")[0] || "").trim();
  const dot = raw.lastIndexOf(".");
  if (dot >= 0 && dot < raw.length - 1 && raw.length - dot <= 10) {
    return raw.slice(dot + 1).toUpperCase();
  }
  const mime = (item.mimeType || "").toLowerCase();
  if (mime.includes("pdf")) return "PDF";
  if (mime.includes("json")) return "JSON";
  if (mime.includes("markdown")) return "MD";
  if (mime.includes("csv")) return "CSV";
  if (mime.startsWith("text/")) return "TXT";
  return item.kind === "document" ? "DOC" : "FILE";
}

function isMediaPreviewableDoc(item: {
  textPreview?: string | null;
  mimeType?: string | null;
  name?: string | null;
  url: string;
}): boolean {
  if (item.textPreview) return true;
  const mime = (item.mimeType || "").toLowerCase();
  if (
    mime.startsWith("text/") ||
    mime.includes("pdf") ||
    mime.includes("json") ||
    mime.includes("xml") ||
    mime.includes("yaml") ||
    mime.includes("csv")
  ) {
    return true;
  }
  const probe = `${item.name || ""} ${item.url.split(/[?#]/)[0] || ""}`.toLowerCase();
  return /\.(txt|md|markdown|pdf|csv|tsv|json|xml|ya?ml|log|html?|py|rs|tsx?|jsx?|css|sql|sh|toml|ini|conf)$/.test(
    probe
  );
}

type DirectDraftAttachment = {
  name: string;
  mimeType: string;
  size: number;
  isBinary: boolean;
  textContent?: string;
  dataBase64?: string;
  previewDataUrl?: string;
  localPath?: string;
};

function inferImageMimeFromName(name: string): string | null {
  const dot = name.lastIndexOf(".");
  if (dot < 0) return null;
  const ext = name.slice(dot + 1).trim().toLowerCase();
  const map: Record<string, string> = {
    png: "image/png",
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    gif: "image/gif",
    webp: "image/webp",
    bmp: "image/bmp",
    svg: "image/svg+xml",
    avif: "image/avif",
    ico: "image/x-icon",
    heic: "image/heic",
    heif: "image/heif",
  };
  return map[ext] ?? null;
}

function extractClipboardFiles(cd: DataTransfer | null): File[] {
  if (!cd) return [];
  const raw: File[] = [];
  if (cd.items?.length) {
    for (const item of Array.from(cd.items)) {
      if (item.kind === "file") {
        const f = item.getAsFile();
        if (f) raw.push(f);
      }
    }
  }
  if (raw.length === 0 && cd.files?.length) {
    raw.push(...Array.from(cd.files));
  }
  return raw.map((f, idx) => {
    if (f.name && f.name.trim()) return f;
    const ext = (f.type.split("/")[1] || "png").split(";")[0].trim() || "png";
    return new File([f], `pasted-${Date.now()}-${idx}.${ext}`, {
      type: f.type || "image/png",
    });
  });
}

function readFileAsBase64(file: File): Promise<{ dataUrl: string; base64: string }> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = typeof reader.result === "string" ? reader.result : "";
      const comma = dataUrl.indexOf(",");
      resolve({
        dataUrl,
        base64: comma >= 0 ? dataUrl.slice(comma + 1) : "",
      });
    };
    reader.onerror = () => reject(reader.error ?? new Error("read_failed"));
    reader.readAsDataURL(file);
  });
}

function utf8ToBase64(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  return btoa(binary);
}

function autoResizeComposerTextarea(el: HTMLTextAreaElement | null): void {
  if (!el) return;
  el.style.height = "auto";
  const next = Math.min(Math.max(el.scrollHeight, 36), 132);
  el.style.height = `${next}px`;
}

function renderComposerAttachTray(files: DirectDraftAttachment[], removeAttr: string): string {
  if (!files || files.length === 0) return "";
  const cards = files
    .map((f, idx) => {
      if (f.previewDataUrl) {
        return `
          <div class="composer-attach-img-card">
            <img
              class="composer-attach-img-thumb"
              src="${escapeHtml(f.previewDataUrl)}"
              alt="${escapeHtml(f.name)}"
              title="${escapeHtml(f.name)}"
              data-media-preview-btn="1"
              data-media-kind="image"
              data-media-url="${escapeHtml(f.previewDataUrl)}"
              data-media-mime="${escapeHtml(f.mimeType)}"
              data-media-name="${escapeHtml(f.name)}"
            />
            <button class="composer-attach-del" ${removeAttr}="${idx}" type="button" aria-label="${tHtml("移除附件")}">×</button>
          </div>
        `;
      }
      const extBadge = mediaFileExtBadge({
        name: f.name,
        url: f.name,
        mimeType: f.mimeType,
        kind: f.isBinary ? "file" : "document",
      });
      const sizeText = formatFileBytes(f.size);
      const sizeLabel =
        f.localPath && !f.dataBase64
          ? `${sizeText ? `${sizeText} · ` : ""}${t("路径")}`
          : sizeText;
      return `
        <div class="composer-attach-file-card" title="${escapeHtml(f.localPath || f.name)}">
          <span class="composer-attach-file-ext">${escapeHtml(extBadge)}</span>
          <div class="composer-attach-file-meta">
            <span class="composer-attach-file-name">${escapeHtml(f.name)}</span>
            ${sizeLabel ? `<span class="composer-attach-file-size">${escapeHtml(sizeLabel)}</span>` : ""}
          </div>
          <button class="composer-attach-del" ${removeAttr}="${idx}" type="button" aria-label="${tHtml("移除附件")}">×</button>
        </div>
      `;
    })
    .join("");
  return `<div class="composer-attach-tray">${cards}</div>`;
}

function renderMessageMediaHtml(
  mediaItems: Array<{
    kind: string;
    url: string;
    mimeType?: string | null;
    name?: string | null;
    localPath?: string | null;
    textPreview?: string | null;
    sizeBytes?: number | null;
  }>
): string {
  if (!mediaItems || mediaItems.length === 0) return "";
  const cards = mediaItems
    .map((m) => {
      const displayName = m.name?.trim() || t("附件");
      const safeName = escapeHtml(displayName);
      const safeUrl = escapeHtml(m.url);
      const safeCache = m.localPath ? escapeHtml(m.localPath) : "";
      const safeMime = m.mimeType ? escapeHtml(m.mimeType) : "";
      const safePreview = m.textPreview ? escapeHtml(m.textPreview) : "";
      const sizeStr = formatFileBytes(m.sizeBytes);
      const readyBlob = m.localPath ? mediaObjectUrlCache.get(m.localPath) ?? "" : "";
      const imgSrc = readyBlob || m.url;
      const dimKey = m.localPath || m.url;
      const cachedDim = dimKey ? mediaImageDimensions.get(dimKey) : undefined;
      const dimAttrs = cachedDim
        ? ` width="${cachedDim.width}" height="${cachedDim.height}" style="width:${cachedDim.width}px;height:${cachedDim.height}px"`
        : "";

      if (m.kind === "image") {
        const imgTag = m.localPath
          ? `<img class="group-media-img" ${imgSrc ? `src="${escapeHtml(imgSrc)}"` : ""} data-cache-file="${safeCache}" data-dim-key="${escapeHtml(dimKey)}"${dimAttrs} alt="${escapeHtml(m.name || t("生成图片"))}" />`
          : `<img class="group-media-img" src="${safeUrl}" data-dim-key="${escapeHtml(dimKey)}"${dimAttrs} alt="${escapeHtml(m.name || t("生成图片"))}" />`;
        return `
          <div class="group-media-thumb-wrap">
            <button
              class="group-media-img-btn"
              type="button"
              data-media-preview-btn="1"
              data-media-kind="image"
              data-media-url="${safeUrl}"
              data-media-cache="${safeCache}"
              data-media-mime="${safeMime}"
              data-media-name="${safeName}"
              title="${escapeHtml(m.name || t("点击查看大图"))}"
            >${imgTag}</button>
            ${
              m.localPath
                ? `<div class="group-media-doc-ops"><button class="mini-link-btn" data-media-save-cache="${safeCache}" data-media-save-name="${safeName}" type="button">${tHtml("保存")}</button></div>`
                : ""
            }
          </div>
        `;
      }

      if (m.kind === "video") {
        const srcAttr = m.localPath
          ? `${readyBlob ? `src="${escapeHtml(readyBlob)}" ` : ""}data-cache-file="${safeCache}"`
          : `src="${safeUrl}"`;
        return `
          <div class="group-media-video-wrap">
            <video class="group-media-video" ${srcAttr} controls preload="metadata"></video>
            <div class="group-media-doc-ops">
              ${m.localPath ? `<button class="mini-btn" data-media-save-cache="${safeCache}" data-media-save-name="${safeName}" type="button">${tHtml("保存到下载")}</button>` : ""}
              ${!m.localPath && isSafeExternalHttpUrl(m.url) ? `<a class="mini-btn" href="${safeUrl}" target="_blank" rel="noopener noreferrer">${tHtml("打开链接")}</a>` : ""}
            </div>
          </div>
        `;
      }

      if (m.kind === "audio") {
        const srcAttr = m.localPath
          ? `${readyBlob ? `src="${escapeHtml(readyBlob)}" ` : ""}data-cache-file="${safeCache}"`
          : `src="${safeUrl}"`;
        return `
          <div class="group-media-audio-wrap">
            <audio class="group-media-audio" ${srcAttr} controls preload="metadata"></audio>
            ${m.localPath ? `<button class="mini-btn" data-media-save-cache="${safeCache}" data-media-save-name="${safeName}" type="button">${tHtml("保存")}</button>` : ""}
          </div>
        `;
      }

      const extBadge = mediaFileExtBadge(m);
      const canPreview = isMediaPreviewableDoc(m);
      const snippet = m.textPreview
        ? m.textPreview.trim().slice(0, 140)
        : "";
      const previewUrl = m.localPath && m.url.startsWith("data:") ? "" : safeUrl;
      return `
        <div class="group-media-doc-card">
          <div class="group-media-doc-head">
            <span class="group-media-ext-badge">${escapeHtml(extBadge)}</span>
            <div class="group-media-doc-meta">
              <span class="group-media-doc-name" title="${safeName}">${safeName}</span>
              ${sizeStr ? `<span class="group-media-doc-size">${escapeHtml(sizeStr)}</span>` : ""}
            </div>
          </div>
          ${snippet ? `<div class="group-media-doc-snippet">${escapeHtml(snippet)}</div>` : ""}
          <div class="group-media-doc-ops">
            ${
              canPreview
                ? `<button class="mini-btn primary-text" type="button" data-media-preview-btn="1" data-media-kind="${escapeHtml(m.kind === "document" ? "document" : "file")}" data-media-url="${previewUrl}" data-media-cache="${safeCache}" data-media-mime="${safeMime}" data-media-name="${safeName}" data-media-preview-text="${safePreview}" data-media-size="${m.sizeBytes ?? ""}">${tHtml("预览")}</button>`
                : ""
            }
            ${
              m.localPath
                ? `<button class="mini-btn" type="button" data-media-save-cache="${safeCache}" data-media-save-name="${safeName}">${tHtml("保存")}</button>`
                : ""
            }
            ${
              !m.localPath && isSafeExternalHttpUrl(m.url)
                ? `<a class="mini-btn" href="${safeUrl}" target="_blank" rel="noopener noreferrer">${tHtml("打开")}</a>`
                : ""
            }
          </div>
        </div>
      `;
    })
    .join("");
  return `<div class="group-msg-media">${cards}</div>`;
}

let directTopicsOpen = false;
let pendingScrollMessageId: string | null = null;
let dashboardProviderFilter = "all";
let dashboardStatusFilter: "all" | "alerts" | "available" = "all";
let dashboardRefreshingAll = false;

const UNREAD_STORAGE_KEY = "maam_unread_counts_v2";
let unreadCountsMap: Record<string, number> = loadUnreadCountsMap();

function loadUnreadCountsMap(): Record<string, number> {
  try {
    localStorage.removeItem("maam_unread_counts_v1");
    const raw = localStorage.getItem(UNREAD_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as unknown;
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        const out: Record<string, number> = {};
        for (const [k, v] of Object.entries(parsed)) {
          if (typeof v === "number" && v > 0) {
            out[k] = Math.floor(v);
          }
        }
        return out;
      }
    }
  } catch {
  }
  return {};
}

function saveUnreadCountsMap(): void {
  try {
    localStorage.setItem(UNREAD_STORAGE_KEY, JSON.stringify(unreadCountsMap));
  } catch {
  }
}

function unreadKeyForGroup(groupId: string): string {
  return `group:${groupId}`;
}

function unreadKeyForAccount(providerId: string, uuid: string): string {
  return `acc:${providerId}:${uuid}`;
}

function getUnreadCount(key: string): number {
  return unreadCountsMap[key] ?? 0;
}

function reconcileUnreadCounts(state: ManagerSnapshot | null): void {
  if (!state) return;
  const enabledProviders = new Set(
    state.providers.filter((p) => p.enabled).map((p) => p.id)
  );
  const validKeys = new Set<string>();
  for (const g of state.groupChats) {
    validKeys.add(unreadKeyForGroup(g.id));
  }
  for (const a of state.accounts) {
    if (!enabledProviders.has(a.providerId)) continue;
    validKeys.add(unreadKeyForAccount(a.providerId, a.uuid));
  }
  for (const ext of state.externalAgents ?? []) {
    const pid = ext.kind === "openai_api" ? "api" : "cli";
    validKeys.add(unreadKeyForAccount(pid, ext.id));
  }
  let changed = false;
  for (const k of Object.keys(unreadCountsMap)) {
    if (!validKeys.has(k)) {
      delete unreadCountsMap[k];
      changed = true;
    }
  }
  if (changed) {
    saveUnreadCountsMap();
  }
}

function totalUnreadCount(): number {
  reconcileUnreadCounts(snapshot);
  let sum = 0;
  for (const v of Object.values(unreadCountsMap)) {
    sum += v;
  }
  return sum;
}

function clearUnreadForTarget(key: string): boolean {
  if (!unreadCountsMap[key]) return false;
  delete unreadCountsMap[key];
  saveUnreadCountsMap();
  return true;
}

function incrementUnreadForTarget(key: string): void {
  unreadCountsMap[key] = (unreadCountsMap[key] ?? 0) + 1;
  saveUnreadCountsMap();
}

function clearUnreadForActiveSelection(state: ManagerSnapshot | null): boolean {
  if (!state) return false;
  if (viewMode === "groups" && state.activeGroupId) {
    return clearUnreadForTarget(unreadKeyForGroup(state.activeGroupId));
  }
  if (viewMode === "provider" && state.activeAccount) {
    return clearUnreadForTarget(
      unreadKeyForAccount(state.activeAccount.providerId, state.activeAccount.uuid)
    );
  }
  return false;
}

function renderUnreadBadgeHtml(count: number, cls = "wx-unread-badge"): string {
  if (count <= 0) return "";
  return `<span class="${cls}">${count > 99 ? "99+" : count}</span>`;
}

let cueStageBusy = false;
let cueTokenDraft = "";
let cueStageError = "";
let cueShowTokenPaste = false;
let cueDirectSending = false;
let dotCallbackDraft = "";
let dotShowManualPaste = false;
type XiaodouQrState = {
  uuid: string;
  token: string;
  qrDataUrl: string;
  status: "loading" | "new" | "scanned" | "confirmed" | "expired" | "refused" | "error";
  message?: string;
};
let xiaodouQrState: XiaodouQrState | null = null;
let xiaodouQrPollTimer: number | null = null;
let xiaodouQrPollingInflight = false;
let xiaodouCookieDraft = "";
let xiaodouLoginTab: "sms" | "qr" | "cookie" = "sms";
let xiaodouSmsHint = "";

function clearXiaodouAuthDrafts(): void {
  stopXiaodouQrPolling();
  xiaodouQrState = null;
  xiaodouCookieDraft = "";
  xiaodouSmsHint = "";
}

function stopXiaodouQrPolling(): void {
  if (xiaodouQrPollTimer !== null) {
    window.clearInterval(xiaodouQrPollTimer);
    xiaodouQrPollTimer = null;
  }
  xiaodouQrPollingInflight = false;
}

async function loadXiaodouQrCode(uuid: string): Promise<void> {
  stopXiaodouQrPolling();
  xiaodouQrState = {
    uuid,
    token: "",
    qrDataUrl: "",
    status: "loading",
  };
  rerenderPreservingScroll();
  try {
    const res = await invoke<{ token: string; qrDataUrl: string; expireTime: number }>(
      "start_xiaodou_qr_login",
      { uuid }
    );
    if (xiaodouQrState?.uuid !== uuid) return;
    xiaodouQrState = {
      uuid,
      token: res.token,
      qrDataUrl: res.qrDataUrl,
      status: "new",
    };
    rerenderPreservingScroll();
  } catch (err) {
    if (xiaodouQrState?.uuid !== uuid) return;
    xiaodouQrState = {
      uuid,
      token: "",
      qrDataUrl: "",
      status: "error",
      message: String(err),
    };
    rerenderPreservingScroll();
  }
}

function ensureXiaodouQrLifecycle(
  target:
    | {
        providerId: ProviderId;
        uuid: string;
        account?: AccountRecord;
      }
    | null
): void {
  const needsQr = Boolean(
    target &&
      target.providerId === "xiaodou" &&
      target.account &&
      target.account.authState !== "authenticated" &&
      xiaodouLoginTab === "qr"
  );
  if (!needsQr || !target) {
    stopXiaodouQrPolling();
    return;
  }
  const uuid = target.uuid;
  if (!xiaodouQrState || xiaodouQrState.uuid !== uuid) {
    void loadXiaodouQrCode(uuid);
    return;
  }
  if (xiaodouQrState.status !== "new" && xiaodouQrState.status !== "scanned") {
    stopXiaodouQrPolling();
    return;
  }
  if (xiaodouQrPollTimer !== null) {
    return;
  }
  xiaodouQrPollTimer = window.setInterval(async () => {
    if (
      xiaodouQrPollingInflight ||
      !xiaodouQrState ||
      xiaodouQrState.uuid !== uuid ||
      !xiaodouQrState.token ||
      (xiaodouQrState.status !== "new" && xiaodouQrState.status !== "scanned")
    ) {
      return;
    }
    xiaodouQrPollingInflight = true;
    const tok = xiaodouQrState.token;
    try {
      const res = await invoke<{
        status: "new" | "scanned" | "confirmed" | "expired" | "refused" | "error";
        message?: string | null;
        snapshot?: ManagerSnapshot | null;
      }>("poll_xiaodou_qr_login", { uuid, token: tok });
      if (!xiaodouQrState || xiaodouQrState.uuid !== uuid || xiaodouQrState.token !== tok) {
        return;
      }
      if (res.status === "confirmed") {
        clearXiaodouAuthDrafts();
        cueStageError = "";
        if (res.snapshot) {
          snapshot = res.snapshot;
        }
        rerenderPreservingScroll();
        return;
      }
      const changed =
        xiaodouQrState.status !== res.status ||
        (xiaodouQrState.message ?? "") !== (res.message ?? "");
      xiaodouQrState.status = res.status;
      if (res.message !== undefined) {
        xiaodouQrState.message = res.message ?? undefined;
      }
      if (res.status === "expired" || res.status === "refused" || res.status === "error") {
        stopXiaodouQrPolling();
      }
      if (changed) {
        rerenderPreservingScroll();
      }
    } catch (err) {
      stopXiaodouQrPolling();
      if (xiaodouQrState && xiaodouQrState.uuid === uuid) {
        xiaodouQrState.status = "error";
        xiaodouQrState.message = String(err);
        rerenderPreservingScroll();
      }
    } finally {
      xiaodouQrPollingInflight = false;
    }
  }, 2000);
}
let harkStageBusy = false;
let harkStageError = "";
let directSearchOpen = false;
let directSearchQuery = "";
let groupSearchOpen = false;
let groupSearchQuery = "";
const cueDirectDrafts: Record<string, string> = {};
const directAttachedFiles: Record<string, DirectDraftAttachment[]> = {};

type ProviderLogoSpec = { src: string; fullBleed: boolean; monoDark?: boolean };

const PROVIDER_LOGOS: Record<string, ProviderLogoSpec> = {
  muse: { src: "/logos/muse.png", fullBleed: true },
  hark: { src: "/logos/hark.svg", fullBleed: false, monoDark: true },
  cue: { src: "/logos/cue.png", fullBleed: true },
  xiaodou: { src: "/logos/xiaodou.png", fullBleed: true },
  dot: { src: "/logos/dot.png", fullBleed: false },
};

const UNSUPPORTED_BUILTIN_PROVIDER_IDS = new Set(["grok", "instinct"]);

function isUnsupportedProvider(provider?: ProviderInfo | null): boolean {
  if (!provider) return false;
  return !provider.enabled || (!provider.isCustom && UNSUPPORTED_BUILTIN_PROVIDER_IDS.has(provider.id));
}

function isUnsupportedProviderId(
  providerId?: string | null,
  state?: ManagerSnapshot | null
): boolean {
  if (!providerId) return false;
  const prov = state?.providers.find((p) => p.id === providerId);
  if (prov) return isUnsupportedProvider(prov);
  return UNSUPPORTED_BUILTIN_PROVIDER_IDS.has(providerId);
}

const GROUP_SKILL_PRESETS: Array<Omit<GroupSharedSkill, "id" | "enabled">> = [
  {
    name: "极致简洁中文",
    description: "约束各成员直接给结论和关键点，禁止寒暄和铺垫。",
    content: "统一使用简体中文回复；直接给结论、关键依据和可执行方案，禁止客套和冗余铺垫。",
  },
  {
    name: "架构与风险评审",
    description: "从稳定性、边界情况、安全性和性能四个维度输出意见。",
    content: "分析技术方案时优先检查边界情况、并发竞争、权限安全与资源占用，明确指出取舍与潜在风险。",
  },
  {
    name: "交叉事实核查",
    description: "要求先指出前序发言或前提中的漏洞，再补充新结论。",
    content: "若共享上下文或前序成员发言存在矛盾、假设漏洞或遗漏，请先指出修正，再给出补充判断。",
  },
];

const BUILTIN_BRAIN_AGENT_ID = "00000000-0000-4000-8000-000000000b01";
const MOBILE_BRAIN_AGENT_ID = "00000000-0000-4000-8000-000000000b02";

const BRAIN_MODEL_PRESETS: Array<{
  presetId: string;
  label: string;
  name: string;
  baseUrl: string;
  model: string;
  supportsVision: boolean;
}> = [
  {
    presetId: "magpie",
    label: "Magpie 本地",
    name: "内置大脑",
    baseUrl: "http://127.0.0.1:3425/v1",
    model: "claude-sonnet-4",
    supportsVision: true,
  },
  {
    presetId: "openai",
    label: "OpenAI",
    name: "内置大脑",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o",
    supportsVision: true,
  },
  {
    presetId: "openrouter",
    label: "OpenRouter",
    name: "内置大脑",
    baseUrl: "https://openrouter.ai/api/v1",
    model: "anthropic/claude-sonnet-4",
    supportsVision: true,
  },
  {
    presetId: "gemini",
    label: "Gemini 兼容",
    name: "内置大脑",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    model: "gemini-2.5-pro",
    supportsVision: true,
  },
  {
    presetId: "deepseek",
    label: "DeepSeek",
    name: "内置大脑",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
    supportsVision: false,
  },
  {
    presetId: "ollama",
    label: "Ollama 本地",
    name: "内置大脑",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "qwen2.5vl:7b",
    supportsVision: true,
  },
];

const EXTERNAL_AGENT_PRESETS: Array<{
  presetId: string;
  label: string;
  kind: ExternalAgentKind;
  name: string;
  baseUrl: string;
  model: string;
  command: string;
  args: string;
  supportsVision: boolean;
}> = [
  {
    presetId: "openai",
    label: "OpenAI",
    kind: "openai_api",
    name: "GPT-4o",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o",
    command: "",
    args: "",
    supportsVision: true,
  },
  {
    presetId: "deepseek",
    label: "DeepSeek",
    kind: "openai_api",
    name: "DeepSeek",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
    command: "",
    args: "",
    supportsVision: false,
  },
  {
    presetId: "openrouter",
    label: "OpenRouter",
    kind: "openai_api",
    name: "OpenRouter-Claude",
    baseUrl: "https://openrouter.ai/api/v1",
    model: "anthropic/claude-sonnet-4",
    command: "",
    args: "",
    supportsVision: true,
  },
  {
    presetId: "gemini",
    label: "Gemini 兼容",
    kind: "openai_api",
    name: "Gemini-2.5-Pro",
    baseUrl: "https://generativelanguage.googleapis.com/v1beta/openai",
    model: "gemini-2.5-pro",
    command: "",
    args: "",
    supportsVision: true,
  },
  {
    presetId: "ollama",
    label: "Ollama 本地",
    kind: "openai_api",
    name: "Ollama-Qwen",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "qwen2.5vl:7b",
    command: "",
    args: "",
    supportsVision: true,
  },
  {
    presetId: "claude_cli",
    label: "Claude CLI",
    kind: "local_cli",
    name: "Claude-Code",
    baseUrl: "",
    model: "",
    command: "claude",
    args: "-p",
    supportsVision: false,
  },
  {
    presetId: "codex_cli",
    label: "Codex CLI",
    kind: "local_cli",
    name: "Codex-CLI",
    baseUrl: "",
    model: "",
    command: "codex",
    args: "exec {prompt}",
    supportsVision: false,
  },
];

const ICON_REFRESH = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M21.5 2v6h-6M21.34 15.57a10 10 0 1 1-.57-8.38l5.67-5.67"/></svg>`;
const ICON_EDIT = `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z"/></svg>`;
const ICON_TRASH = `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/></svg>`;
const ICON_USER_PLUS = `<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><line x1="19" y1="8" x2="19" y2="14"/><line x1="22" y1="11" x2="16" y2="11"/></svg>`;
const ICON_UPDATE = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>`;
const ICON_SETTINGS = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>`;
const ICON_THEME_DARK = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>`;
const ICON_THEME_LIGHT = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><line x1="12" y1="2" x2="12" y2="4"/><line x1="12" y1="20" x2="12" y2="22"/><line x1="4.93" y1="4.93" x2="6.34" y2="6.34"/><line x1="17.66" y1="17.66" x2="19.07" y2="19.07"/><line x1="2" y1="12" x2="4" y2="12"/><line x1="20" y1="12" x2="22" y2="12"/><line x1="6.34" y1="17.66" x2="4.93" y2="19.07"/><line x1="19.07" y1="4.93" x2="17.66" y2="6.34"/></svg>`;
const ICON_THEME_SYSTEM = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="20" height="14" rx="2"/><line x1="8" y1="21" x2="16" y2="21"/><line x1="12" y1="17" x2="12" y2="21"/></svg>`;
const ICON_BOLT = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>`;
const ICON_SORT = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M6 12h12"/><path d="M10 18h4"/></svg>`;
const ICON_GROUP = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="7.5" r="3"/><path d="M6.8 20v-1.6A4.6 4.6 0 0 1 11.4 13.8h1.2a4.6 4.6 0 0 1 4.6 4.6V20"/><circle cx="5.2" cy="10" r="2.2"/><path d="M2 19.5v-.9a3.2 3.2 0 0 1 2.7-3.15"/><circle cx="18.8" cy="10" r="2.2"/><path d="M22 19.5v-.9a3.2 3.2 0 0 0-2.7-3.15"/></svg>`;
const ICON_PIN = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m19 21-7-4-7 4V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v16z"/><line x1="12" x2="12" y1="7" y2="13"/><line x1="15" x2="9" y1="10" y2="10"/></svg>`;
const ICON_SYNC = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 2l4 4-4 4"/><path d="M3 11V9a4 4 0 0 1 4-4h14"/><path d="M7 22l-4-4 4-4"/><path d="M21 13v2a4 4 0 0 1-4 4H3"/></svg>`;
const ICON_QR_SCAN = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7V5a2 2 0 0 1 2-2h2"/><path d="M17 3h2a2 2 0 0 1 2 2v2"/><path d="M21 17v2a2 2 0 0 1-2 2h-2"/><path d="M7 21H5a2 2 0 0 1-2-2v-2"/><line x1="7" x2="17" y1="12" y2="12"/></svg>`;
const ICON_COPY = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>`;
const ICON_QUOTE = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 17H5a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v6a4 4 0 0 1-4 4Z"/><path d="M20 17h-4a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v6a4 4 0 0 1-4 4Z"/></svg>`;
const ICON_SEARCH = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>`;
const ICON_EXPORT = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="17 8 12 3 7 8"/><line x1="12" y1="3" x2="12" y2="15"/></svg>`;
const ICON_CONTACTS = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/></svg>`;
const ICON_ME = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M20 21a8 8 0 0 0-16 0"/></svg>`;
const ICON_PLUS = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><line x1="12" y1="5" x2="12" y2="19"/><line x1="5" y1="12" x2="19" y2="12"/></svg>`;
const ICON_GRIP_SIX = `<svg width="15" height="15" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><circle cx="5.5" cy="3.5" r="1.3"/><circle cx="10.5" cy="3.5" r="1.3"/><circle cx="5.5" cy="8" r="1.3"/><circle cx="10.5" cy="8" r="1.3"/><circle cx="5.5" cy="12.5" r="1.3"/><circle cx="10.5" cy="12.5" r="1.3"/></svg>`;
const ICON_CHAT_BUBBLE = `<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M21 11.5a8.38 8.38 0 0 1-.9 3.8 8.5 8.5 0 0 1-7.6 4.7 8.38 8.38 0 0 1-3.8-.9L3 21l1.9-5.7a8.38 8.38 0 0 1-.9-3.8 8.5 8.5 0 0 1 4.7-7.6 8.38 8.38 0 0 1 3.8-.9h.5a8.48 8.48 0 0 1 8 8v.5z"/></svg>`;
const ICON_MORE_DOTS = `<svg width="17" height="17" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>`;
const ICON_CHEVRON_DOWN = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 9 12 15 18 9"/></svg>`;
const ICON_CHEVRON_RIGHT = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="9 18 15 12 9 6"/></svg>`;
const ICON_COMMUNITY = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="7" rx="1"/><rect x="14" y="3" width="7" height="7" rx="1"/><rect x="3" y="14" width="7" height="7" rx="1"/><path d="M14 14h3v3h-3z"/><path d="M20 14v7h-6"/></svg>`;
const ICON_SPONSOR = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M12 21s-7-4.5-9.2-8.5C1 9.1 2.7 5 6.5 5c2.2 0 4 1.2 5.5 3 1.5-1.8 3.3-3 5.5-3C21.3 5 23 9.1 21.2 12.5 19 16.5 12 21 12 21z"/></svg>`;
const ICON_WIN_MIN = `<svg width="10" height="10" viewBox="0 0 12 12" stroke="currentColor" stroke-width="1.4"><line x1="2" y1="6" x2="10" y2="6"/></svg>`;
const ICON_WIN_MAX = `<svg width="10" height="10" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.2"><rect x="2.5" y="2.5" width="7" height="7" rx="0.8"/></svg>`;
const ICON_WIN_CLOSE = `<svg width="10" height="10" viewBox="0 0 12 12" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><line x1="2.5" y1="2.5" x2="9.5" y2="9.5"/><line x1="9.5" y1="2.5" x2="2.5" y2="9.5"/></svg>`;
const ICON_DASHBOARD = `<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="7" height="9" rx="1"/><rect x="14" y="3" width="7" height="5" rx="1"/><rect x="14" y="12" width="7" height="9" rx="1"/><rect x="3" y="16" width="7" height="5" rx="1"/></svg>`;
const ICON_TEMPLATE = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2L3 14h9l-1 8 10-12h-9l1-8z"/></svg>`;
const ICON_HISTORY = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><polyline points="12 7 12 12 15 14"/></svg>`;
const ICON_BRAIN = `<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/><path d="M15 13a4.5 4.5 0 0 1-3-4 4.5 4.5 0 0 1-3 4"/><path d="M17.599 6.5a3 3 0 0 0 .399-1.375"/><path d="M6.003 5.125A3 3 0 0 0 6.401 6.5"/><path d="M3.477 10.896a4 4 0 0 1 .585-.396"/><path d="M19.938 10.5a4 4 0 0 1 .585.396"/><path d="M6 18a4 4 0 0 1-1.967-.516"/><path d="M19.967 17.484A4 4 0 0 1 18 18"/></svg>`;
const ICON_NOTEBOOK_SM = `<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/><line x1="8" y1="7" x2="15" y2="7"/></svg>`;

const CUSTOM_SITE_PRESETS: Array<{ name: string; shortName: string; entryUrl: string; allowedHosts: string }> = [
  { name: "ChatGPT", shortName: "GPT", entryUrl: "https://chatgpt.com/", allowedHosts: "auth.openai.com, openai.com" },
  { name: "Claude", shortName: "Claude", entryUrl: "https://claude.ai/", allowedHosts: "accounts.google.com" },
  { name: "Gemini", shortName: "Gemini", entryUrl: "https://gemini.google.com/", allowedHosts: "accounts.google.com" },
  { name: "DeepSeek", shortName: "DS", entryUrl: "https://chat.deepseek.com/", allowedHosts: "" },
  { name: "Kimi", shortName: "Kimi", entryUrl: "https://kimi.moonshot.cn/", allowedHosts: "kimi.com" },
  { name: "Grok", shortName: "Grok", entryUrl: "https://grok.com/", allowedHosts: "x.ai, accounts.x.ai" },
];

function customProviderBadgeColor(providerId: string): string {
  const palette = ["#2563eb", "#7c3aed", "#059669", "#d97706", "#db2777", "#0891b2"];
  let hash = 0;
  for (let i = 0; i < providerId.length; i += 1) {
    hash = (hash * 31 + providerId.charCodeAt(i)) >>> 0;
  }
  return palette[hash % palette.length];
}

function findBestAvailableAccount(
  state: ManagerSnapshot,
  providerId: string,
  excludeUuid?: string
): AccountRecord | null {
  const candidates = state.accounts.filter((a) => {
    if (a.providerId !== providerId) return false;
    if (excludeUuid && a.uuid === excludeUuid) return false;
    if (a.authState !== "authenticated") return false;
    if (findAccountPageError(state, a)) return false;
    const presence = resolveAccountPresence(state, a);
    if (presence.state === "limited" || presence.state === "offline") return false;
    return true;
  });
  if (candidates.length === 0) return null;
  candidates.sort((a, b) => {
    const ra = typeof a.quotaPercent === "number" ? Math.max(0, 100 - a.quotaPercent) : 50;
    const rb = typeof b.quotaPercent === "number" ? Math.max(0, 100 - b.quotaPercent) : 50;
    return rb - ra;
  });
  return candidates[0];
}

interface GlobalSearchHit {
  kind: "group" | "direct";
  groupId?: string;
  providerId?: string;
  accountUuid?: string;
  topicId?: string | null;
  msgId: string;
  title: string;
  badge: string;
  snippet: string;
  createdAtMs: number;
}

function makeSearchSnippet(content: string, queryLower: string): string {
  const flat = content.replace(/\s+/g, " ").trim();
  const idx = flat.toLowerCase().indexOf(queryLower);
  if (idx < 0) return flat.slice(0, 72);
  const start = Math.max(0, idx - 18);
  const end = Math.min(flat.length, idx + queryLower.length + 46);
  return `${start > 0 ? "…" : ""}${flat.slice(start, end)}${end < flat.length ? "…" : ""}`;
}

function searchAllMessages(state: ManagerSnapshot, rawQuery: string, limit = 24): GlobalSearchHit[] {
  const q = rawQuery.trim().toLowerCase();
  if (!q) return [];
  const hits: GlobalSearchHit[] = [];
  const provMap = new Map(state.providers.map((p) => [p.id, p]));
  const accMap = new Map(state.accounts.map((a) => [`${a.providerId}:${a.uuid}`, a]));
  const extMap = new Map((state.externalAgents ?? []).map((e) => [e.id, e]));

  for (const g of state.groupChats) {
    for (let i = g.messages.length - 1; i >= 0; i -= 1) {
      const m = g.messages[i];
      if (!m.content || !m.content.toLowerCase().includes(q)) continue;
      hits.push({
        kind: "group",
        groupId: g.id,
        msgId: m.id,
        title: g.name,
        badge: m.senderName || (m.role === "user" ? t("我") : t("群聊")),
        snippet: makeSearchSnippet(m.content, q),
        createdAtMs: m.createdAtMs,
      });
    }
  }

  for (const dc of state.cueDirectChats ?? []) {
    const pid = dc.providerId ?? "cue";
    const acc = accMap.get(`${pid}:${dc.accountUuid}`);
    const ext = extMap.get(dc.accountUuid);
    const prov = provMap.get(pid);
    const title = acc?.alias || ext?.name || dc.accountUuid;
    const badge = prov?.shortName || pid;

    for (let i = dc.messages.length - 1; i >= 0; i -= 1) {
      const m = dc.messages[i];
      if (!m.content || !m.content.toLowerCase().includes(q)) continue;
      hits.push({
        kind: "direct",
        providerId: pid,
        accountUuid: dc.accountUuid,
        topicId: null,
        msgId: m.id,
        title,
        badge,
        snippet: makeSearchSnippet(m.content, q),
        createdAtMs: m.createdAtMs,
      });
    }
    for (const topic of dc.archivedTopics ?? []) {
      for (let i = topic.messages.length - 1; i >= 0; i -= 1) {
        const m = topic.messages[i];
        if (!m.content || !m.content.toLowerCase().includes(q)) continue;
        hits.push({
          kind: "direct",
          providerId: pid,
          accountUuid: dc.accountUuid,
          topicId: topic.id,
          msgId: m.id,
          title: `${title} · ${topic.title}`,
          badge,
          snippet: makeSearchSnippet(m.content, q),
          createdAtMs: m.createdAtMs,
        });
      }
    }
  }

  hits.sort((a, b) => b.createdAtMs - a.createdAtMs);
  return hits.slice(0, limit);
}

function collectDashboardAlertItems(state: ManagerSnapshot): Array<{
  acc: AccountRecord;
  providerName: string;
  issueType: "logged_out" | "limited" | "cookie_expired" | "cookie_expiring" | "error";
  issueText: string;
  replacement: AccountRecord | null;
}> {
  const enabledProviders = new Map(
    state.providers.filter((p) => p.enabled).map((p) => [p.id, p])
  );
  const items: Array<{
    acc: AccountRecord;
    providerName: string;
    issueType: "logged_out" | "limited" | "cookie_expired" | "cookie_expiring" | "error";
    issueText: string;
    replacement: AccountRecord | null;
  }> = [];

  for (const acc of state.accounts) {
    const prov = enabledProviders.get(acc.providerId);
    if (!prov) continue;
    const pageError = findAccountPageError(state, acc);
    const presence = resolveAccountPresence(state, acc);
    const cookieInfo = formatCookieExpiry(acc);

    if (acc.authState === "logged_out") {
      items.push({
        acc,
        providerName: localizeProviderShortName(prov),
        issueType: "logged_out",
        issueText: t("登录已失效"),
        replacement: findBestAvailableAccount(state, acc.providerId, acc.uuid),
      });
    } else if (pageError) {
      items.push({
        acc,
        providerName: localizeProviderShortName(prov),
        issueType: "error",
        issueText: tBackend(pageError),
        replacement: findBestAvailableAccount(state, acc.providerId, acc.uuid),
      });
    } else if (presence.state === "limited") {
      items.push({
        acc,
        providerName: localizeProviderShortName(prov),
        issueType: "limited",
        issueText: t("额度耗尽{0}", presence.resetText ? ` (${presence.resetText})` : ""),
        replacement: findBestAvailableAccount(state, acc.providerId, acc.uuid),
      });
    } else if (cookieInfo && (cookieInfo.tone === "expired" || cookieInfo.tone === "critical")) {
      items.push({
        acc,
        providerName: localizeProviderShortName(prov),
        issueType: cookieInfo.tone === "expired" ? "cookie_expired" : "cookie_expiring",
        issueText: cookieInfo.shortText,
        replacement: findBestAvailableAccount(state, acc.providerId, acc.uuid),
      });
    }
  }
  return items;
}

const syncingMsgIds = new Set<string>();

const THEME_STORAGE_KEY = "maam_theme_mode";
const systemDarkQuery = window.matchMedia("(prefers-color-scheme: dark)");
let themeMode: ThemeMode = loadSavedThemeMode();
let nativeLanguageUpdate = Promise.resolve();

function syncNativeLanguage(): Promise<void> {
  const language = getLanguage();
  nativeLanguageUpdate = nativeLanguageUpdate
    .then(() => invoke<void>("set_app_language", { language }))
    .catch(() => {});
  return nativeLanguageUpdate;
}

function loadSavedThemeMode(): ThemeMode {
  try {
    const raw = localStorage.getItem(THEME_STORAGE_KEY);
    if (raw === "light" || raw === "dark" || raw === "system") {
      return raw;
    }
  } catch {
    // ignore storage errors
  }
  return "system";
}

function effectiveTheme(): "light" | "dark" {
  if (themeMode === "system") {
    return systemDarkQuery.matches ? "dark" : "light";
  }
  return themeMode;
}

function applyTheme(): void {
  const effective = effectiveTheme();
  document.documentElement.dataset.theme = effective;
  void invoke("set_app_theme", {
    mode: themeMode,
    effectiveDark: effective === "dark",
  }).catch(() => {});
}

function themeLabel(mode: ThemeMode): string {
  if (mode === "dark") return t("深色");
  if (mode === "light") return t("浅色");
  return t("跟随");
}

function themeIcon(mode: ThemeMode): string {
  if (mode === "dark") return ICON_THEME_DARK;
  if (mode === "light") return ICON_THEME_LIGHT;
  return ICON_THEME_SYSTEM;
}

function cycleThemeMode(): void {
  themeMode = themeMode === "system" ? "light" : themeMode === "light" ? "dark" : "system";
  try {
    localStorage.setItem(THEME_STORAGE_KEY, themeMode);
  } catch {
    // ignore storage errors
  }
  applyTheme();
  rerenderPreservingScroll();
}

applyTheme();

const APPEARANCE_STORAGE_KEY = "maam_appearance_v1";
const ACCENT_PRESETS: Array<{ label: string; color: string }> = [
  { label: "紫罗兰", color: "#6d28d9" },
  { label: "科技蓝", color: "#2563eb" },
  { label: "青碧", color: "#0891b2" },
  { label: "翠绿", color: "#10b981" },
  { label: "暖橙", color: "#f97316" },
  { label: "霓虹粉", color: "#ec4899" },
  { label: "极简灰", color: "#64748b" },
];

const DEFAULT_APPEARANCE: AppearanceConfig = {
  accent: "#2563eb",
  density: "comfortable",
  glassBlurPx: 28,
  reduceMotion: false,
  performanceMode: false,
};

function loadAppearanceConfig(): AppearanceConfig {
  try {
    const raw = localStorage.getItem(APPEARANCE_STORAGE_KEY);
    if (!raw) return { ...DEFAULT_APPEARANCE };
    const parsed = JSON.parse(raw) as Partial<AppearanceConfig>;
    const accent =
      typeof parsed.accent === "string" && /^#[0-9a-fA-F]{6}$/.test(parsed.accent.trim())
        ? parsed.accent.trim()
        : DEFAULT_APPEARANCE.accent;
    const density: AppearanceDensity = parsed.density === "compact" ? "compact" : "comfortable";
    const glassBlurPx = Number.isFinite(Number(parsed.glassBlurPx))
      ? Math.max(0, Math.min(60, Math.round(Number(parsed.glassBlurPx))))
      : DEFAULT_APPEARANCE.glassBlurPx;
    return {
      accent,
      density,
      glassBlurPx,
      reduceMotion: Boolean(parsed.reduceMotion),
      performanceMode: Boolean(parsed.performanceMode),
    };
  } catch {
    return { ...DEFAULT_APPEARANCE };
  }
}

let appearanceConfig: AppearanceConfig = loadAppearanceConfig();

function darkenHex(hex: string, ratio = 0.14): string {
  const clean = hex.replace("#", "");
  if (clean.length !== 6) return hex;
  const r = Math.max(0, Math.round(parseInt(clean.slice(0, 2), 16) * (1 - ratio)));
  const g = Math.max(0, Math.round(parseInt(clean.slice(2, 4), 16) * (1 - ratio)));
  const b = Math.max(0, Math.round(parseInt(clean.slice(4, 6), 16) * (1 - ratio)));
  return `#${[r, g, b].map((n) => n.toString(16).padStart(2, "0")).join("")}`;
}

function hexToRgba(hex: string, alpha: number): string {
  const clean = hex.replace("#", "");
  if (clean.length !== 6) return `rgba(37, 99, 235, ${alpha})`;
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function applyAppearance(): void {
  const rootEl = document.documentElement;
  rootEl.style.setProperty("--primary", appearanceConfig.accent);
  rootEl.style.setProperty("--primary-hover", darkenHex(appearanceConfig.accent, 0.14));
  rootEl.style.setProperty("--primary-soft", hexToRgba(appearanceConfig.accent, 0.14));
  rootEl.style.setProperty("--accent", appearanceConfig.accent);
  rootEl.style.setProperty("--glass-blur", `${appearanceConfig.glassBlurPx}px`);
  rootEl.dataset.density = appearanceConfig.density;
  rootEl.dataset.reduceMotion = appearanceConfig.reduceMotion ? "true" : "false";
  rootEl.dataset.perfMode = appearanceConfig.performanceMode ? "true" : "false";
}

function updateAppearanceConfig(patch: Partial<AppearanceConfig>, rerender = true): void {
  appearanceConfig = {
    ...appearanceConfig,
    ...patch,
    glassBlurPx: Math.max(
      0,
      Math.min(60, Math.round(Number(patch.glassBlurPx ?? appearanceConfig.glassBlurPx)))
    ),
  };
  try {
    localStorage.setItem(APPEARANCE_STORAGE_KEY, JSON.stringify(appearanceConfig));
  } catch {
    // ignore storage errors
  }
  applyAppearance();
  if (rerender && snapshot) {
    rerenderPreservingScroll();
  }
}

applyAppearance();

systemDarkQuery.addEventListener("change", () => {
  if (themeMode === "system") {
    applyTheme();
    if (snapshot) {
      rerenderPreservingScroll();
    }
  }
});

let snapshot: ManagerSnapshot | null = null;
let hoverPrewarmTimer: number | null = null;

function clearHoverPrewarmTimer(): void {
  if (hoverPrewarmTimer !== null) {
    window.clearTimeout(hoverPrewarmTimer);
    hoverPrewarmTimer = null;
  }
}

let modal: ModalMode = { kind: "none" };
let modalReturnStack: ModalMode[] = [];
let optimisticSwitching: AccountKey | null = null;
let busy = false;
let viewMode: "provider" | "groups" = "provider";
let mobileGroupListOpen = false;
type MobileTab = "messages" | "contacts" | "me";
let mobileTab: MobileTab = "messages";
let mobileQuickMenuOpen = false;
let mobileContactQuery = "";
let mobileMessagesQuery = "";
let mobileGroupToolsOpen = false;
const MOBILE_COLLAPSED_GROUPS_KEY = "maam.mobile.collapsedGroups";
const DESKTOP_COLLAPSED_GROUPS_KEY = "maam.desktop.collapsedGroups";
const DESKTOP_PINNED_IDS_KEY = "maam.desktop.pinnedIds";
const DESKTOP_CHAT_SORT_MODE_KEY = "maam.desktop.chatSortMode";
const DESKTOP_CHAT_ORDER_KEY = "maam.desktop.chatOrder";
const DESKTOP_SIDEBAR_LAYOUT_KEY = "maam_desktop_sidebar_layout_v1";
const SYNC_INCLUDE_PROXY_KEY = "maam_sync_include_proxy";
const DESKTOP_RAIL_DEFAULT_W = 60;
const DESKTOP_RAIL_MIN_W = 52;
const DESKTOP_RAIL_MAX_W = 124;
const DESKTOP_RAIL_COLLAPSE_THRESHOLD = 36;
const DESKTOP_LIST_DEFAULT_W = 268;
const DESKTOP_LIST_MIN_W = 180;
const DESKTOP_LIST_MAX_W = 400;
const DESKTOP_LIST_COLLAPSE_THRESHOLD = 130;

const REPLY_SOUND_PRESETS = [
  { id: "crystal", label: "清脆琉璃", src: "/sounds/crystal.mp3" },
  { id: "pop", label: "轻快气泡", src: "/sounds/pop.mp3" },
  { id: "marimba", label: "温暖木琴", src: "/sounds/marimba.mp3" },
  { id: "piano", label: "柔和钢琴", src: "/sounds/piano.mp3" },
] as const;

function resolveReplySoundPreset(id?: string | null) {
  const normalized = (id || "").trim().toLowerCase();
  return REPLY_SOUND_PRESETS.find((item) => item.id === normalized) ?? REPLY_SOUND_PRESETS[0];
}

let sharedNotifyAudioCtx: AudioContext | null = null;
let sharedNotifyAudioEl: HTMLAudioElement | null = null;
let sharedNotifyAudioStopTimer: number | null = null;
let lastReplySoundAt = 0;

function ensureNotifyAudioContext(): AudioContext | null {
  try {
    const Ctor =
      window.AudioContext ||
      (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!Ctor) return null;
    if (!sharedNotifyAudioCtx || sharedNotifyAudioCtx.state === "closed") {
      sharedNotifyAudioCtx = new Ctor();
    }
    if (sharedNotifyAudioCtx.state === "suspended") {
      void sharedNotifyAudioCtx.resume().catch(() => {});
    }
    return sharedNotifyAudioCtx;
  } catch {
    return null;
  }
}

async function playBuiltInChime(vol: number): Promise<void> {
  const ctx = ensureNotifyAudioContext();
  if (!ctx || vol <= 0) return;
  if (ctx.state === "suspended") {
    try {
      await ctx.resume();
    } catch {
    }
  }
  const t0 = ctx.currentTime;
  const master = ctx.createGain();
  master.gain.setValueAtTime(1, t0);
  const compressor = ctx.createDynamicsCompressor();
  compressor.threshold.setValueAtTime(-12, t0);
  compressor.knee.setValueAtTime(12, t0);
  compressor.ratio.setValueAtTime(6, t0);
  master.connect(compressor);
  compressor.connect(ctx.destination);

  const playNote = (
    freq: number,
    startOffset: number,
    duration: number,
    mainPeak: number,
    harmonicPeak: number
  ) => {
    const osc = ctx.createOscillator();
    const osc2 = ctx.createOscillator();
    const g1 = ctx.createGain();
    const g2 = ctx.createGain();
    osc.type = "triangle";
    osc.frequency.setValueAtTime(freq, t0 + startOffset);
    osc2.type = "sine";
    osc2.frequency.setValueAtTime(freq * 2, t0 + startOffset);

    g1.gain.setValueAtTime(0.0001, t0 + startOffset);
    g1.gain.exponentialRampToValueAtTime(Math.max(0.001, mainPeak), t0 + startOffset + 0.014);
    g1.gain.exponentialRampToValueAtTime(0.0001, t0 + startOffset + duration);

    g2.gain.setValueAtTime(0.0001, t0 + startOffset);
    g2.gain.exponentialRampToValueAtTime(Math.max(0.001, harmonicPeak), t0 + startOffset + 0.012);
    g2.gain.exponentialRampToValueAtTime(0.0001, t0 + startOffset + duration * 0.85);

    osc.connect(g1);
    osc2.connect(g2);
    g1.connect(master);
    g2.connect(master);
    osc.start(t0 + startOffset);
    osc2.start(t0 + startOffset);
    osc.stop(t0 + startOffset + duration + 0.03);
    osc2.stop(t0 + startOffset + duration + 0.03);
  };

  playNote(880, 0, 0.18, 0.58 * vol, 0.24 * vol);
  playNote(1318.51, 0.11, 0.28, 0.62 * vol, 0.24 * vol);
}

function playReplyNotificationSound(
  force = false,
  override?: { volume?: number; preset?: string | null; customDataUrl?: string | null }
): void {
  const now = Date.now();
  if (!force && now - lastReplySoundAt < 1200) return;
  lastReplySoundAt = now;

  const rawVol = override?.volume ?? snapshot?.settings?.replySoundVolume ?? 85;
  const vol = Math.max(0, Math.min(100, rawVol)) / 100;
  if (vol <= 0) return;

  const customDataUrl =
    override && "customDataUrl" in override
      ? override.customDataUrl ?? null
      : snapshot?.settings?.replySoundCustomDataUrl ?? null;

  const preset = resolveReplySoundPreset(
    override && "preset" in override ? override.preset : snapshot?.settings?.replySoundPreset
  );
  const audioSrc =
    customDataUrl && customDataUrl.startsWith("data:audio/") ? customDataUrl : preset.src;

  void (async () => {
    try {
      if (sharedNotifyAudioStopTimer !== null) {
        clearTimeout(sharedNotifyAudioStopTimer);
        sharedNotifyAudioStopTimer = null;
      }
      if (sharedNotifyAudioEl) {
        sharedNotifyAudioEl.pause();
        sharedNotifyAudioEl.currentTime = 0;
      }
      const audio = new Audio(audioSrc);
      audio.volume = vol;
      sharedNotifyAudioEl = audio;
      sharedNotifyAudioStopTimer = window.setTimeout(() => {
        if (sharedNotifyAudioEl === audio) {
          audio.pause();
          audio.currentTime = 0;
        }
        sharedNotifyAudioStopTimer = null;
      }, 4000);
      await audio.play();
      return;
    } catch {
    }
    try {
      const ctx = ensureNotifyAudioContext();
      if (ctx) {
        if (ctx.state === "suspended") await ctx.resume();
        const res = await fetch(audioSrc);
        const buf = await res.arrayBuffer();
        const decoded = await ctx.decodeAudioData(buf);
        const src = ctx.createBufferSource();
        src.buffer = decoded;
        const gain = ctx.createGain();
        gain.gain.value = vol;
        src.connect(gain);
        gain.connect(ctx.destination);
        src.start(0, 0, Math.min(4, decoded.duration || 4));
        return;
      }
    } catch {
    }
    await playBuiltInChime(vol);
  })();
}

type DesktopSidebarLayout = {
  railVisible: boolean;
  listVisible: boolean;
  railWidth: number;
  listWidth: number;
};

function loadDesktopSidebarLayout(): DesktopSidebarLayout {
  const def: DesktopSidebarLayout = {
    railVisible: true,
    listVisible: true,
    railWidth: DESKTOP_RAIL_DEFAULT_W,
    listWidth: DESKTOP_LIST_DEFAULT_W,
  };
  try {
    const raw = localStorage.getItem(DESKTOP_SIDEBAR_LAYOUT_KEY);
    if (!raw) return def;
    const p = JSON.parse(raw) as Partial<DesktopSidebarLayout>;
    return {
      railVisible: typeof p.railVisible === "boolean" ? p.railVisible : true,
      listVisible: typeof p.listVisible === "boolean" ? p.listVisible : true,
      railWidth:
        typeof p.railWidth === "number" && Number.isFinite(p.railWidth)
          ? Math.max(DESKTOP_RAIL_MIN_W, Math.min(DESKTOP_RAIL_MAX_W, Math.round(p.railWidth)))
          : DESKTOP_RAIL_DEFAULT_W,
      listWidth:
        typeof p.listWidth === "number" && Number.isFinite(p.listWidth)
          ? Math.max(DESKTOP_LIST_MIN_W, Math.min(DESKTOP_LIST_MAX_W, Math.round(p.listWidth)))
          : DESKTOP_LIST_DEFAULT_W,
    };
  } catch {
    return def;
  }
}

let desktopSidebarLayout: DesktopSidebarLayout = loadDesktopSidebarLayout();
let desktopLayoutAnimTimer: number | null = null;
let desktopBackendWidthRaf: number | null = null;
let lastSyncedDesktopLayoutKey = "";

function saveDesktopSidebarLayout(): void {
  try {
    localStorage.setItem(DESKTOP_SIDEBAR_LAYOUT_KEY, JSON.stringify(desktopSidebarLayout));
  } catch {
  }
}

function getEffectiveRailWidth(): number {
  return desktopSidebarLayout.railVisible ? 62 : 0;
}

function getEffectiveListWidth(): number {
  const raw = desktopSidebarLayout.listVisible ? desktopSidebarLayout.listWidth : 0;
  if (raw <= 0) return 0;
  const vw = window.innerWidth;
  if (Number.isFinite(vw) && vw > 320) {
    const rw = getEffectiveRailWidth();
    const maxList = Math.max(0, Math.floor(vw - rw - 260));
    return Math.min(raw, maxList);
  }
  return raw;
}

function getDesktopLeftPaneWidth(): number {
  return getEffectiveRailWidth() + getEffectiveListWidth();
}

const UI_ZOOM_MIN = 70;
const UI_ZOOM_MAX = 150;
const UI_ZOOM_STEP = 5;
const UI_ZOOM_PRESETS = [80, 90, 100, 110, 125] as const;

function clampUiZoomPercent(v?: number | null): number {
  const raw = Number(v);
  if (!Number.isFinite(raw)) return 100;
  return Math.max(UI_ZOOM_MIN, Math.min(UI_ZOOM_MAX, Math.round(raw)));
}

function syncAndroidDocumentZoom(zoomPercent: number): void {
  if (snapshot?.platform !== "android") return;
  const clamped = clampUiZoomPercent(zoomPercent);
  document.documentElement.style.zoom = clamped === 100 ? "" : String(clamped / 100);
}

function scheduleDesktopLayoutSyncAfterZoom(): void {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  lastSyncedDesktopLayoutKey = "";
  requestAnimationFrame(() => {
    syncDesktopLeftPaneWidthToBackend(true);
  });
  window.setTimeout(() => {
    lastSyncedDesktopLayoutKey = "";
    syncDesktopLeftPaneWidthToBackend(true);
  }, 80);
}

async function applyFrontendUiZoom(zoomPercent: number, persist: boolean): Promise<void> {
  const clamped = clampUiZoomPercent(zoomPercent);
  syncAndroidDocumentZoom(clamped);
  try {
    const nextSnap = await invoke<ManagerSnapshot>("set_ui_zoom", {
      zoomPercent: clamped,
      persist,
    });
    if (persist) {
      snapshot = nextSnap;
      syncViewModeFromSnapshot(nextSnap);
      if (modal.kind === "settings") {
        modal.uiZoomPercent = clamped;
      }
      rerenderPreservingScroll();
    }
  } catch {
  }
  scheduleDesktopLayoutSyncAfterZoom();
}

function syncDesktopLeftPaneWidthToBackend(immediate = false): void {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  const push = () => {
    desktopBackendWidthRaf = null;
    if (!snapshot || isMobilePlatform(snapshot.platform)) return;
    const stageEl =
      document.querySelector<HTMLElement>(".wx-workspace-body > .wx-stage") ??
      document.querySelector<HTMLElement>(".glass-split-stage > .wx-stage") ??
      document.querySelector<HTMLElement>(".wx-stage");
    const headerEl =
      stageEl?.querySelector<HTMLElement>(".wx-stage-header") ??
      document.querySelector<HTMLElement>(".wx-stage-header") ??
      document.querySelector<HTMLElement>(".glass-topbar");
    const stageRect = stageEl ? stageEl.getBoundingClientRect() : null;
    const vw = Number.isFinite(window.innerWidth) ? window.innerWidth : 0;
    const vh = Number.isFinite(window.innerHeight) ? window.innerHeight : 0;
    const rawWidth = stageRect ? stageRect.left + 1 : getDesktopLeftPaneWidth();
    const rawTop = headerEl ? headerEl.getBoundingClientRect().bottom : 52;
    const rawRightInset = stageRect && vw > 0 ? vw - stageRect.right + 1 : 15;
    const rawBottomInset = stageRect && vh > 0 ? vh - stageRect.bottom + 1 : 15;
    const width = Number.isFinite(rawWidth) ? Math.max(0, rawWidth) : getDesktopLeftPaneWidth();
    const topOffset = Number.isFinite(rawTop) && rawTop > 0 ? rawTop : 52;
    const rightInset = Number.isFinite(rawRightInset) ? Math.max(0, rawRightInset) : 15;
    const bottomInset = Number.isFinite(rawBottomInset) ? Math.max(0, rawBottomInset) : 15;
    const key = `${width.toFixed(1)}|${topOffset.toFixed(1)}|${rightInset.toFixed(1)}|${bottomInset.toFixed(1)}|${vw.toFixed(1)}|${vh.toFixed(1)}`;
    if (lastSyncedDesktopLayoutKey === key) return;
    lastSyncedDesktopLayoutKey = key;
    void invoke<void>("set_desktop_left_pane_width", {
      width,
      topOffset,
      rightInset,
      bottomInset,
      viewportWidth: vw > 0 ? vw : undefined,
      viewportHeight: vh > 0 ? vh : undefined,
    }).catch(() => {});
  };
  if (immediate) {
    if (desktopBackendWidthRaf !== null) {
      cancelAnimationFrame(desktopBackendWidthRaf);
      desktopBackendWidthRaf = null;
    }
    push();
    return;
  }
  if (desktopBackendWidthRaf === null) {
    desktopBackendWidthRaf = requestAnimationFrame(push);
  }
}

function applyDesktopSidebarDom(animate = false): void {
  const shell = document.querySelector<HTMLElement>(".desktop-shell.wx-desktop");
  if (!shell) return;
  if (desktopLayoutAnimTimer !== null) {
    clearTimeout(desktopLayoutAnimTimer);
    desktopLayoutAnimTimer = null;
  }
  if (animate) {
    shell.classList.add("wx-layout-animating");
    desktopLayoutAnimTimer = window.setTimeout(() => {
      shell.classList.remove("wx-layout-animating");
      desktopLayoutAnimTimer = null;
    }, 180);
  } else {
    shell.classList.remove("wx-layout-animating");
  }

  const rw = getEffectiveRailWidth();
  const lw = getEffectiveListWidth();
  const isMac = snapshot?.platform === "macos";
  const topbarPl = isMac ? 92 : 14;
  const listSearchPl = 10;
  const stageHeaderPl = 14;

  shell.style.setProperty("--wx-rail-w", `${rw}px`);
  shell.style.setProperty("--wx-list-w", `${lw}px`);
  shell.style.setProperty("--wx-topbar-pl", `${topbarPl}px`);
  shell.style.setProperty("--wx-list-search-pl", `${listSearchPl}px`);
  shell.style.setProperty("--wx-stage-header-pl", `${stageHeaderPl}px`);

  const rail = shell.querySelector<HTMLElement>(".wx-rail");
  if (rail) {
    rail.classList.toggle("is-collapsed", !desktopSidebarLayout.railVisible);
    rail.classList.toggle("is-compact", rw > 0 && rw <= 58);
    rail.classList.toggle("is-wide", rw >= 95);
  }
  const railResizer = shell.querySelector<HTMLElement>("#wx-rail-resizer");
  if (railResizer) {
    railResizer.style.display = desktopSidebarLayout.railVisible ? "" : "none";
  }

  const listCol = shell.querySelector<HTMLElement>(".wx-middle-col");
  if (listCol) {
    listCol.classList.toggle("is-collapsed", !desktopSidebarLayout.listVisible);
    listCol.classList.toggle("is-narrow", lw > 0 && lw < 215);
  }
  const listResizer = shell.querySelector<HTMLElement>("#wx-list-resizer");
  if (listResizer) {
    listResizer.style.display = desktopSidebarLayout.listVisible ? "" : "none";
  }

  shell.querySelectorAll<HTMLElement>("[data-toggle-desktop-pane='rail']").forEach((btn) => {
    btn.classList.toggle("active", desktopSidebarLayout.railVisible);
  });
  shell.querySelectorAll<HTMLElement>("[data-toggle-desktop-pane='list']").forEach((btn) => {
    btn.classList.toggle("active", desktopSidebarLayout.listVisible);
  });
}

function loadStringSetStorage(key: string): string[] {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

function saveStringSetStorage(key: string, values: Set<string>): void {
  try {
    localStorage.setItem(key, JSON.stringify([...values]));
  } catch {
    // ignore storage errors
  }
}

const CHAT_PLATFORM_FILTER_KEY = "maam_chat_platform_filter_v1";
const CHAT_FILTER_PREFS_STORAGE_KEY = "maam_chat_filter_prefs_v1";
type ChatFilterPrefs = {
  order: string[];
  hidden: string[];
};
let chatPlatformFilter: string = (() => {
  try {
    return localStorage.getItem(CHAT_PLATFORM_FILTER_KEY) || "all";
  } catch {
    return "all";
  }
})();
let chatFilterPrefs: ChatFilterPrefs = (() => {
  try {
    const raw = localStorage.getItem(CHAT_FILTER_PREFS_STORAGE_KEY);
    if (!raw) return { order: [], hidden: [] };
    const parsed = JSON.parse(raw) as Partial<ChatFilterPrefs> | null;
    return {
      order: Array.isArray(parsed?.order)
        ? parsed.order.filter((x): x is string => typeof x === "string" && x !== "all")
        : [],
      hidden: Array.isArray(parsed?.hidden)
        ? parsed.hidden.filter((x): x is string => typeof x === "string" && x !== "all")
        : [],
    };
  } catch {
    return { order: [], hidden: [] };
  }
})();
let lastChatFilterBarScrollLeft = 0;

function saveChatFilterPrefs(next: ChatFilterPrefs): void {
  chatFilterPrefs = {
    order: next.order.filter((x) => x !== "all"),
    hidden: next.hidden.filter((x) => x !== "all"),
  };
  try {
    localStorage.setItem(CHAT_FILTER_PREFS_STORAGE_KEY, JSON.stringify(chatFilterPrefs));
  } catch {
    // ignore storage errors
  }
}

function setChatPlatformFilter(next: string): void {
  chatPlatformFilter = next;
  try {
    localStorage.setItem(CHAT_PLATFORM_FILTER_KEY, next);
  } catch {
    // ignore storage errors
  }
}

const mobileCollapsedGroups = new Set<string>(loadStringSetStorage(MOBILE_COLLAPSED_GROUPS_KEY));
type DesktopTab = "chats" | "contacts" | "pools" | "notes" | (string & {});
let desktopTab: DesktopTab = "chats";
let desktopSearchQuery = "";
let desktopQuickMenuOpen = false;
let desktopDrawerOpen = false;
let groupTargetPopoverOpen = false;
type DesktopChatSortMode = "manual" | "recent";
function loadDesktopChatSortMode(): DesktopChatSortMode {
  try {
    return localStorage.getItem(DESKTOP_CHAT_SORT_MODE_KEY) === "recent" ? "recent" : "manual";
  } catch {
    return "manual";
  }
}
function saveDesktopChatSortMode(mode: DesktopChatSortMode): void {
  try {
    localStorage.setItem(DESKTOP_CHAT_SORT_MODE_KEY, mode);
  } catch {}
}
function loadDesktopChatOrder(): string[] {
  try {
    const raw = localStorage.getItem(DESKTOP_CHAT_ORDER_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}
function saveDesktopChatOrder(order: string[]): void {
  try {
    localStorage.setItem(DESKTOP_CHAT_ORDER_KEY, JSON.stringify(order));
  } catch {}
}

function sortChatEntries<
  T extends { id: string; pinned: boolean; orderRank: number; timeMs: number; activityMs: number }
>(entries: T[]): void {
  const orderIndexMap = new Map<string, number>();
  desktopChatOrder.forEach((entryId, idx) => orderIndexMap.set(entryId, idx));
  const compareManual = (a: T, b: T): number => {
    const ai = orderIndexMap.get(a.id);
    const bi = orderIndexMap.get(b.id);
    if (ai !== undefined && bi !== undefined) return ai - bi;
    if (ai !== undefined) return -1;
    if (bi !== undefined) return 1;
    if (a.orderRank !== b.orderRank) return a.orderRank - b.orderRank;
    if (a.orderRank === 0) return b.timeMs - a.timeMs;
    return 0;
  };
  entries.sort((a, b) => {
    if (a.pinned !== b.pinned) return a.pinned ? -1 : 1;
    if (a.pinned) return compareManual(a, b);
    if (desktopChatSortMode === "recent") {
      if (a.activityMs !== b.activityMs) return b.activityMs - a.activityMs;
      return compareManual(a, b);
    }
    return compareManual(a, b);
  });
}

function applyChatOrderReorder(visibleIds: string[], reorderedVisible: string[]): void {
  if (visibleIds.length === 0 || visibleIds.length !== reorderedVisible.length) return;
  const visibleSet = new Set(reorderedVisible);
  const baseOrder = [...desktopChatOrder];
  for (const id of visibleIds) {
    if (!baseOrder.includes(id)) baseOrder.push(id);
  }
  let visCursor = 0;
  const merged = baseOrder.map((id) => (visibleSet.has(id) ? reorderedVisible[visCursor++] : id));
  desktopChatOrder = merged;
  saveDesktopChatOrder(merged);
}

const desktopCollapsedGroups = new Set<string>(loadStringSetStorage(DESKTOP_COLLAPSED_GROUPS_KEY));
const desktopPinnedIds = new Set<string>(loadStringSetStorage(DESKTOP_PINNED_IDS_KEY));
let desktopChatSortMode: DesktopChatSortMode = loadDesktopChatSortMode();
let desktopChatOrder: string[] = loadDesktopChatOrder();
let draggingChatEntryId: string | null = null;
let draggingChatEntryPinned = false;
let desktopRailAiPage = 0;
let lastDockNavAvailHeight = 0;
let lastDockWheelAt = 0;

function computeDockNavAvailableHeight(): number {
  const rail = document.querySelector<HTMLElement>(".lg-dock-rail");
  if (rail && rail.clientHeight > 120) {
    const footer = rail.querySelector<HTMLElement>(".wx-rail-footer");
    const domain = rail.querySelector<HTMLElement>(".lg-dock-domain-switch");
    const used = (footer?.offsetHeight ?? 236) + (domain ? domain.offsetHeight + 8 : 0) + 28;
    const avail = Math.max(96, rail.clientHeight - used);
    lastDockNavAvailHeight = avail;
    return avail;
  }
  if (lastDockNavAvailHeight > 96) return lastDockNavAvailHeight;
  return Math.max(120, window.innerHeight - 300);
}

let lastSyncedDesktopOverlayActive = false;

function buildDesktopExtensionContext(state: ManagerSnapshot): DesktopExtensionContext {
  return {
    snapshot: state,
    activeTab: desktopTab,
    searchQuery: desktopSearchQuery,
    setActiveTab(tab: string) {
      desktopTab = tab;
      desktopQuickMenuOpen = false;
      syncDesktopOverlayActive();
      rerenderPreservingScroll();
    },
    rerender: rerenderPreservingScroll,
    syncOverlay: syncDesktopOverlayActive,
    async closeHostModal() {
      await setModal({ kind: "none" });
    },
    t,
    tHtml,
    escapeHtml,
    modalOverlayClass,
    showToast(message: string) {
      if (!snapshot) return;
      snapshot = { ...snapshot, notice: message };
      rerenderPreservingScroll();
    },
  };
}

function syncDesktopOverlayActive(): void {
  if (!snapshot || isMobilePlatform(snapshot.platform)) return;
  const shouldHide =
    modal.kind !== "none" ||
    hasActiveExtensionModal() ||
    Boolean(findDesktopExtensionTab(desktopTab)?.hidesNativeWebview);
  if (lastSyncedDesktopOverlayActive === shouldHide) return;
  lastSyncedDesktopOverlayActive = shouldHide;
  void invoke<ManagerSnapshot>("set_modal_active", { active: shouldHide })
    .then((nextSnap) => {
      snapshot = nextSnap;
    })
    .catch(() => {});
}

function canShowDesktopDrawer(): boolean {
  return desktopDrawerOpen && window.innerWidth - getDesktopLeftPaneWidth() >= 620;
}

async function setDesktopDrawerOpen(open: boolean): Promise<void> {
  desktopDrawerOpen = open;
  try {
    await invoke<void>("set_desktop_drawer_open", { open });
  } catch {
  }
  rerenderPreservingScroll();
}

function saveCollapsedMobileGroups(): void {
  saveStringSetStorage(MOBILE_COLLAPSED_GROUPS_KEY, mobileCollapsedGroups);
}

function resolveElementProviderId(el: HTMLElement | null, fallback: ProviderId): ProviderId {
  const pid =
    el?.dataset.providerId ||
    el?.closest<HTMLElement>("[data-provider-id]")?.dataset.providerId;
  return (pid as ProviderId) || fallback;
}
let lastGroupListScroll = 0;
let shouldAnimateModal = false;
let modalOverlayScrollTop = 0;
let groupMemberPickerScrollTop = 0;
let modalCardScrollTop = 0;
let lastRenderedModalKind: ModalMode["kind"] = "none";
let modalInnerScrollTops: Record<string, number> = {};
const MODAL_INNER_SCROLL_SELECTORS = [
  ".group-member-picker",
  ".tpl-list",
  ".ext-list",
  ".pool-list",
  ".dashboard-body",
  ".note-preview-box",
  ".group-knowledge-body",
  ".settings-tab-body",
];

function modalOverlayClass(): string {
  return shouldAnimateModal ? "inline-modal animate-in" : "inline-modal";
}
const groupDrafts: Record<string, string> = {};
const groupReplyToMsgId: Record<string, string | null> = {};
const groupAttachedFiles: Record<string, DirectDraftAttachment[]> = {};
const groupTargets: Record<string, AccountKey[]> = {};
const groupAutoChannels: Record<string, string[]> = {};
let newTopicConfirmGroupId: string | null = null;
type ChatScrollState = {
  scrollTop: number;
  atBottom: boolean;
};
const chatScrollStates: Record<string, ChatScrollState> = {};
const forceChatScrollBottomKeys = new Set<string>();
let groupSending = false;
let imeComposing = false;
let lastCompositionEndMs = 0;
let pendingRenderAfterComposition = false;
let pendingFullRenderAfterBlur = false;

function isImeComposingKeyEvent(ev: KeyboardEvent): boolean {
  return (
    ev.isComposing ||
    imeComposing ||
    ev.keyCode === 229 ||
    Date.now() - lastCompositionEndMs < 120
  );
}
let lastRenderedUpdateStage: string | null = null;
const copyingCookies = new Set<string>();
let downloadToast: DownloadNoticeEvent | null = null;
let downloadToastTimer: number | undefined;
let lastDesktopNoticeText: string | null = null;
let desktopNoticeTimer: number | undefined;
let desktopNoticeHovering = false;
let desktopControlProgress: DesktopControlProgressPayload | null = null;
let draggingAccountUuid: string | null = null;
let draggingAccountProviderId: ProviderId | null = null;

function clearDesktopNoticeTimer(): void {
  if (desktopNoticeTimer !== undefined) {
    window.clearTimeout(desktopNoticeTimer);
    desktopNoticeTimer = undefined;
  }
}

function dismissDesktopNoticeNow(): void {
  clearDesktopNoticeTimer();
  desktopNoticeHovering = false;
  lastDesktopNoticeText = null;
  if (snapshot?.notice) {
    snapshot = { ...snapshot, notice: null };
    rerenderPreservingScroll();
  }
  void invoke("dismiss_notice").catch(() => {});
}

function showInlineNotice(text: string): void {
  if (!snapshot) return;
  snapshot = { ...snapshot, notice: text };
  rerenderPreservingScroll();
}

function scheduleDesktopNoticeDismiss(text: string): void {
  clearDesktopNoticeTimer();
  const isErr = /失败|错误|异常|拒绝|无法|失效|超时|failed|error|denied|invalid|expired|timeout|forbidden/i.test(text);
  const delayMs = isErr ? 5000 : 2800;
  desktopNoticeTimer = window.setTimeout(() => {
    desktopNoticeTimer = undefined;
    if (desktopNoticeHovering) return;
    if (snapshot?.notice?.trim() === text) {
      dismissDesktopNoticeNow();
    }
  }, delayMs);
}

function syncDesktopNoticeAutoDismiss(state: ManagerSnapshot): void {
  const cur = state.notice?.trim() || null;
  if (!cur) {
    clearDesktopNoticeTimer();
    desktopNoticeHovering = false;
    lastDesktopNoticeText = null;
    return;
  }
  if (cur !== lastDesktopNoticeText) {
    lastDesktopNoticeText = cur;
    desktopNoticeHovering = false;
    scheduleDesktopNoticeDismiss(cur);
  }
}

function renderDesktopNoticeToast(state: ManagerSnapshot): string {
  const rawText = state.notice?.trim();
  if (!rawText) return "";
  const text = tBackend(rawText);
  const isErr = /失败|错误|异常|拒绝|无法|失效|超时|failed|error|denied|invalid|expired|timeout|forbidden/i.test(rawText);
  return `
    <div id="wx-top-toast" class="wx-top-toast ${isErr ? "is-error" : "is-info"}" role="status" aria-live="polite">
      <span class="wx-top-toast-dot" aria-hidden="true"></span>
      <span class="wx-top-toast-text" title="${escapeHtml(text)}">${escapeHtml(text)}</span>
      <button id="dismiss-notice-btn" class="wx-top-toast-close" type="button" title="${tHtml("关闭提示")}" aria-label="${tHtml("关闭提示")}">×</button>
    </div>
  `;
}

function clearDownloadToastTimer(): void {
  if (downloadToastTimer !== undefined) {
    window.clearTimeout(downloadToastTimer);
    downloadToastTimer = undefined;
  }
}

function scheduleDownloadToastDismiss(): void {
  clearDownloadToastTimer();
  if (!downloadToast || downloadToast.status === "started") return;
  downloadToastTimer = window.setTimeout(() => {
    downloadToast = null;
    rerenderPreservingScroll();
  }, 12000);
}

const updateState: {
  checking: boolean;
  installing: boolean;
  result: UpdateCheckResult | null;
  progress: UpdateProgressEvent | null;
  error: string | null;
  outcomeStatus: string | null;
  outcomeMessage: string | null;
  lastCheckedAt: number;
  lastFailedAt: number;
} = {
  checking: false,
  installing: false,
  result: null,
  progress: null,
  error: null,
  outcomeStatus: null,
  outcomeMessage: null,
  lastCheckedAt: 0,
  lastFailedAt: 0,
};

const scrollOffsets: Record<string, number> = {};

function toggleDesktopPin(itemId: string): void {
  if (desktopPinnedIds.has(itemId)) {
    desktopPinnedIds.delete(itemId);
  } else {
    desktopPinnedIds.add(itemId);
  }
  saveStringSetStorage(DESKTOP_PINNED_IDS_KEY, desktopPinnedIds);
}

function toggleDesktopCollapsedGroup(groupKey: string): void {
  if (desktopCollapsedGroups.has(groupKey)) {
    desktopCollapsedGroups.delete(groupKey);
  } else {
    desktopCollapsedGroups.add(groupKey);
  }
  saveStringSetStorage(DESKTOP_COLLAPSED_GROUPS_KEY, desktopCollapsedGroups);
}

type AccountPresenceState = "online" | "low" | "limited" | "offline" | "unknown";

function resolveAccountPresence(
  state: ManagerSnapshot,
  acc: AccountRecord
): {
  state: AccountPresenceState;
  label: string;
  resetText: string;
} {
  const pageError = findAccountPageError(state, acc);
  if (acc.authState === "logged_out" || Boolean(pageError)) {
    return {
      state: "offline",
      label: pageError ? t("异常") : t("需重登"),
      resetText: "",
    };
  }
  const quotaState = resolveQuotaState(acc);
  const resetText = formatShortResetText(acc.quotaDetail?.planSubtext ?? null);
  if (quotaState.status === "critical") {
    return {
      state: "limited",
      label: quotaState.label || t("已限额"),
      resetText,
    };
  }
  if (quotaState.status === "low") {
    return {
      state: "low",
      label: quotaState.label || t("偏低"),
      resetText,
    };
  }
  if (acc.authState === "authenticated") {
    return {
      state: "online",
      label: t("在线可聊"),
      resetText,
    };
  }
  return {
    state: "unknown",
    label: t("待检测"),
    resetText,
  };
}

function renderPresencePip(presence: { state: AccountPresenceState; label: string; resetText: string }): string {
  const title = presence.resetText
    ? `${presence.label} · ${presence.resetText}`
    : presence.label;
  if (presence.state === "limited") {
    return `<span class="wx-presence-dot limited" title="${escapeHtml(title)}">${tHtml("限")}</span>`;
  }
  if (presence.state === "offline") {
    return `<span class="wx-presence-dot offline" title="${escapeHtml(title)}">!</span>`;
  }
  if (presence.state === "low") {
    return `<span class="wx-presence-dot low" title="${escapeHtml(title)}"></span>`;
  }
  if (presence.state === "online") {
    return `<span class="wx-presence-dot online" title="${escapeHtml(title)}"></span>`;
  }
  return `<span class="wx-presence-dot unknown" title="${escapeHtml(title)}"></span>`;
}

type SidebarQuotaTone = "normal" | "extra" | "low" | "limited";

interface SidebarQuotaSummary {
  tone: SidebarQuotaTone;
  barPct: number | null;
  wideText: string;
  narrowText: string;
  resetText: string;
  title: string;
}

function formatCompactSidebarReset(raw: string | null): string {
  const short = formatShortResetText(raw);
  if (!short) return "";
  if (!/(重置|有效|后|天|小时|分|秒|reset|expire|valid|\d)/i.test(short)) {
    return "";
  }
  return short.replace(/^约\s*/, "").trim();
}

function buildSidebarQuotaSummary(
  acc: AccountRecord,
  presence: { state: AccountPresenceState; label: string; resetText: string },
  quotaState: { status: QuotaStatus; label: string; extraDepleted: boolean }
): SidebarQuotaSummary | null {
  if (presence.state === "offline") return null;
  const d = acc.quotaDetail;
  const hasAnyQuota = Boolean(
    d || (acc.quotaText && acc.quotaText.trim()) || typeof acc.quotaPercent === "number"
  );
  if (!hasAnyQuota) return null;

  const tone: SidebarQuotaTone =
    presence.state === "limited"
      ? "limited"
      : quotaState.status === "extra"
        ? "extra"
        : quotaState.status === "low" || presence.state === "low"
          ? "low"
          : "normal";

  const resetText = formatCompactSidebarReset(d?.planSubtext ?? null);

  if (tone === "limited") {
    const limitedLabel =
      quotaState.label && quotaState.label !== t("用尽") ? quotaState.label : t("已限额");
    return {
      tone: "limited",
      barPct: 100,
      wideText: limitedLabel,
      narrowText: t("已限额"),
      resetText,
      title: [acc.quotaText ? tBackend(acc.quotaText) : limitedLabel, d?.planSubtext ? tBackend(d.planSubtext) : ""].filter(Boolean).join(" · "),
    };
  }

  if (d) {
    const extraIsCap = Boolean(d.extraLabel && /月|周|monthly|weekly/i.test(d.extraLabel));
    if (extraIsCap) {
      const primaryPct =
        typeof d.planUsedPercent === "number"
          ? Math.max(0, Math.min(100, d.planUsedPercent))
          : null;
      const secondaryPct =
        typeof d.extraUsedPercent === "number"
          ? Math.max(0, Math.min(100, d.extraUsedPercent))
          : null;
      const primaryKey = /5小时|5h/i.test(d.planLabel) ? "5h {0}%" : "日 {0}%";
      const secondaryKey = /周|weekly/i.test(d.extraLabel || "") ? "周 {0}%" : "月 {0}%";
      const parts: string[] = [];
      if (primaryPct !== null) parts.push(t(primaryKey, primaryPct));
      if (secondaryPct !== null) parts.push(t(secondaryKey, secondaryPct));
      const fallback = tBackend(splitQuotaValue(d.planValue).main || acc.quotaText || "");
      const wideText = parts.length > 0 ? parts.join(" · ") : fallback;
      const narrowText = primaryPct !== null ? t(primaryKey, primaryPct) : fallback;
      return {
        tone,
        barPct: primaryPct,
        wideText,
        narrowText,
        resetText,
        title: [acc.quotaText ? tBackend(acc.quotaText) : wideText, d.planSubtext ? tBackend(d.planSubtext) : ""].filter(Boolean).join(" · "),
      };
    }

    if (quotaState.status === "extra") {
      const shortExtra = formatShortExtraText(d, quotaState.extraDepleted) || t("用额外");
      const extraPct =
        typeof d.extraUsedPercent === "number"
          ? Math.max(0, Math.min(100, d.extraUsedPercent))
          : null;
      return {
        tone: "extra",
        barPct: extraPct ?? 100,
        wideText: shortExtra,
        narrowText: extraPct !== null ? t("额外 {0}%", extraPct) : t("用额外"),
        resetText: formatCompactSidebarReset(d.extraSubtext ?? d.planSubtext ?? null),
        title:
          [
            d.extraLabel ? tBackend(d.extraLabel) : "",
            d.extraValue ? tBackend(d.extraValue) : "",
            d.extraSubtext ? tBackend(d.extraSubtext) : "",
          ].filter(Boolean).join(" · ") || shortExtra,
      };
    }

    if (typeof d.planUsedPercent === "number") {
      const usedPct = Math.max(0, Math.min(100, d.planUsedPercent));
      const hasUsableExtra =
        Boolean(d.extraLabel || d.extraValue || d.extraUsedPercent !== null) &&
        !quotaState.extraDepleted;
      const baseText = t("已用 {0}%", usedPct);
      const wideText = hasUsableExtra ? `${baseText} · ${t("+额外")}` : baseText;
      return {
        tone,
        barPct: usedPct,
        wideText,
        narrowText: `${usedPct}%`,
        resetText,
        title: [acc.quotaText ? tBackend(acc.quotaText) : wideText, d.planSubtext ? tBackend(d.planSubtext) : ""].filter(Boolean).join(" · "),
      };
    }

    const parsedMain = tBackend(splitQuotaValue(d.planValue).main || acc.quotaText || "");
    const pct =
      typeof acc.quotaPercent === "number"
        ? Math.max(0, Math.min(100, acc.quotaPercent))
        : null;
    return {
      tone,
      barPct: pct,
      wideText: parsedMain,
      narrowText: parsedMain,
      resetText,
      title: [acc.quotaText ? tBackend(acc.quotaText) : parsedMain, d.planSubtext ? tBackend(d.planSubtext) : ""].filter(Boolean).join(" · "),
    };
  }

  const remPct =
    typeof acc.quotaPercent === "number"
      ? Math.max(0, Math.min(100, acc.quotaPercent))
      : null;
  const usedBar = remPct !== null ? Math.max(0, Math.min(100, 100 - remPct)) : null;
  const text =
    (acc.quotaText ? tBackend(acc.quotaText.trim()) : "") || (usedBar !== null ? t("已用 {0}%", usedBar) : "");
  if (!text) return null;
  return {
    tone,
    barPct: usedBar,
    wideText: text,
    narrowText: usedBar !== null ? `${usedBar}%` : text,
    resetText: "",
    title: text,
  };
}

function renderSidebarQuotaStrip(acc: AccountRecord, summary: SidebarQuotaSummary | null): string {
  if (!summary) return "";
  const barHtml =
    summary.barPct !== null
      ? `<span class="wx-quota-bar ${summary.tone}"><i style="width:${summary.barPct}%"></i></span>`
      : "";
  const resetHtml = summary.resetText
    ? `<span class="wx-quota-reset">${escapeHtml(summary.resetText)}</span>`
    : "";
  return `
    <div class="wx-quota-strip ${summary.tone}" data-quota-hover-provider="${escapeHtml(acc.providerId)}" data-quota-hover-uuid="${escapeHtml(acc.uuid)}">
      ${barHtml}
      <span class="wx-quota-text wx-quota-text-wide">${escapeHtml(summary.wideText)}</span>
      <span class="wx-quota-text wx-quota-text-narrow">${escapeHtml(summary.narrowText)}</span>
      ${resetHtml}
    </div>
  `;
}

let activeQuotaHoverKey = "";
let activeQuotaHoverHtml = "";
let suppressQuotaScrollHideUntil = 0;

function hideQuotaHoverPopover(): void {
  activeQuotaHoverKey = "";
  activeQuotaHoverHtml = "";
  const el = document.querySelector<HTMLElement>("#wx-quota-hover-popover");
  if (el) {
    el.style.display = "none";
  }
}

function showQuotaHoverPopover(stripEl: HTMLElement, fromRerender = false): void {
  if (!snapshot || isMobilePlatform(snapshot.platform) || modal.kind !== "none") {
    hideQuotaHoverPopover();
    return;
  }
  const providerId = stripEl.dataset.quotaHoverProvider;
  const uuid = stripEl.dataset.quotaHoverUuid;
  if (!providerId || !uuid) {
    hideQuotaHoverPopover();
    return;
  }
  const acc = snapshot.accounts.find((a) => a.providerId === providerId && a.uuid === uuid);
  if (!acc || (!acc.quotaDetail && !acc.quotaText)) {
    hideQuotaHoverPopover();
    return;
  }
  const key = `${providerId}:${uuid}`;

  let pop = document.querySelector<HTMLElement>("#wx-quota-hover-popover");
  if (!pop) {
    pop = document.createElement("div");
    pop.id = "wx-quota-hover-popover";
    pop.className = "wx-quota-popover";
    document.body.appendChild(pop);
  }

  const prov = snapshot.providers.find((p) => p.id === acc.providerId);
  const quotaState = resolveQuotaState(acc);
  const presence = resolveAccountPresence(snapshot, acc);
  const badgeTone =
    presence.state === "limited"
      ? "limited"
      : quotaState.status === "extra"
        ? "extra"
        : quotaState.status === "low" || presence.state === "low"
          ? "low"
          : "normal";
  const badgeText =
    badgeTone === "limited"
      ? t("已限额")
      : badgeTone === "extra"
        ? t("用额外")
        : badgeTone === "low"
          ? t("额度偏低")
          : t("在线可用");
  const detailHtml = acc.quotaDetail
    ? `${renderQuotaDetailPanel(acc.quotaDetail, quotaState.status, quotaState.extraDepleted)}${
        acc.quotaDetail.extraSubtext
          ? `<div class="wx-quota-popover-note">${escapeHtml(tBackend(acc.quotaDetail.extraSubtext))}</div>`
          : ""
      }`
    : `<div class="wx-quota-popover-fallback">${escapeHtml(tBackend(acc.quotaText || ""))}</div>`;

  const nextHtml = `
    <div class="wx-quota-popover-head">
      <div class="wx-quota-popover-title-wrap">
        <span class="wx-quota-popover-title">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
        <span class="wx-quota-popover-sub">${escapeHtml(prov ? localizeProviderShortName(prov) : acc.providerId)}</span>
      </div>
      <span class="wx-quota-popover-badge ${badgeTone}"><i></i>${escapeHtml(badgeText)}</span>
    </div>
    <div class="wx-quota-popover-body">${detailHtml}</div>
  `;

  const rowRect = (stripEl.closest<HTMLElement>(".wx-chat-row, .wx-contact-row") || stripEl).getBoundingClientRect();
  const middleCol = stripEl.closest<HTMLElement>(".wx-middle-col");
  const colRect = middleCol?.getBoundingClientRect() ?? rowRect;
  const left = Math.max(8, Math.round(colRect.left + 8));
  const width = Math.max(168, Math.round(colRect.width - 16));
  const wasVisible = pop.style.display === "block" && pop.style.visibility !== "hidden";

  if (wasVisible && activeQuotaHoverKey === key && activeQuotaHoverHtml === nextHtml && !fromRerender) {
    return;
  }

  activeQuotaHoverKey = key;
  if (activeQuotaHoverHtml !== nextHtml) {
    pop.innerHTML = nextHtml;
    activeQuotaHoverHtml = nextHtml;
  }

  pop.style.left = `${left}px`;
  pop.style.width = `${width}px`;
  if (!wasVisible) {
    pop.style.visibility = "hidden";
    pop.style.display = "block";
  }

  const popHeight = pop.offsetHeight || 96;
  const top =
    rowRect.bottom + 6 + popHeight <= window.innerHeight - 8
      ? Math.round(rowRect.bottom + 6)
      : Math.max(8, Math.round(rowRect.top - popHeight - 6));
  pop.style.top = `${top}px`;
  pop.style.visibility = "visible";
}

function renderGroupAvatarGrid(
  state: ManagerSnapshot,
  group: GroupChatRecord,
  sizeClass = ""
): string {
  const members = group.members.slice(0, 4);
  if (members.length === 0) {
    return `<div class="wx-group-grid-empty ${sizeClass}">${tHtml("群")}</div>`;
  }
  const cells = members
    .map((m) => {
      const meta = resolveMemberMeta(state, m);
      const avUrl = resolveAccountAvatarUrl(meta.acc);
      if (avUrl) {
        return `<span class="wx-gg-cell"><img src="${escapeHtml(avUrl)}" alt="" /></span>`;
      }
      const ch = Array.from((meta.alias || "A").trim())[0] || "A";
      const pid = m.providerId;
      const tone =
        pid === "cue"
          ? "cue"
          : pid === "hark"
            ? "hark"
            : pid === "muse"
              ? "muse"
              : pid === "xiaodou"
                ? "xiaodou"
                : pid === "dot"
                  ? "dot"
                  : pid === "api" || pid === "cli"
                  ? "ext"
                  : "default";
      return `<span class="wx-gg-cell ${tone}">${escapeHtml(ch.toUpperCase())}</span>`;
    })
    .join("");
  return `<div class="wx-group-grid count-${members.length} ${sizeClass}">${cells}</div>`;
}

async function openCommunityModal(force = false): Promise<void> {
  await setModal({ kind: "community", loading: true, data: null });
  try {
    const data = await invoke<CommunityQrInfo>("get_community_qr", { force });
    if (modal.kind === "community") {
      modal = { kind: "community", loading: false, data };
      rerenderPreservingScroll();
    }
  } catch (err) {
    if (modal.kind === "community") {
      modal = { kind: "community", loading: false, data: null, error: String(err) };
      rerenderPreservingScroll();
    }
  }
}

function renderAppLogoSvg(className: string): string {
  return `<svg class="${className}" viewBox="0 0 512 512" aria-label="叠号" role="img"><rect x="20" y="20" width="472" height="472" rx="112" fill="#1556E8"/><rect x="127" y="130" width="302" height="210" rx="36" fill="#65DED0"/><rect x="83" y="172" width="302" height="210" rx="36" fill="#F7FAFF"/><circle cx="234" cy="247" r="33" fill="#1556E8"/><path d="M 167 333 C 167 308 190 290 220 290 H 248 C 278 290 301 308 301 333 Q 301 342 292 342 H 176 Q 167 342 167 333 Z" fill="#1556E8"/></svg>`;
}

function normalizeCloudProviderUi(provider?: CloudSyncProvider | null): "self_hosted" | "webdav" {
  return provider === "webdav" ? "webdav" : "self_hosted";
}

function loadSavedIncludeProxy(fallback: boolean): boolean {
  try {
    const raw = localStorage.getItem(SYNC_INCLUDE_PROXY_KEY);
    if (raw === "1") return true;
    if (raw === "0") return false;
  } catch {
  }
  return fallback;
}

function getCloudSyncIndicator(state: ManagerSnapshot): {
  dotClass: "online" | "connecting" | "idle";
  badgeClass: "online" | "connecting" | "offline";
  badgeText: string;
  subtitle: string;
  tooltip: string;
} | null {
  const w = state.settings.webdav;
  if (!w) return null;
  if (w.provider === "self_hosted" && w.authToken) {
    const st = state.selfHostedSyncStatus;
    const connected = Boolean(st?.connected);
    const connecting = Boolean(st?.connecting);
    const badgeText = connected
      ? t("已实时连接")
      : connecting
        ? t("连接中...")
        : t("未实时连接");
    let host = w.url || "";
    try {
      host = new URL(w.url).host || host;
    } catch {
    }
    const userLabel = w.username || "-";
    return {
      dotClass: connected ? "online" : connecting ? "connecting" : "idle",
      badgeClass: connected ? "online" : connecting ? "connecting" : "offline",
      badgeText,
      subtitle: host ? `${userLabel} · ${host}` : userLabel,
      tooltip: t(
        "自建实时同步 · {0} ({1}) · {2}",
        userLabel,
        host || "-",
        badgeText
      ),
    };
  }
  if (w.provider === "webdav" && w.autoSyncEnabled) {
    let host = w.url || "";
    try {
      host = new URL(w.url).host || host;
    } catch {
    }
    return {
      dotClass: "online",
      badgeClass: "online",
      badgeText: t("WebDAV 已启用"),
      subtitle: host || t("WebDAV 自动同步"),
      tooltip: t("WebDAV 自动同步 · {0}", host || "-"),
    };
  }
  return null;
}

function renderDesktopLeftRail(state: ManagerSnapshot): string {
  const unreadTotal = totalUnreadCount();

  const allAiPills = buildAllChatPlatformFilterPills(state);
  const aiPills = buildChatPlatformFilterPills(state);
  const effectiveAiFilter = resolveEffectiveChatFilter(aiPills);

  const extCtx = buildDesktopExtensionContext(state);
  const railExtTab = getDesktopExtensionTabs().find(
    (tab) => typeof tab.renderRailItems === "function"
  );
  const showingExtRail = Boolean(railExtTab && desktopTab === railExtTab.id);

  const navAriaLabel = showingExtRail
    ? railExtTab!.railAriaLabel?.(extCtx) || railExtTab!.label(extCtx)
    : t("AI 助手子分类");
  type DockNavEntry = { html: string; hasAlert: boolean };
  const dockEntries: DockNavEntry[] = showingExtRail
    ? (railExtTab!.renderRailItems?.(extCtx) ?? []).map((item) => ({
        html: item.html,
        hasAlert: Boolean(item.hasAlert),
      }))
    : aiPills.map((p) => {
    const active = desktopTab === "chats" && effectiveAiFilter === p.id;
    const prov =
      p.id !== "all" && p.id !== "group" && p.id !== "external"
        ? state.providers.find((x) => x.id === p.id)
        : undefined;
    const unsupported = Boolean(prov && isUnsupportedProvider(prov));
    const baseTip = p.count > 0 ? `${p.label} (${p.count})` : p.label;
    const tip = unsupported ? `${baseTip} · ${t("暂未支持")}` : baseTip;
    let iconInner = "";
    if (p.id === "all") {
      iconInner = `
        ${ICON_CHAT_BUBBLE}
        ${unreadTotal > 0 ? `<span class="wx-badge-dot">${unreadTotal > 99 ? "99+" : unreadTotal}</span>` : ""}
      `;
    } else if (p.id === "group") {
      iconInner = `
        ${ICON_GROUP}
        ${p.hasUnread ? `<span class="lg-dock-dot unread" aria-hidden="true"></span>` : p.hasAlert ? `<span class="lg-dock-dot alert" aria-hidden="true"></span>` : ""}
      `;
    } else if (p.id === "external") {
      iconInner = `
        <span class="lg-dock-app-tile ext-api">API</span>
        ${p.hasUnread ? `<span class="lg-dock-dot unread" aria-hidden="true"></span>` : p.hasAlert ? `<span class="lg-dock-dot alert" aria-hidden="true"></span>` : ""}
      `;
    } else {
      const logoHtml = prov
        ? renderProviderLogo(prov, "lg-dock-provider-logo")
        : `<span class="lg-dock-provider-fallback">${escapeHtml(Array.from(p.label.trim())[0] ?? "A")}</span>`;
      iconInner = `
        <span class="lg-dock-app-tile ai-prov ${unsupported ? "is-unsupported" : ""}">${logoHtml}</span>
        ${p.hasUnread ? `<span class="lg-dock-dot unread" aria-hidden="true"></span>` : p.hasAlert ? `<span class="lg-dock-dot alert" aria-hidden="true"></span>` : ""}
      `;
    }
    return {
      hasAlert: Boolean(p.hasUnread || p.hasAlert || (p.id === "all" && unreadTotal > 0)),
      html: `
        <button class="wx-rail-btn ${active ? "active" : ""} ${unsupported ? "is-unsupported" : ""}" data-chat-filter="${escapeHtml(p.id)}" title="${escapeHtml(tip)}" type="button" ${unsupported ? `disabled aria-disabled="true"` : ""}>
          <span class="wx-rail-icon">${iconInner}</span>
        </button>
      `,
    };
  });

  const aiDomainIconSvg = `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9L12 3z"/><path d="M19 3v3M20.5 4.5h-3"/></svg>`;
  const extDomainIconSvg =
    railExtTab?.railIconSvg ||
    `<svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="9"/><path d="M3.6 9h16.8M3.6 15h16.8"/><path d="M12 3a13.5 13.5 0 0 1 0 18M12 3a13.5 13.5 0 0 0 0 18"/></svg>`;
  const domainSwitchHtml = railExtTab
    ? `
      <div class="lg-dock-domain-switch" role="tablist" aria-label="${tHtml("工作区切换")}">
        <button class="lg-dock-domain-btn ${!showingExtRail ? "active" : ""}" data-dock-domain="ai" title="${tHtml("AI 助手")}" aria-label="${tHtml("AI 助手")}" type="button">${aiDomainIconSvg}</button>
        <button class="lg-dock-domain-btn ${showingExtRail ? "active" : ""}" data-dock-domain="${escapeHtml(railExtTab.id)}" title="${escapeHtml(railExtTab.label(extCtx))}" aria-label="${escapeHtml(railExtTab.label(extCtx))}" type="button">${extDomainIconSvg}</button>
      </div>
    `
    : "";

  const availNavH = computeDockNavAvailableHeight();
  const maxFitDirect = Math.max(2, Math.floor((availNavH + 6) / 48));
  let visibleEntries = dockEntries;
  let pagerHtml = "";
  if (dockEntries.length > maxFitDirect) {
    const pageSize = Math.max(2, Math.floor((availNavH - 36 + 6) / 48));
    const totalPages = Math.max(1, Math.ceil(dockEntries.length / pageSize));
    const curPage = Math.max(0, Math.min(totalPages - 1, desktopRailAiPage));
    desktopRailAiPage = curPage;
    const start = curPage * pageSize;
    const end = start + pageSize;
    visibleEntries = dockEntries.slice(start, end);
    const otherPageHasAlert = dockEntries.some(
      (entry, idx) => (idx < start || idx >= end) && entry.hasAlert
    );
    const isLastPage = curPage >= totalPages - 1;
    const chevronSvg = isLastPage
      ? `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="18 15 12 9 6 15"/></svg>`
      : `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 9 12 15 18 9"/></svg>`;
    pagerHtml = `
      <button id="dock-rail-pager-btn" class="lg-dock-pager-btn" data-dock-pager-total="${totalPages}" title="${tHtml("切换平台页（第 {0}/{1} 页，点击翻页）", curPage + 1, totalPages)}" type="button">
        ${chevronSvg}
        <span class="lg-dock-pager-text">${curPage + 1}/${totalPages}</span>
        ${otherPageHasAlert ? `<span class="lg-dock-dot unread" aria-hidden="true"></span>` : ""}
      </button>
    `;
  } else {
    desktopRailAiPage = 0;
  }
  const navItemsHtml = visibleEntries.map((e) => e.html).join("");

  return `
    <aside class="wx-rail lg-dock-rail" data-wx-drag="1">
      ${domainSwitchHtml}
      <nav class="wx-rail-nav" aria-label="${escapeHtml(navAriaLabel)}">
        ${navItemsHtml}
      </nav>
      ${pagerHtml}
      <div class="wx-rail-footer">
        <button id="rail-brain-btn" class="wx-rail-util-btn ${modal.kind === "brain" ? "active" : ""}" title="${tHtml("内置大脑 · 接入第三方模型与控制电脑")}" type="button">
          <span class="wx-rail-icon">
            ${ICON_BRAIN}
            ${state.settings.computerUse?.enabled ? `<span class="brain-rail-dot" aria-hidden="true"></span>` : ""}
          </span>
        </button>
        ${
          allAiPills.length > 2
            ? `<button id="chat-filter-config-btn" class="wx-rail-util-btn" title="${tHtml("自定义分类显示与排序")}" type="button">
                 <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><line x1="4" y1="21" x2="4" y2="14"/><line x1="4" y1="10" x2="4" y2="3"/><line x1="12" y1="21" x2="12" y2="12"/><line x1="12" y1="8" x2="12" y2="3"/><line x1="20" y1="21" x2="20" y2="16"/><line x1="20" y1="12" x2="20" y2="3"/><line x1="1" y1="14" x2="7" y2="14"/><line x1="9" y1="8" x2="15" y2="8"/><line x1="17" y1="16" x2="23" y2="16"/></svg>
               </button>`
            : ""
        }
        <button id="community-btn" class="wx-rail-util-btn" title="${tHtml("加入 AI 交流群 · QQ 1134249277")}" type="button">
          ${ICON_COMMUNITY}
        </button>
        <button id="sponsor-btn" class="wx-rail-util-btn" title="${tHtml("Token 赞助 · 支持项目持续维护")}" type="button">
          ${ICON_SPONSOR}
        </button>
        <button id="settings-btn" class="wx-rail-util-btn ${state.globalShortcutError || updateState.result?.hasUpdate ? "has-warn" : ""}" title="${state.globalShortcutError ? escapeHtml(state.globalShortcutError) : t("设置与外观")}" type="button">
          ${ICON_SETTINGS}
          ${state.globalShortcutError || updateState.result?.hasUpdate ? `<span class="warn-dot" aria-hidden="true"></span>` : ""}
        </button>
      </div>
    </aside>
  `;
}

function renderDesktopTopCapsuleBar(state: ManagerSnapshot): string {
  const isMac = state.platform === "macos";
  const kbdText = isMac ? "⌘K" : "Ctrl K";
  const syncInd = getCloudSyncIndicator(state);
  const remoteCount = (state.remoteHosts ?? []).length;
  const winControls = renderWindowsCaptionControls(state.platform);

  const extCtx = buildDesktopExtensionContext(state);
  const extTabsHtml = getDesktopExtensionTabs()
    .map(
      (tab) =>
        `<button class="lg-topbar-chip ${desktopTab === tab.id ? "active" : ""}" data-desktop-tab="${escapeHtml(tab.id)}" type="button">${escapeHtml(tab.label(extCtx))}</button>`
    )
    .join("");

  return `
    <header class="glass-topbar" data-wx-drag="1">
      <div class="glass-topbar-left" data-wx-drag="1">
        ${renderAppLogoSvg("glass-topbar-brand-img")}
        <span class="glass-topbar-title">${tHtml("叠号")}</span>
        <button class="glass-icon-pill ${desktopSidebarLayout.listVisible ? "active" : ""}" data-toggle-desktop-pane="list" title="${desktopSidebarLayout.listVisible ? t("收起左侧列表") : t("展开左侧列表")}" type="button">
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="2"/><line x1="10" y1="3" x2="10" y2="21"/></svg>
        </button>
        <div class="lg-topbar-nav-chips">
          <button class="lg-topbar-chip ${desktopTab === "contacts" ? "active" : ""}" data-desktop-tab="contacts" type="button">${tHtml("通讯录")}</button>
          <button class="lg-topbar-chip ${desktopTab === "pools" ? "active" : ""}" data-desktop-tab="pools" type="button">${tHtml("代理池")}</button>
          <button class="lg-topbar-chip ${desktopTab === "notes" ? "active" : ""}" data-desktop-tab="notes" type="button">${tHtml("笔记本")}</button>
          ${extTabsHtml}
        </div>
        ${remoteCount > 0 ? `<span class="wx-stage-route-pill">💻 ${remoteCount}</span>` : ""}
      </div>
      <div class="glass-topbar-right">
        <button id="glass-cmd-palette-btn" class="glass-cmd-pill" title="${tHtml("打开快速命令与搜索")}" type="button">
          <span>${tHtml("命令")}</span>
          <span class="glass-cmd-kbd">${kbdText}</span>
        </button>
        <div class="glass-seg-pill" data-lg-lens="theme-seg" role="group" aria-label="${tHtml("主题切换")}">
          <button class="glass-seg-btn icon-pill ${themeMode === "light" ? "active" : ""}" data-appearance-theme="light" title="${tHtml("白天")}" type="button">${ICON_THEME_LIGHT}</button>
          <button class="glass-seg-btn icon-pill ${themeMode === "dark" ? "active" : ""}" data-appearance-theme="dark" title="${tHtml("夜晚")}" type="button">${ICON_THEME_DARK}</button>
          <button class="glass-seg-btn icon-pill ${themeMode === "system" ? "active" : ""}" data-appearance-theme="system" title="${tHtml("跟随系统")}" type="button">${ICON_THEME_SYSTEM}</button>
        </div>
        <button id="sync-btn" class="glass-icon-pill ${syncInd?.dotClass === "online" ? "active" : ""}" title="${escapeHtml(syncInd ? syncInd.tooltip : t("多端加密同步"))}" type="button">${ICON_SYNC}</button>
        ${updateState.result?.hasUpdate ? `<button id="check-update-btn" class="lg-topbar-chip active" title="${tHtml("发现新版本")}" type="button">${tHtml("更新")}</button>` : ""}
        ${winControls}
      </div>
    </header>
  `;
}

function renderDesktopPaneToggleGroup(): string {
  return "";
}

function renderDesktopQuickMenu(state: ManagerSnapshot): string {
  if (!desktopQuickMenuOpen) return "";
  const enabledProviders = state.providers.filter((p) => p.enabled);
  return `
    <div id="desktop-quick-backdrop" class="wx-plus-backdrop"></div>
    <div class="wx-plus-menu" role="menu">
      <button class="wx-plus-item" data-desktop-quick-action="create-group" type="button">
        <span class="wx-plus-icon">${ICON_GROUP}</span>
        <span>${tHtml("发起多 AI 群聊")}</span>
      </button>
      <div class="wx-plus-divider"></div>
      ${enabledProviders
        .map((p) => {
          const unsupported = isUnsupportedProvider(p);
          return `
        <button class="wx-plus-item ${unsupported ? "is-unsupported" : ""}" data-desktop-quick-add="${escapeHtml(p.id)}" ${unsupported ? `title="${tHtml("暂未支持")}" disabled aria-disabled="true"` : ""} type="button">
          <span class="wx-plus-icon">${renderProviderLogo(p, "wx-plus-logo")}</span>
          <span>${tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(p)))}</span>
        </button>
      `;
        })
        .join("")}
      <div class="wx-plus-divider"></div>
      <button class="wx-plus-item" data-desktop-quick-action="custom-provider" type="button">
        <span class="wx-plus-icon">${ICON_PLUS}</span>
        <span>${tHtml("添加自定义 AI 站点")}</span>
      </button>
      <button class="wx-plus-item" data-desktop-quick-action="external" type="button">
        <span class="wx-plus-icon">${ICON_CONTACTS}</span>
        <span>${tHtml("管理 API / CLI 成员")}</span>
      </button>
    </div>
  `;
}

type ChatFilterPill = {
  id: string;
  label: string;
  count: number;
  hasUnread: boolean;
  hasAlert: boolean;
};

function buildDefaultChatPlatformFilterPills(state: ManagerSnapshot): ChatFilterPill[] {
  const pills: ChatFilterPill[] = [
    { id: "all", label: t("全部"), count: 0, hasUnread: false, hasAlert: false },
  ];
  if (state.groupChats.length > 0) {
    pills.push({
      id: "group",
      label: t("群聊"),
      count: state.groupChats.length,
      hasUnread: state.groupChats.some((g) => getUnreadCount(unreadKeyForGroup(g.id)) > 0),
      hasAlert: state.groupChats.some((g) => groupHasNeedsAuth(g)),
    });
  }
  const byProvider = new Map<string, AccountRecord[]>();
  for (const acc of state.accounts) {
    const arr = byProvider.get(acc.providerId);
    if (arr) arr.push(acc);
    else byProvider.set(acc.providerId, [acc]);
  }
  for (const prov of state.providers) {
    if (!prov.enabled) continue;
    const accs = byProvider.get(prov.id) ?? [];
    if (prov.isCustom && accs.length === 0) continue;
    pills.push({
      id: prov.id,
      label: localizeProviderShortName(prov),
      count: accs.length,
      hasUnread: accs.some((a) => getUnreadCount(unreadKeyForAccount(a.providerId, a.uuid)) > 0),
      hasAlert: accs.some((a) => {
        const p = resolveAccountPresence(state, a);
        return p.state === "offline" || p.state === "limited";
      }),
    });
  }
  const exts = state.externalAgents ?? [];
  if (exts.length > 0) {
    pills.push({
      id: "external",
      label: "API/CLI",
      count: exts.length,
      hasUnread: exts.some((e) =>
        getUnreadCount(unreadKeyForAccount(e.kind === "openai_api" ? "api" : "cli", e.id)) > 0
      ),
      hasAlert: false,
    });
  }
  return pills;
}

function buildAllChatPlatformFilterPills(state: ManagerSnapshot): ChatFilterPill[] {
  const defaults = buildDefaultChatPlatformFilterPills(state);
  if (chatFilterPrefs.order.length === 0) return defaults;
  const allPill = defaults[0];
  const rest = defaults.slice(1);
  const rankMap = new Map<string, number>();
  chatFilterPrefs.order.forEach((id, idx) => {
    if (!rankMap.has(id)) rankMap.set(id, idx);
  });
  const sorted = [...rest].sort((a, b) => {
    const ra = rankMap.get(a.id);
    const rb = rankMap.get(b.id);
    if (ra !== undefined && rb !== undefined) return ra - rb;
    if (ra !== undefined) return -1;
    if (rb !== undefined) return 1;
    return 0;
  });
  return [allPill, ...sorted];
}

function buildChatPlatformFilterPills(state: ManagerSnapshot): ChatFilterPill[] {
  const hiddenSet = new Set(chatFilterPrefs.hidden);
  return buildAllChatPlatformFilterPills(state).filter(
    (p) => p.id === "all" || !hiddenSet.has(p.id)
  );
}

function resolveEffectiveChatFilter(pills: ChatFilterPill[]): string {
  if (isUnsupportedProviderId(chatPlatformFilter, snapshot)) return "all";
  return pills.some((p) => p.id === chatPlatformFilter) ? chatPlatformFilter : "all";
}

function matchesChatFilterForHit(hit: GlobalSearchHit, filter: string): boolean {
  if (filter === "all") return true;
  if (filter === "group") return hit.kind === "group";
  if (filter === "external") {
    return hit.kind !== "group" && (hit.providerId === "api" || hit.providerId === "cli");
  }
  return hit.kind !== "group" && hit.providerId === filter;
}

function renderChatPlatformFilterBar(state: ManagerSnapshot, variant: "desktop" | "mobile"): string {
  const allPills = buildAllChatPlatformFilterPills(state);
  if (allPills.length <= 2) return "";
  const pills = buildChatPlatformFilterPills(state);
  const activeId = resolveEffectiveChatFilter(pills);
  return `
    <div class="wx-chat-filter-bar ${variant === "mobile" ? "is-mobile" : ""}" role="tablist">
      ${pills
        .map((p) => {
          const unsupported = isUnsupportedProviderId(p.id, state);
          const active = !unsupported && p.id === activeId;
          const dotHtml =
            !active && !unsupported && p.hasUnread
              ? `<span class="wx-filter-dot unread"></span>`
              : !active && !unsupported && p.hasAlert
                ? `<span class="wx-filter-dot alert"></span>`
                : "";
          return `<button class="wx-chat-filter-pill ${active ? "active" : ""} ${unsupported ? "is-unsupported" : ""}" data-chat-filter="${escapeHtml(p.id)}" role="tab" aria-selected="${active}" type="button" ${unsupported ? `disabled aria-disabled="true" title="${tHtml("暂未支持")}"` : ""}>${escapeHtml(p.label)}${dotHtml}</button>`;
        })
        .join("")}
      <button id="chat-filter-config-btn" class="wx-chat-filter-config-btn" type="button" title="${tHtml("自定义显示与排序")}" aria-label="${tHtml("自定义显示与排序")}">${ICON_SETTINGS}</button>
    </div>
  `;
}

function renderDesktopChatsTab(state: ManagerSnapshot, query: string): string {
  const providerMap = new Map(state.providers.map((p) => [p.id, p]));
  const directChatMap = new Map<string, CueDirectChatRecord>();
  for (const dc of state.cueDirectChats ?? []) {
    directChatMap.set(`${dc.providerId ?? "cue"}:${dc.accountUuid}`, dc);
  }
  const q = query.trim().toLowerCase();
  const effectiveFilter = resolveEffectiveChatFilter(buildChatPlatformFilterPills(state));

  type ChatEntry = {
    id: string;
    pinned: boolean;
    active: boolean;
    orderRank: number;
    timeMs: number;
    activityMs: number;
    html: string;
  };

  const entries: ChatEntry[] = [];
  const canDragChatRow = (isPinned: boolean) =>
    !q && (isPinned || desktopChatSortMode === "manual");

  if (effectiveFilter === "all" || effectiveFilter === "group") {
    for (const g of state.groupChats) {
    const memberNames = g.members
      .map((m) => resolveMemberMeta(state, m).alias)
      .join(" ");
    if (
      q &&
      !g.name.toLowerCase().includes(q) &&
      !memberNames.toLowerCase().includes(q)
    ) {
      continue;
    }
    const lastMsg = g.messages[g.messages.length - 1];
    const lastTs = lastMsg?.createdAtMs ?? g.createdAtMs;
    const rawPreview = lastMsg
      ? lastMsg.content.trim()
        ? `${lastMsg.senderName || (lastMsg.role === "user" ? t("我") : "AI")}: ${lastMsg.content.trim()}`
        : lastMsg.media && lastMsg.media.length > 0
          ? t("{0}: [附件 {1}]", lastMsg.senderName || "AI", lastMsg.media.length)
          : t("{0} 位成员协同", g.members.length)
      : t("{0} 个 AI 成员 · 点击进入协同", g.members.length);
    const active = viewMode === "groups" && state.activeGroupId === g.id;
    const needsAuth = groupHasNeedsAuth(g);
    const id = `group:${g.id}`;
    const pinned = desktopPinnedIds.has(id);
    const unread = getUnreadCount(unreadKeyForGroup(g.id));
    const activityMs = lastMsg?.createdAtMs ?? 0;

    entries.push({
      id,
      pinned,
      active,
      orderRank: 0,
      timeMs: lastTs,
      activityMs,
      html: `
        <div class="wx-chat-row ${active ? "active" : ""} ${pinned ? "pinned" : ""}" data-select-group-id="${escapeHtml(g.id)}" data-chat-entry-id="${escapeHtml(id)}" data-chat-pinned="${pinned ? "1" : "0"}" ${canDragChatRow(pinned) ? `draggable="true"` : ""}>
          <div class="wx-chat-avatar wx-group-avatar-wrap">
            ${renderGroupAvatarGrid(state, g)}
            ${unread > 0 ? renderUnreadBadgeHtml(unread) : needsAuth ? `<span class="wx-presence-dot offline" title="${tHtml("部分成员需重新认证")}">!</span>` : ""}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(g.name)}</span>
              <span class="wx-brand-tag group">${tHtml("群({0})", g.members.length)}</span>
              <span class="wx-chat-time">${escapeHtml(formatShortTime(lastTs))}</span>
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview">${escapeHtml(rawPreview)}</span>
              <button class="wx-pin-btn ${pinned ? "pinned" : ""}" data-desktop-pin-id="${escapeHtml(id)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${pinned ? t("已置顶") : t("置顶")}</button>
            </div>
          </div>
        </div>
      `,
    });
  }
  }

  for (const acc of state.accounts) {
    if (effectiveFilter !== "all" && effectiveFilter !== acc.providerId) continue;
    const prov = providerMap.get(acc.providerId);
    if (!prov || !prov.enabled) continue;
    const directChat = directChatMap.get(`${acc.providerId}:${acc.uuid}`);
    const lastDirect = directChat?.messages[directChat.messages.length - 1];
    const pageError = findAccountPageError(state, acc);
    const quotaState = resolveQuotaState(acc);
    if (
      q &&
      !acc.alias.toLowerCase().includes(q) &&
      !prov.name.toLowerCase().includes(q) &&
      !prov.shortName.toLowerCase().includes(q) &&
      !(acc.proxyUrl ?? "").toLowerCase().includes(q)
    ) {
      continue;
    }
    const active = viewMode === "provider" && isSameKey(state.activeAccount, acc);
    const switching = isSameKey(effectiveSwitchingKey(state), acc);
    const lightweight = usesNativeDirectStage(acc);
    const presence = resolveAccountPresence(state, acc);
    const sidebarQuota = buildSidebarQuotaSummary(acc, presence, quotaState);
    const id = `acc:${acc.providerId}:${acc.uuid}`;
    const pinned = desktopPinnedIds.has(id);
    const isAlertSub = presence.state === "offline" || presence.state === "limited";
    let preview = lightweight ? t("⚡ 轻量原生对话") : t("网页隔离会话");
    if (presence.state === "offline") {
      preview = pageError ? tBackend(pageError) : t("登录态失效，请重登");
    } else if (presence.state === "limited" && !lastDirect) {
      preview = t("已限额{0}", presence.resetText ? ` · ${presence.resetText}` : "");
    } else if (lastDirect) {
      preview = lastDirect.content.trim()
        ? `${lastDirect.role === "user" ? t("我: ") : ""}${lastDirect.content.trim()}`
        : t("[附件 {0}]", lastDirect.media?.length ?? 1);
    } else if (!sidebarQuota && acc.quotaText) {
      preview = tBackend(acc.quotaText);
    } else if (sidebarQuota) {
      preview = lightweight ? t("点击开始对话") : t("点击打开会话");
    }
    const timeMs = lastDirect?.createdAtMs ?? acc.createdAtMs;
    const timeText = lastDirect ? formatShortTime(lastDirect.createdAtMs) : "";
    const unread = getUnreadCount(unreadKeyForAccount(acc.providerId, acc.uuid));
    const activityMs = lastDirect?.createdAtMs ?? 0;

    entries.push({
      id,
      pinned,
      active,
      orderRank: 1,
      timeMs,
      activityMs,
      html: `
        <div class="wx-chat-row ${active ? "active" : ""} ${switching ? "switching" : ""} ${pinned ? "pinned" : ""} ${presence.state === "limited" ? "is-limited" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-switch-uuid="${escapeHtml(acc.uuid)}" data-chat-entry-id="${escapeHtml(id)}" data-chat-pinned="${pinned ? "1" : "0"}" ${canDragChatRow(pinned) ? `draggable="true"` : ""}>
          <div class="wx-chat-avatar ${isAlertSub ? "warn" : ""}">
            ${(() => {
              const av = resolveAccountAvatarUrl(acc);
              return av ? `<img src="${escapeHtml(av)}" alt="" class="wx-avatar-img" />` : `<span>${escapeHtml(computeAvatarText(acc))}</span>`;
            })()}
            <span class="wx-micro-badge">${renderProviderLogo(prov, "wx-micro-logo")}</span>
            ${unread > 0 ? renderUnreadBadgeHtml(unread) : renderPresencePip(presence)}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
              <span class="wx-brand-tag ${lightweight ? "proto" : "web"}">${escapeHtml(localizeProviderShortName(prov))}${lightweight ? t(" ⚡协议") : t(" · 网页")}</span>
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview ${presence.state === "limited" ? "limited" : isAlertSub ? "warn" : ""}">${escapeHtml(preview)}</span>
              <span class="wx-chat-sub-ops">
                <button class="wx-pin-btn ${pinned ? "pinned" : ""}" data-desktop-pin-id="${escapeHtml(id)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${pinned ? t("已置顶") : t("置顶")}</button>
                <button class="wx-chat-del-btn ${presence.state === "offline" ? "always-show" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("移除该账号")}" type="button">${ICON_TRASH}</button>
              </span>
            </div>
            ${renderSidebarQuotaStrip(acc, sidebarQuota)}
          </div>
        </div>
      `,
    });
  }

  for (const ext of state.externalAgents ?? []) {
    if (effectiveFilter !== "all" && effectiveFilter !== "external") continue;
    const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
    if (
      q &&
      !ext.name.toLowerCase().includes(q) &&
      !(ext.model || "").toLowerCase().includes(q) &&
      !(ext.command || "").toLowerCase().includes(q)
    ) {
      continue;
    }
    const directChat = directChatMap.get(`${pid}:${ext.id}`);
    const lastDirect = directChat?.messages[directChat.messages.length - 1];
    const active =
      viewMode === "provider" &&
      state.activeAccount?.providerId === pid &&
      state.activeAccount?.uuid === ext.id;
    const id = `ext:${ext.id}`;
    const pinned = desktopPinnedIds.has(id);
    const preview = lastDirect?.content.trim()
      ? `${lastDirect.role === "user" ? t("我: ") : ""}${lastDirect.content.trim()}`
      : ext.kind === "openai_api"
        ? ext.model || ext.baseUrl || "OpenAI API"
        : [ext.command, ...ext.args].join(" ") || t("本地 CLI");
    const timeMs = lastDirect?.createdAtMs ?? ext.createdAtMs;
    const timeText = lastDirect ? formatShortTime(lastDirect.createdAtMs) : "";
    const activityMs = lastDirect?.createdAtMs ?? 0;
    const unread = getUnreadCount(unreadKeyForAccount(pid, ext.id));

    entries.push({
      id,
      pinned,
      active,
      orderRank: 2,
      timeMs,
      activityMs,
      html: `
        <div class="wx-chat-row ${active ? "active" : ""} ${pinned ? "pinned" : ""}" data-desktop-ext-id="${escapeHtml(ext.id)}" data-chat-entry-id="${escapeHtml(id)}" data-chat-pinned="${pinned ? "1" : "0"}" ${canDragChatRow(pinned) ? `draggable="true"` : ""}>
          <div class="wx-chat-avatar wx-ext-avatar">
            <span>${escapeHtml(Array.from(ext.name.trim())[0] || "A")}</span>
            ${active ? `<span class="wx-online-pip"></span>` : ""}
            ${renderUnreadBadgeHtml(unread)}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(ext.name)}</span>
              <span class="wx-brand-tag ext">${ext.kind === "openai_api" ? "API" : "CLI"}</span>
              ${renderExternalAgentLocationBadges(state, ext)}
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview">${escapeHtml(preview)}</span>
              <button class="wx-pin-btn ${pinned ? "pinned" : ""}" data-desktop-pin-id="${escapeHtml(id)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${pinned ? t("已置顶") : t("置顶")}</button>
            </div>
          </div>
        </div>
      `,
    });
  }

  sortChatEntries(entries);

  const searchHits = q
    ? searchAllMessages(state, query).filter((h) => matchesChatFilterForHit(h, effectiveFilter))
    : [];
  const hitsHtml =
    searchHits.length > 0
      ? `
        <div class="wx-search-hits-section">
          <div class="wx-search-hits-title">${tHtml("聊天记录 ({0})", searchHits.length)}</div>
          ${searchHits
            .map((h) => {
              const attrs =
                h.kind === "group"
                  ? `data-jump-hit-group="${escapeHtml(h.groupId!)}" data-jump-msg-id="${escapeHtml(h.msgId)}"`
                  : `data-jump-hit-provider="${escapeHtml(h.providerId!)}" data-jump-hit-uuid="${escapeHtml(h.accountUuid!)}" data-jump-hit-topic="${escapeHtml(h.topicId ?? "")}" data-jump-msg-id="${escapeHtml(h.msgId)}"`;
              return `
                <button class="wx-search-hit-row" ${attrs} type="button">
                  <div class="wx-search-hit-top">
                    <span class="wx-search-hit-name">${escapeHtml(h.title)}</span>
                    <span class="wx-brand-tag">${escapeHtml(h.badge)}</span>
                    <span class="wx-chat-time">${escapeHtml(formatShortTime(h.createdAtMs))}</span>
                  </div>
                  <div class="wx-search-hit-snippet">${escapeHtml(h.snippet)}</div>
                </button>
              `;
            })
            .join("")}
        </div>
      `
      : "";

  if (entries.length === 0 && searchHits.length === 0) {
    if (effectiveFilter !== "all") {
      const filterProv = providerMap.get(effectiveFilter);
      return `
        <div class="wx-empty-col">
          <div class="wx-empty-text">${tHtml("当前分类下暂无匹配会话")}</div>
          <div class="wx-empty-actions">
            ${filterProv && filterProv.enabled && !isUnsupportedProvider(filterProv) ? `<button class="wx-pill-btn primary" data-desktop-quick-add="${escapeHtml(filterProv.id)}" type="button">${tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(filterProv)))}</button>` : ""}
            <button class="wx-pill-btn ${filterProv && filterProv.enabled && !isUnsupportedProvider(filterProv) ? "" : "primary"}" data-chat-filter="all" type="button">${tHtml("查看全部会话")}</button>
          </div>
        </div>
      `;
    }
    return `
      <div class="wx-empty-col">
        <div class="wx-empty-text">${q ? t("未找到匹配的会话或聊天记录") : t("暂无账号或群聊")}</div>
        <div class="wx-empty-actions">
          <button class="wx-pill-btn primary" data-desktop-quick-action="create-group" type="button">${tHtml("+ 发起群聊")}</button>
          <button class="wx-pill-btn" data-desktop-quick-add="cue" type="button">${tHtml("+ 添加账号")}</button>
        </div>
      </div>
    `;
  }

  return `<div class="wx-chat-list">${entries.map((e) => e.html).join("")}${hitsHtml}</div>`;
}

function renderDesktopContactsTab(
  state: ManagerSnapshot,
  provider: ProviderInfo,
  query: string
): string {
  const q = query.trim().toLowerCase();
  const enabledProviders = state.providers.filter((p) => p.enabled);
  const canReorder =
    modal.kind === "none" && state.conflicts.length === 0 && !busy;

  const sectionsHtml = enabledProviders
    .map((p, pIdx) => {
      const pAccounts = state.accounts.filter((a) => a.providerId === p.id);
      const filtered = q
        ? pAccounts.filter(
            (a) =>
              a.alias.toLowerCase().includes(q) ||
              p.name.toLowerCase().includes(q) ||
              p.shortName.toLowerCase().includes(q) ||
              (a.proxyUrl ?? "").toLowerCase().includes(q)
          )
        : pAccounts;
      if (q && filtered.length === 0 && !p.name.toLowerCase().includes(q)) {
        return "";
      }
      const groupKey = `provider:${p.id}`;
      const collapsed = !q && desktopCollapsedGroups.has(groupKey);
      const isSelectedProv = p.id === provider.id;
      const canReorderProv = !q && canReorder && enabledProviders.length > 1;
      const canReorderAccs = !q && canReorder && filtered.length > 1;

      return `
        <div class="wx-contact-section ${isSelectedProv ? "current-prov" : ""} ${isUnsupportedProvider(p) ? "is-unsupported" : ""}">
          <div class="wx-group-head" data-toggle-desktop-group="${escapeHtml(groupKey)}">
            <span class="wx-chevron">${collapsed ? ICON_CHEVRON_RIGHT : ICON_CHEVRON_DOWN}</span>
            <span class="wx-group-logo-wrap">${renderProviderLogo(p, "wx-group-logo")}</span>
            <span class="wx-group-title">${escapeHtml(localizeProviderName(p))}</span>
            <span class="wx-group-count">${filtered.length}</span>
            ${canReorderProv ? `
              <div class="reorder-stack section-reorder-stack">
                <button class="reorder-btn" data-move-provider-id="${escapeHtml(p.id)}" data-move-dir="up" title="${tHtml("上移")}" aria-label="${tHtml("上移")}" type="button" ${pIdx === 0 ? "disabled" : ""}>▲</button>
                <button class="reorder-btn" data-move-provider-id="${escapeHtml(p.id)}" data-move-dir="down" title="${tHtml("下移")}" aria-label="${tHtml("下移")}" type="button" ${pIdx === enabledProviders.length - 1 ? "disabled" : ""}>▼</button>
              </div>
            ` : ""}
            ${p.isCustom ? `<button class="wx-group-add-btn danger" data-delete-custom-provider="${escapeHtml(p.id)}" title="${tHtml("删除自定义站点「{0}」", escapeHtml(localizeProviderName(p)))}" type="button">${ICON_TRASH}</button>` : ""}
            <button class="wx-group-add-btn ${isUnsupportedProvider(p) ? "is-unsupported" : ""}" data-desktop-add-provider="${escapeHtml(p.id)}" title="${isUnsupportedProvider(p) ? tHtml("暂未支持") : tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(p)))}" type="button" ${isUnsupportedProvider(p) ? `disabled aria-disabled="true"` : ""}>${ICON_PLUS}</button>
          </div>
          ${
            collapsed
              ? ""
              : `<div class="wx-contact-items">
                  ${
                    filtered.length === 0
                      ? isUnsupportedProvider(p)
                        ? `<div class="wx-contact-empty is-unsupported">${tHtml("暂未支持")}</div>`
                        : `<div class="wx-contact-empty" data-desktop-add-provider="${escapeHtml(p.id)}">${tHtml("点击添加第一个 {0} 账号", escapeHtml(localizeProviderShortName(p)))}</div>`
                      : filtered
                          .map((acc, aIdx) => {
                            const active = viewMode === "provider" && isSameKey(state.activeAccount, acc);
                            const switching = isSameKey(effectiveSwitchingKey(state), acc);
                            const quotaState = resolveQuotaState(acc);
                            const pageError = findAccountPageError(state, acc);
                            const presence = resolveAccountPresence(state, acc);
                            const sidebarQuota = buildSidebarQuotaSummary(acc, presence, quotaState);
                            const isAlertSub = presence.state === "offline" || presence.state === "limited";
                            const poolSummary = resolveAccountPoolSummary(state, acc);
                            const poolRouteText = poolSummary
                              ? poolSummary.pinnedNodeName
                                ? t("池:{0}·{1}", poolSummary.poolName, poolSummary.pinnedNodeName)
                                : t("池:{0}", poolSummary.poolName)
                              : acc.proxyUrl
                                ? t("独立代理")
                                : "";
                            const statusSub =
                              presence.state === "offline"
                                ? (pageError ? tBackend(pageError) : t("需重登"))
                                : !sidebarQuota
                                  ? presence.state === "limited"
                                    ? t("已限额{0}", presence.resetText ? ` · ${presence.resetText}` : "")
                                    : acc.quotaText ? tBackend(acc.quotaText) : ""
                                  : "";
                            const subParts = [
                              statusSub,
                              poolRouteText,
                              usesNativeDirectStage(acc) ? t("⚡协议") : t("网页"),
                            ].filter(Boolean);
                            return `
                              <div class="wx-contact-row account-row ${active ? "active" : ""} ${switching ? "switching" : ""} ${presence.state === "limited" ? "is-limited" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-switch-uuid="${escapeHtml(acc.uuid)}" ${canReorderAccs ? `draggable="true"` : ""}>
                                <div class="wx-contact-avatar ${isAlertSub ? "warn" : ""}">
                                  ${(() => {
                                    const av = resolveAccountAvatarUrl(acc);
                                    return av ? `<img src="${escapeHtml(av)}" alt="" class="wx-avatar-img" />` : `<span>${escapeHtml(computeAvatarText(acc))}</span>`;
                                  })()}
                                  ${renderPresencePip(presence)}
                                </div>
                                <div class="wx-contact-meta">
                                  <div class="wx-contact-name-row">
                                    <span class="wx-contact-name">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
                                  </div>
                                  <div class="wx-contact-sub ${presence.state === "limited" ? "limited" : isAlertSub ? "warn" : ""}">${escapeHtml(subParts.join(" · ") || t("点击打开会话"))}</div>
                                  ${renderSidebarQuotaStrip(acc, sidebarQuota)}
                                </div>
                                <div class="wx-row-ops row-ops">
                                  ${canReorderAccs ? `
                                    <div class="reorder-stack">
                                      <button class="reorder-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-move-uuid="${escapeHtml(acc.uuid)}" data-move-dir="up" title="${tHtml("上移")}" aria-label="${tHtml("上移")}" type="button" ${aIdx === 0 ? "disabled" : ""}>▲</button>
                                      <button class="reorder-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-move-uuid="${escapeHtml(acc.uuid)}" data-move-dir="down" title="${tHtml("下移")}" aria-label="${tHtml("下移")}" type="button" ${aIdx === filtered.length - 1 ? "disabled" : ""}>▼</button>
                                    </div>
                                  ` : ""}
                                  <button class="wx-row-op-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-rename-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("编辑")}" type="button">${ICON_EDIT}</button>
                                  <button class="wx-row-op-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("移除")}" type="button">${ICON_TRASH}</button>
                                </div>
                              </div>
                            `;
                          })
                          .join("")
                  }
                </div>`
          }
        </div>
      `;
    })
    .join("");

  const extAgents = (state.externalAgents ?? []).filter(
    (e) =>
      !q ||
      e.name.toLowerCase().includes(q) ||
      (e.model || "").toLowerCase().includes(q) ||
      (e.command || "").toLowerCase().includes(q)
  );
  const extCollapsed = !q && desktopCollapsedGroups.has("ext:all");
  const extSectionHtml = `
    <div class="wx-contact-section">
      <div class="wx-group-head" data-toggle-desktop-group="ext:all">
        <span class="wx-chevron">${extCollapsed ? ICON_CHEVRON_RIGHT : ICON_CHEVRON_DOWN}</span>
        <span class="wx-group-icon-pill ext">AI</span>
        <span class="wx-group-title">${tHtml("内置大脑 · API / CLI")}</span>
        <span class="wx-group-count">${extAgents.length}</span>
        <button class="wx-group-add-btn" data-desktop-quick-action="external" title="${tHtml("管理 API / CLI")}" type="button">${ICON_EDIT}</button>
      </div>
      ${
        extCollapsed
          ? ""
          : `<div class="wx-contact-items">
              ${
                extAgents.length === 0
                  ? `<div class="wx-contact-empty" data-desktop-quick-action="external">${tHtml("点击接入 OpenAI API 或本地 CLI")}</div>`
                  : extAgents
                      .map((e) => {
                        const pid: ProviderId = e.kind === "openai_api" ? "api" : "cli";
                        const active =
                          viewMode === "provider" &&
                          state.activeAccount?.providerId === pid &&
                          state.activeAccount?.uuid === e.id;
                        return `
                          <div class="wx-contact-row ${active ? "active" : ""}" data-desktop-ext-id="${escapeHtml(e.id)}">
                            <div class="wx-contact-avatar wx-ext-avatar">
                              <span>${escapeHtml(Array.from(e.name.trim())[0] || "A")}</span>
                              ${active ? `<span class="wx-online-pip"></span>` : ""}
                            </div>
                            <div class="wx-contact-meta">
                              <div class="wx-contact-name-row">
                                <span class="wx-contact-name">${escapeHtml(e.name)}</span>
                                <span class="wx-brand-tag ext">${e.kind === "openai_api" ? "API" : "CLI"}</span>
                                ${renderExternalAgentLocationBadges(state, e)}
                              </div>
                              <div class="wx-contact-sub">${escapeHtml(e.kind === "openai_api" ? e.model || e.baseUrl : [e.command, ...e.args].join(" "))}</div>
                            </div>
                          </div>
                        `;
                      })
                      .join("")
              }
            </div>`
      }
    </div>
  `;

  const matchedGroups = state.groupChats.filter(
    (g) => !q || g.name.toLowerCase().includes(q)
  );
  const groupsCollapsed = !q && desktopCollapsedGroups.has("groups:all");
  const groupsSectionHtml = `
    <div class="wx-contact-section">
      <div class="wx-group-head" data-toggle-desktop-group="groups:all">
        <span class="wx-chevron">${groupsCollapsed ? ICON_CHEVRON_RIGHT : ICON_CHEVRON_DOWN}</span>
        <span class="wx-group-icon-pill group">${ICON_GROUP}</span>
        <span class="wx-group-title">${tHtml("多 AI 协同群聊")}</span>
        <span class="wx-group-count">${matchedGroups.length}</span>
        <button class="wx-group-add-btn" data-desktop-quick-action="create-group" title="${tHtml("发起新群聊")}" type="button">${ICON_PLUS}</button>
      </div>
      ${
        groupsCollapsed
          ? ""
          : `<div class="wx-contact-items">
              ${
                matchedGroups.length === 0
                  ? `<div class="wx-contact-empty" data-desktop-quick-action="create-group">${tHtml("点击发起第一个多 AI 群聊")}</div>`
                  : matchedGroups
                      .map((g, gIdx) => {
                        const active = viewMode === "groups" && state.activeGroupId === g.id;
                        const canReorderGroups = !q && canReorder && matchedGroups.length > 1;
                        return `
                          <div class="wx-contact-row group-row ${active ? "active" : ""}" data-select-group-id="${escapeHtml(g.id)}">
                            <div class="wx-contact-avatar wx-group-avatar-wrap">
                              ${renderGroupAvatarGrid(state, g, "mini")}
                            </div>
                            <div class="wx-contact-meta">
                              <div class="wx-contact-name-row">
                                <span class="wx-contact-name">${escapeHtml(g.name)}</span>
                              </div>
                              <div class="wx-contact-sub">${tHtml("{0} 个成员 · {1} 条消息", g.members.length, g.messages.length + (state.historyStarts?.[`group:${g.id}`] ?? 0))}</div>
                            </div>
                            ${canReorderGroups ? `
                              <div class="wx-row-ops row-ops">
                                <div class="reorder-stack">
                                  <button class="reorder-btn" data-move-group-id="${escapeHtml(g.id)}" data-move-dir="up" title="${tHtml("上移")}" aria-label="${tHtml("上移")}" type="button" ${gIdx === 0 ? "disabled" : ""}>▲</button>
                                  <button class="reorder-btn" data-move-group-id="${escapeHtml(g.id)}" data-move-dir="down" title="${tHtml("下移")}" aria-label="${tHtml("下移")}" type="button" ${gIdx === matchedGroups.length - 1 ? "disabled" : ""}>▼</button>
                                </div>
                              </div>
                            ` : ""}
                          </div>
                        `;
                      })
                      .join("")
              }
            </div>`
      }
    </div>
  `;

  const alertCount = collectDashboardAlertItems(state).length;
  return `
    <div class="wx-contacts-toolbar">
      <button id="smart-switch-btn" class="wx-tool-chip" title="${tHtml("智能切到 {0} 最高额度账号", escapeHtml(localizeProviderShortName(provider)))}" type="button">${ICON_BOLT}<span>${tHtml("智能切号")}</span></button>
      <button id="sort-quota-btn" class="wx-tool-chip" title="${tHtml("按剩余额度降序排列 {0}", escapeHtml(localizeProviderShortName(provider)))}" type="button">${ICON_SORT}<span>${tHtml("额度排序")}</span></button>
      <button id="sync-all-btn" class="wx-tool-chip" title="${tHtml("刷新全平台可用额度")}" type="button">${ICON_REFRESH}<span>${tHtml("刷额度")}</span></button>
      <button id="open-dashboard-btn" class="wx-tool-chip ${alertCount > 0 ? "has-alert" : ""}" title="${tHtml("额度与登录态总览看板")}" type="button"><span>${tHtml("总览")}</span>${alertCount > 0 ? `<span class="wx-tool-alert-dot">${alertCount > 99 ? "99+" : alertCount}</span>` : ""}</button>
      <button class="wx-tool-chip" data-desktop-quick-action="custom-provider" title="${tHtml("添加自定义隔离网页站点")}" type="button">${ICON_PLUS}<span>${tHtml("自定义站点")}</span></button>
    </div>
    <div class="wx-contacts-scroll-body">
      ${sectionsHtml}
      ${extSectionHtml}
      ${groupsSectionHtml}
    </div>
  `;
}

function renderDesktopPoolsTab(state: ManagerSnapshot, query: string): string {
  const pools = state.proxyPools ?? [];
  const q = query.trim().toLowerCase();
  const filtered = q
    ? pools.filter(
        (p) =>
          p.name.toLowerCase().includes(q) ||
          p.proxies.some((x) => x.toLowerCase().includes(q)) ||
          (p.subscriptionUrl ?? "").toLowerCase().includes(q) ||
          (p.subscriptionNodes ?? []).some((n) => n.name.toLowerCase().includes(q)) ||
          (p.timezone ?? "").toLowerCase().includes(q)
      )
    : pools;
  const boundCountByPool = new Map<string, AccountRecord[]>();
  for (const acc of state.accounts) {
    if (acc.proxyPoolId) {
      const arr = boundCountByPool.get(acc.proxyPoolId) ?? [];
      arr.push(acc);
      boundCountByPool.set(acc.proxyPoolId, arr);
    }
  }
  const directCustomProxies = state.accounts.filter(
    (a) =>
      !a.proxyPoolId &&
      a.proxyUrl &&
      (!q ||
        a.alias.toLowerCase().includes(q) ||
        a.proxyUrl.toLowerCase().includes(q))
  );

  return `
    <div class="wx-pools-col">
      <div class="wx-pools-head-card">
        <div>
          <div class="wx-pools-title">${tHtml("全局代理池")}</div>
          <div class="wx-pools-sub">${tHtml("共 {0} 个代理池 · 自动健康检查与轮询隔离", pools.length)}</div>
        </div>
        <button id="proxy-pool-btn" class="wx-pill-btn primary" type="button">${tHtml("管理代理池")}</button>
      </div>
      ${
        filtered.length === 0
          ? `<div class="wx-empty-col">
               <div class="wx-empty-text">${q ? t("未找到匹配的代理池") : t("尚未创建代理池")}</div>
               <button class="wx-pill-btn primary" data-desktop-quick-action="proxy-pool-create" type="button">${tHtml("+ 新建代理池")}</button>
             </div>`
          : `<div class="wx-pool-list">
              ${filtered
                .map((pool) => {
                  const bound = boundCountByPool.get(pool.id) ?? [];
                  const subCount = (pool.subscriptionNodes ?? []).filter((n) => n.enabled).length;
                  const totalNodes = pool.proxies.length + subCount;
                  return `
                    <div class="wx-pool-card" data-edit-proxy-pool-id="${escapeHtml(pool.id)}">
                      <div class="wx-pool-card-top">
                        <span class="wx-pool-name">${escapeHtml(pool.name)}</span>
                        <span class="wx-brand-tag">${tHtml("{0} 节点{1}", totalNodes, subCount > 0 ? t(" · 含订阅") : "")}</span>
                      </div>
                      <div class="wx-pool-meta">
                        <span>${tHtml("时区: {0}", escapeHtml(pool.timezone || t("跟随系统")))}</span>
                        <span>${tHtml("已绑 {0} 账号", bound.length)}</span>
                      </div>
                      ${
                        bound.length > 0
                          ? `<div class="wx-pool-accounts">${bound
                              .slice(0, 4)
                              .map((a) => `<span class="wx-pool-acc-chip">${escapeHtml(a.alias)}</span>`)
                              .join("")}${bound.length > 4 ? `<span class="wx-pool-acc-chip">+${bound.length - 4}</span>` : ""}</div>`
                          : ""
                      }
                    </div>
                  `;
                })
                .join("")}
            </div>`
      }
      ${
        directCustomProxies.length > 0
          ? `<div class="wx-pool-standalone">
               <div class="wx-group-title">${tHtml("独立代理账号 ({0})", directCustomProxies.length)}</div>
               ${directCustomProxies
                 .map(
                   (a) => `
                 <div class="wx-contact-row" data-provider-id="${escapeHtml(a.providerId)}" data-switch-uuid="${escapeHtml(a.uuid)}">
                   <div class="wx-contact-avatar"><span>${escapeHtml(computeAvatarText(a))}</span></div>
                   <div class="wx-contact-meta">
                     <div class="wx-contact-name">${escapeHtml(a.alias)}</div>
                     <div class="wx-contact-sub">${escapeHtml(a.proxyUrl || "")}</div>
                   </div>
                 </div>
               `
                 )
                 .join("")}
             </div>`
          : ""
      }
    </div>
  `;
}

function renderDesktopNotesTab(state: ManagerSnapshot, query: string): string {
  const notes = state.notes ?? [];
  const q = query.trim().toLowerCase();
  const filtered = q
    ? notes.filter(
        (n) =>
          n.title.toLowerCase().includes(q) ||
          n.content.toLowerCase().includes(q) ||
          (n.tags ?? []).some((tg) => tg.toLowerCase().includes(q)) ||
          (n.sourceLabel ?? "").toLowerCase().includes(q)
      )
    : notes;
  return `
    <div class="wx-pools-col">
      <div class="wx-pools-head-card">
        <div>
          <div class="wx-pools-title">${tHtml("全局笔记本")}</div>
          <div class="wx-pools-sub">${tHtml("共 {0} 篇笔记 · 支持随账号加密云同步", notes.length)}</div>
        </div>
        <button id="notes-new-btn" class="wx-pill-btn primary" type="button">${tHtml("+ 新建笔记")}</button>
      </div>
      <label class="ai-note-toggle-row ${state.settings.aiNoteAccessEnabled ? "is-on" : ""}">
        <span class="ai-note-toggle-text">
          <strong>${tHtml("允许 AI 读写笔记本")}</strong>
          <small>${state.settings.aiNoteAccessEnabled ? tHtml("已开启：单聊与群聊 AI 可读取目录、新建/追加或申请改写笔记") : tHtml("已关闭：AI 不会感知或修改你的笔记")}</small>
        </span>
        <input type="checkbox" class="setting-checkbox" data-ai-note-access-toggle="1" ${state.settings.aiNoteAccessEnabled ? "checked" : ""} />
      </label>
      ${
        filtered.length === 0
          ? `<div class="wx-empty-col">
               <div class="wx-empty-text">${q ? t("未找到匹配的笔记") : t("暂无笔记，可从 AI 回复一键收藏或点击新建")}</div>
               ${!q ? `<button class="wx-pill-btn primary" data-desktop-quick-action="new-note" type="button">${tHtml("+ 新建第一篇笔记")}</button>` : ""}
             </div>`
          : `<div class="wx-note-list">
              ${filtered
                .map((n) => {
                  const preview = n.content.replace(/\s+/g, " ").trim().slice(0, 90);
                  const tagsHtml = (n.tags ?? [])
                    .slice(0, 3)
                    .map((tg) => `<span class="wx-note-tag">#${escapeHtml(tg)}</span>`)
                    .join("");
                  return `
                    <div class="wx-note-card ${n.pinned ? "is-pinned" : ""}" data-open-note-id="${escapeHtml(n.id)}">
                      <div class="wx-note-card-top">
                        <span class="wx-note-title">${n.pinned ? `<span class="wx-note-pin" title="${tHtml("已置顶")}">★</span>` : ""}${escapeHtml(n.title)}</span>
                        <span class="wx-note-time">${escapeHtml(formatShortTime(n.updatedAtMs))}</span>
                      </div>
                      ${preview ? `<div class="wx-note-preview">${escapeHtml(preview)}</div>` : ""}
                      ${tagsHtml || n.sourceLabel ? `<div class="wx-note-meta">${tagsHtml}${n.sourceLabel ? `<span class="wx-note-src">${escapeHtml(n.sourceLabel)}</span>` : ""}</div>` : ""}
                    </div>
                  `;
                })
                .join("")}
            </div>`
      }
    </div>
  `;
}

function renderDesktopMiddleColumn(state: ManagerSnapshot, provider: ProviderInfo): string {
  const extTab = findDesktopExtensionTab(desktopTab);
  const extCtx = extTab ? buildDesktopExtensionContext(state) : null;
  let bodyHtml = "";
  if (extTab && extCtx) {
    bodyHtml = extTab.renderList(extCtx);
  } else if (desktopTab === "chats") {
    bodyHtml = renderDesktopChatsTab(state, desktopSearchQuery);
  } else if (desktopTab === "contacts") {
    bodyHtml = renderDesktopContactsTab(state, provider, desktopSearchQuery);
  } else if (desktopTab === "notes") {
    bodyHtml = renderDesktopNotesTab(state, desktopSearchQuery);
  } else {
    bodyHtml = renderDesktopPoolsTab(state, desktopSearchQuery);
  }
  const placeholder =
    extTab && extCtx
      ? extTab.searchPlaceholder(extCtx)
      : desktopTab === "chats"
        ? t("搜索会话、AI 或群聊...")
        : desktopTab === "contacts"
          ? t("搜索平台、账号、代理...")
          : desktopTab === "notes"
            ? t("搜索笔记标题、正文或标签...")
            : t("搜索代理池或节点...");

  let plusTitle = t("快速新建");
  if (extTab && extCtx) {
    plusTitle = extTab.plusTitle(extCtx);
  } else if (desktopTab === "notes") {
    plusTitle = t("新建笔记");
  } else if (desktopTab === "pools") {
    plusTitle = t("新建代理池");
  } else if (desktopTab === "chats") {
    const effective = resolveEffectiveChatFilter(buildChatPlatformFilterPills(state));
    if (effective === "group") {
      plusTitle = t("发起群聊");
    } else if (effective === "external") {
      plusTitle = t("管理 API / CLI 成员");
    } else if (effective !== "all") {
      const targetProv = state.providers.find((p) => p.id === effective);
      plusTitle = targetProv
        ? t("新增 {0} 账号", localizeProviderShortName(targetProv))
        : t("新增账号");
    }
  }

  return `
    <section class="middle-column wx-middle-col">
      <div class="wx-search-bar" data-wx-drag="1">
        <div class="wx-search-box">
          <span class="wx-search-icon">${ICON_SEARCH}</span>
          <input id="desktop-search-input" class="wx-search-input" type="text" placeholder="${placeholder}" value="${escapeHtml(desktopSearchQuery)}" autocomplete="off" />
          ${desktopSearchQuery ? `<button id="desktop-search-clear" class="wx-search-clear" title="${tHtml("清除搜索")}" type="button">×</button>` : ""}
        </div>
        ${
          desktopTab === "chats"
            ? `<button id="desktop-chat-sort-toggle-btn" class="wx-plus-btn wx-sort-toggle-btn ${desktopChatSortMode === "recent" ? "active" : ""}" data-chat-sort-toggle="1" title="${desktopChatSortMode === "recent" ? tHtml("当前：新消息置前（点击切回固定顺序）") : tHtml("当前：固定顺序，可拖动排序（点击切为新消息置前）")}" aria-label="${tHtml("消息列表排序")}" type="button">${ICON_SORT}</button>`
            : ""
        }
        <button id="desktop-quick-plus-btn" class="wx-plus-btn ${desktopQuickMenuOpen ? "active" : ""}" title="${escapeHtml(plusTitle)}" type="button">${ICON_PLUS}</button>
      </div>
      ${renderDesktopQuickMenu(state)}
      ${renderConflictsHtml(state)}
      <div class="wx-list-scroll account-list">
        ${bodyHtml}
      </div>
      <div id="wx-list-resizer" class="wx-col-resizer wx-list-resizer" title="${tHtml("拖拽缩放账号列表宽度（双击恢复默认，拖至最左收起）")}"></div>
    </section>
  `;
}

function renderDesktopDetailDrawer(
  state: ManagerSnapshot,
  _provider: ProviderInfo,
  isGroupsView: boolean
): string {
  const closeHeader = `
    <div class="wx-drawer-header">
      <span>${tHtml("详情信息")}</span>
      <button id="desktop-drawer-close-btn" class="wx-drawer-close" title="${tHtml("收起详情")}" type="button">×</button>
    </div>
  `;

  if (isGroupsView) {
    const group =
      state.groupChats.find((g) => g.id === state.activeGroupId) ??
      state.groupChats[0] ??
      null;
    if (!group) return "";
    const modeLabel =
      group.workflowMode === "commander"
        ? t("指挥官派活")
        : group.workflowMode === "review"
          ? t("串行交叉评审")
          : group.workflowMode === "a2a_relay"
            ? t("接力协同 (A2A)")
            : t("并行广播");
    return `
      <aside class="wx-detail-drawer">
        ${closeHeader}
        <div class="wx-drawer-body">
          <div class="wx-drawer-card">
            <div class="wx-drawer-title-row">
              <span class="wx-drawer-name">${escapeHtml(group.name)}</span>
              <span class="wx-brand-tag group">${escapeHtml(modeLabel)}</span>
            </div>
            <div class="wx-drawer-kv"><span>${tHtml("成员数量")}</span><strong>${tHtml("{0} 个", group.members.length)}</strong></div>
            <div class="wx-drawer-kv"><span>${tHtml("消息总数")}</span><strong>${tHtml("{0} 条", group.messages.length + (state.historyStarts?.[`group:${group.id}`] ?? 0))}</strong></div>
            <div class="wx-drawer-kv"><span>${tHtml("共享技能")}</span><strong>${tHtml("{0} 启用", group.sharedSkills.filter((s) => s.enabled).length)}</strong></div>
          </div>
          <div class="wx-drawer-section-title">${tHtml("群成员 ({0})", group.members.length)}</div>
          <div class="wx-drawer-member-grid">
            ${group.members
              .map((m) => {
                const meta = resolveMemberMeta(state, m);
                const role = group.memberRoles.find(
                  (r) => sameAccountKey(r.member, m)
                )?.role;
                const memberAttr = isExternalProviderId(m.providerId)
                  ? `data-desktop-ext-id="${escapeHtml(m.uuid)}"`
                  : `data-provider-id="${escapeHtml(m.providerId)}" data-switch-uuid="${escapeHtml(m.uuid)}"`;
                const ch = Array.from((meta.alias || "A").trim())[0] || "A";
                const accRec = !isExternalProviderId(m.providerId) ? findAccountRecord(state, m) : undefined;
                const mPresence = accRec ? resolveAccountPresence(state, accRec) : null;
                return `
                  <button class="wx-drawer-grid-item" ${memberAttr} title="${escapeHtml(`${meta.alias} (${meta.providerShort})${role ? ` · ${role}` : ""}`)}" type="button">
                    <span class="wx-drawer-grid-avatar">
                      ${(() => {
                        const av = resolveAccountAvatarUrl(accRec);
                        return av ? `<img src="${escapeHtml(av)}" alt="" class="wx-avatar-img" />` : `<span>${escapeHtml(ch.toUpperCase())}</span>`;
                      })()}
                      ${mPresence ? renderPresencePip(mPresence) : ""}
                    </span>
                    <span class="wx-drawer-grid-name">${escapeHtml(meta.alias)}</span>
                  </button>
                `;
              })
              .join("")}
            <button id="drawer-group-edit-add-btn" class="wx-drawer-grid-item add" title="${tHtml("添加 / 调整群成员")}" type="button">
              <span class="wx-drawer-grid-avatar add">${ICON_PLUS}</span>
              <span class="wx-drawer-grid-name">${tHtml("调整")}</span>
            </button>
          </div>
          ${
            group.sharedContext.trim()
              ? `<div class="wx-drawer-section-title">${tHtml("共享上下文")}</div>
                 <div class="wx-drawer-context-box">${escapeHtml(group.sharedContext.trim())}</div>`
              : ""
          }
          <div class="wx-drawer-section-title">${tHtml("群操作")}</div>
          <div class="wx-drawer-actions">
            <button id="drawer-group-edit-btn" class="wx-drawer-btn" type="button">${tHtml("编辑群名与成员")}</button>
            <button id="drawer-group-knowledge-btn" class="wx-drawer-btn" type="button">${tHtml("配置共享上下文与技能")}</button>
            <button class="wx-drawer-btn" data-desktop-pin-id="${escapeHtml(`group:${group.id}`)}" type="button">${desktopPinnedIds.has(`group:${group.id}`) ? t("取消置顶群聊") : t("置顶该群聊")}</button>
            <button id="drawer-group-export-btn" class="wx-drawer-btn" type="button" ${group.messages.length === 0 ? "disabled" : ""}>${tHtml("导出聊天记录 (MD)")}</button>
            <button id="drawer-group-clear-btn" class="wx-drawer-btn" type="button" ${group.messages.length === 0 ? "disabled" : ""}>${tHtml("清空群聊记录")}</button>
            <button id="drawer-group-delete-btn" class="wx-drawer-btn danger" type="button">${tHtml("删除群聊")}</button>
          </div>
        </div>
      </aside>
    `;
  }

  if (!state.activeAccount) return "";
  if (isExternalProviderId(state.activeAccount.providerId)) {
    const ext = findExternalAgent(state, state.activeAccount);
    if (!ext) return "";
    const pinId = `ext:${ext.id}`;
    return `
      <aside class="wx-detail-drawer">
        ${closeHeader}
        <div class="wx-drawer-body">
          <div class="wx-drawer-card">
            <div class="wx-drawer-title-row">
              <span class="wx-drawer-name">${escapeHtml(ext.name)}</span>
              <span class="wx-brand-tag ext">${ext.kind === "openai_api" ? "OpenAI API" : t("本地 CLI")}</span>
            </div>
            ${
              ext.kind === "openai_api"
                ? `<div class="wx-drawer-kv"><span>${tHtml("模型")}</span><strong>${escapeHtml(ext.model || "-")}</strong></div>
                   <div class="wx-drawer-kv"><span>${tHtml("接口地址")}</span><strong>${escapeHtml(ext.baseUrl || "-")}</strong></div>`
                : `<div class="wx-drawer-kv"><span>${tHtml("命令")}</span><strong>${escapeHtml(ext.command)}</strong></div>
                   <div class="wx-drawer-kv"><span>${tHtml("工作目录")}</span><strong>${escapeHtml(ext.workdir || t("默认"))}</strong></div>`
            }
          </div>
          <div class="wx-drawer-section-title">${tHtml("智能体操作")}</div>
          <div class="wx-drawer-actions">
            <button class="wx-drawer-btn" data-desktop-pin-id="${escapeHtml(pinId)}" type="button">${desktopPinnedIds.has(pinId) ? t("取消置顶") : t("置顶会话")}</button>
            <button id="drawer-ext-edit-btn" class="wx-drawer-btn" type="button">${tHtml("编辑直连配置")}</button>
            <button class="wx-drawer-btn" data-desktop-quick-action="external" type="button">${tHtml("管理全部 API / CLI")}</button>
          </div>
        </div>
      </aside>
    `;
  }

  const acc = findAccountRecord(state, state.activeAccount);
  if (!acc) return "";
  const prov = state.providers.find((p) => p.id === acc.providerId);
  const quotaState = resolveQuotaState(acc);
  const cookieExp = formatCookieExpiry(acc);
  const poolSummary = resolveAccountPoolSummary(state, acc);
  const drawerHealth = proxyHealthMap.get(proxyHealthKey(acc.providerId, acc.uuid));
  const drawerProxyText = poolSummary
    ? drawerHealth?.routeLabel
      ? drawerHealth.routeLabel
      : poolSummary.pinnedNodeName
        ? t("池 · {0} · {1} (固定)", poolSummary.poolName, poolSummary.pinnedNodeName)
        : t("池 · {0} (自动)", poolSummary.poolName)
    : acc.proxyUrl || t("直连网络");
  const pinId = `acc:${acc.providerId}:${acc.uuid}`;
  const lightweight = usesNativeDirectStage(acc);
  const presence = resolveAccountPresence(state, acc);
  const canToggleLightweight =
    acc.providerId === "dot" ||
    ((acc.providerId === "hark" || acc.providerId === "muse") &&
      (acc.authState === "authenticated" || Boolean(acc.lightweightChat)));

  return `
    <aside class="wx-detail-drawer">
      ${closeHeader}
      <div class="wx-drawer-body">
        <div class="wx-drawer-card">
          <div class="wx-drawer-title-row">
            <span class="wx-drawer-name" title="${escapeHtml(localizeAccountAlias(acc.alias))}">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
            <span class="wx-brand-tag">${escapeHtml(prov ? localizeProviderShortName(prov) : acc.providerId)}</span>
          </div>
          <div class="wx-drawer-kv"><span>${tHtml("运行模式")}</span><strong>${acc.providerId === "cue" || acc.providerId === "xiaodou" ? t("⚡ 纯原生协议") : lightweight ? t("⚡ 轻量原生协议") : t("网页隔离模式")}</strong></div>
          <div class="wx-drawer-kv"><span>${tHtml("账号状态")}</span><strong class="${presence.state === "offline" || presence.state === "limited" ? "text-warn" : ""}" title="${escapeHtml(`${presence.label}${presence.resetText ? ` (${presence.resetText})` : ""}`)}">${escapeHtml(presence.label)}${presence.resetText ? ` (${escapeHtml(presence.resetText)})` : ""}</strong></div>
          ${cookieExp ? `<div class="wx-drawer-kv"><span>Cookie</span><strong class="${cookieExp.tone === "critical" || cookieExp.tone === "expired" ? "text-warn" : ""}" title="${escapeHtml(cookieExp.tooltip)}">${escapeHtml(cookieExp.shortText)}</strong></div>` : ""}
        </div>

        ${
          acc.quotaDetail
            ? `<div class="wx-drawer-section-title">${tHtml("额度与套餐")}</div>
               <div class="wx-drawer-card">${renderQuotaDetailPanel(acc.quotaDetail, quotaState.status, quotaState.extraDepleted)}</div>`
            : acc.quotaText
              ? `<div class="wx-drawer-section-title">${tHtml("可用额度")}</div>
                 <div class="wx-drawer-card"><div class="wx-drawer-kv"><span>${tHtml("状态")}</span><strong title="${escapeHtml(tBackend(acc.quotaText))}">${escapeHtml(tBackend(acc.quotaText))}</strong></div></div>`
              : ""
        }

        <div class="wx-drawer-section-title">${tHtml("网络与环境隔离")}</div>
        <div class="wx-drawer-card">
          <div class="wx-drawer-kv"><span>${tHtml("代理路由")}</span><strong title="${escapeHtml(drawerProxyText)}">${escapeHtml(drawerProxyText)}</strong></div>
          <div class="wx-drawer-kv"><span>${tHtml("伪装时区")}</span><strong title="${escapeHtml(acc.timezone || t("跟随系统"))}">${escapeHtml(acc.timezone || t("跟随系统"))}</strong></div>
        </div>

        <div class="wx-drawer-section-title">${tHtml("快捷操作")}</div>
        <div class="wx-drawer-actions">
          <button class="wx-drawer-btn" data-desktop-pin-id="${escapeHtml(pinId)}" type="button">${desktopPinnedIds.has(pinId) ? t("取消置顶") : t("置顶该账号")}</button>
          <button class="wx-drawer-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-rename-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("编辑名称 / 代理 / Cookie")}</button>
          ${
            canToggleLightweight
              ? `<button class="wx-drawer-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-toggle-lightweight-uuid="${escapeHtml(acc.uuid)}" data-lightweight-enabled="${lightweight ? "1" : "0"}" type="button">${lightweight ? t("切换网页隔离模式") : t("切换轻量原生对话")}</button>`
              : ""
          }
          ${
            acc.providerId !== "cue" &&
            (supportsAccountProxy(state.platform) || isMobilePlatform(state.platform))
              ? `<button class="wx-drawer-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-copy-cookie-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("复制 Cookie")}</button>`
              : ""
          }
          <button class="wx-drawer-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-reload-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("刷新账号页面")}</button>
          <button class="wx-drawer-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-relogin-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("清理会话并重登")}</button>
          ${
            acc.providerId === "cue"
              ? `<button id="cue-browser-login-btn" class="wx-drawer-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重新授权登录")}</button>
                 <button id="cue-toggle-paste-btn" class="wx-drawer-btn" type="button">${tHtml("粘贴 Token / Cookie")}</button>
                 <button id="cue-logout-btn" class="wx-drawer-btn danger" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出当前账号")}</button>`
              : ""
          }
          ${
            acc.providerId === "xiaodou"
              ? `<button id="xiaodou-logout-btn" class="wx-drawer-btn danger" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出当前账号")}</button>`
              : ""
          }
          ${
            acc.providerId === "dot" && lightweight
              ? `<button id="dot-browser-login-btn" class="wx-drawer-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重新授权登录")}</button>
                 <button id="dot-toggle-paste-btn" class="wx-drawer-btn" type="button">${tHtml("粘贴回调 / Token")}</button>
                 <button id="dot-logout-btn" class="wx-drawer-btn danger" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出当前账号")}</button>`
              : ""
          }
          <button class="wx-drawer-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除该账号")}</button>
        </div>
      </div>
    </aside>
  `;
}

function renderWindowsCaptionControls(platform: ManagerSnapshot["platform"]): string {
  if (platform !== "windows") return "";
  return `
    <div class="wx-win-controls">
      <button id="win-minimize-btn" class="wx-win-btn" title="${tHtml("最小化")}" aria-label="${tHtml("最小化")}" type="button">${ICON_WIN_MIN}</button>
      <button id="win-maximize-btn" class="wx-win-btn" title="${tHtml("最大化 / 还原")}" aria-label="${tHtml("最大化")}" type="button">${ICON_WIN_MAX}</button>
      <button id="win-close-btn" class="wx-win-btn close" title="${tHtml("关闭")}" aria-label="${tHtml("关闭")}" type="button">${ICON_WIN_CLOSE}</button>
    </div>
  `;
}

function renderDesktopStageArea(
  state: ManagerSnapshot,
  provider: ProviderInfo,
  isGroupsView: boolean
): string {
  const extTab = findDesktopExtensionTab(desktopTab);
  if (extTab) {
    const extCtx = buildDesktopExtensionContext(state);
    return `
      <main class="wx-stage">
        <div class="wx-stage-split">
          <div class="wx-stage-primary">
            ${extTab.renderStage(extCtx)}
          </div>
        </div>
      </main>
    `;
  }
  const drawerOpen = canShowDesktopDrawer();
  const activeAcc = !isGroupsView ? findAccountRecord(state, state.activeAccount) : undefined;
  const activeExt = !isGroupsView ? findExternalAgent(state, state.activeAccount) : undefined;
  const activeGroup = isGroupsView
    ? (state.groupChats.find((g) => g.id === state.activeGroupId) ?? state.groupChats[0])
    : undefined;
  const isWebViewStage =
    !isGroupsView &&
    Boolean(activeAcc) &&
    !usesNativeDirectStage(activeAcc) &&
    !effectiveSwitchingKey(state) &&
    state.conflicts.length === 0;
  const winControls = "";

  if (isWebViewStage && activeAcc) {
    const prov = state.providers.find((p) => p.id === activeAcc.providerId) ?? provider;
    const quotaState = resolveQuotaState(activeAcc);
    const presence = resolveAccountPresence(state, activeAcc);
    const poolSummary = resolveAccountPoolSummary(state, activeAcc);
    const routeLabel = poolSummary
      ? poolSummary.pinnedNodeName
        ? t("代理池: {0} · {1}", poolSummary.poolName, poolSummary.pinnedNodeName)
        : t("代理池: {0}", poolSummary.poolName)
      : activeAcc.proxyUrl
        ? t("独立代理")
        : "";
    const supportsLightweight =
      activeAcc.providerId === "dot" ||
      ((activeAcc.providerId === "hark" || activeAcc.providerId === "muse") &&
        (activeAcc.authState === "authenticated" || Boolean(activeAcc.lightweightChat)));
    const modeHtml = supportsLightweight
      ? `
        <div class="wx-mode-seg" role="group" aria-label="${tHtml("对话模式切换")}">
          <button class="wx-mode-opt" data-provider-id="${escapeHtml(activeAcc.providerId)}" data-toggle-lightweight-uuid="${escapeHtml(activeAcc.uuid)}" data-lightweight-enabled="0" title="${tHtml("切换到轻量原生协议对话")}" type="button">${tHtml("⚡ 协议")}</button>
          <span class="wx-mode-opt active">${tHtml("网页")}</span>
        </div>
      `
      : `<span class="wx-stage-mode-pill webview">${tHtml("网页隔离")}</span>`;
    return `
      <main class="wx-stage wx-stage-webview">
        <header class="wx-stage-header" data-wx-drag="1">
          <div class="wx-stage-title-wrap" data-wx-drag="1">
            ${renderDesktopPaneToggleGroup()}
            <span class="wx-hdr-presence ${presence.state}" title="${escapeHtml(presence.label)}"></span>
            <span class="wx-stage-title">${escapeHtml(localizeAccountAlias(activeAcc.alias))}</span>
            <span class="wx-brand-tag">${escapeHtml(localizeProviderShortName(prov))}</span>
            ${modeHtml}
            ${
              presence.state === "limited"
                ? `<button class="wx-limit-switch-btn" data-smart-switch-provider="${escapeHtml(activeAcc.providerId)}" type="button" title="${tHtml("当前账号已达限额，点击智能切到有余量的账号")}">${tHtml("已限额{0} · 智能切号", presence.resetText ? ` · ${escapeHtml(presence.resetText)}` : "")}</button>`
                : activeAcc.quotaText
                  ? `<span class="wx-stage-quota-pill ${quotaState.status}">${escapeHtml(tBackend(activeAcc.quotaText))}</span>`
                  : ""
            }
            ${routeLabel ? `<span class="wx-stage-route-pill">${escapeHtml(routeLabel)}</span>` : ""}
          </div>
          <div class="wx-stage-actions">
            ${
              presence.state === "offline"
                ? `<button class="wx-hdr-btn icon-only danger" data-provider-id="${escapeHtml(activeAcc.providerId)}" data-remove-uuid="${escapeHtml(activeAcc.uuid)}" type="button" title="${tHtml("移除该账号")}">${ICON_TRASH}</button>`
                : ""
            }
            <button class="wx-hdr-btn icon-only" data-provider-id="${escapeHtml(activeAcc.providerId)}" data-reload-uuid="${escapeHtml(activeAcc.uuid)}" type="button" title="${tHtml("刷新网页")}">${ICON_REFRESH}</button>
            <button id="desktop-drawer-toggle-btn" class="wx-hdr-btn icon-only ${drawerOpen ? "active" : ""}" type="button" title="${drawerOpen ? t("收起详情面板") : t("展开详情面板")}">${ICON_MORE_DOTS}</button>
            ${winControls}
          </div>
        </header>
        <div class="wx-stage-split">
          <div class="wx-webview-mount-hole"></div>
          ${drawerOpen ? renderDesktopDetailDrawer(state, provider, false) : ""}
        </div>
      </main>
    `;
  }

  const hasTarget = isGroupsView ? Boolean(activeGroup) : Boolean(activeAcc || activeExt);
  const stageBodyHtml = isGroupsView ? renderGroupRightStage(state) : renderRightStage(state, provider);
  return `
    <main class="wx-stage">
      <div class="wx-stage-split">
        <div class="wx-stage-primary">
          ${stageBodyHtml}
          ${winControls}
          ${
            hasTarget && state.conflicts.length === 0
              ? `<button id="desktop-drawer-toggle-btn" class="wx-drawer-corner-btn ${drawerOpen ? "active" : ""}" type="button" title="${drawerOpen ? t("收起详情面板") : t("展开详情面板")}">${ICON_MORE_DOTS}</button>`
              : ""
          }
        </div>
        ${drawerOpen && hasTarget && state.conflicts.length === 0 ? renderDesktopDetailDrawer(state, provider, isGroupsView) : ""}
      </div>
    </main>
  `;
}

function isSameKey(a: AccountKey | null, b: AccountRecord): boolean {
  return Boolean(a && a.providerId === b.providerId && a.uuid === b.uuid);
}

function sameAccountKey(a: AccountKey, b: AccountKey): boolean {
  return a.providerId === b.providerId && a.uuid === b.uuid;
}

function isMobilePlatform(platform: ManagerSnapshot["platform"] | undefined): boolean {
  return platform === "android" || platform === "ios";
}

function syncViewModeFromSnapshot(state: ManagerSnapshot | null): void {
  if (!state) return;
  if (state.activeGroupId) {
    viewMode = "groups";
  } else if (state.activeAccount || state.switchingAccount) {
    viewMode = "provider";
  }
}

function parseCueRoleUuid(rawUuid: string): { baseUuid: string; roleUid: string | null } {
  const trimmed = (rawUuid ?? "").trim();
  const idx = trimmed.indexOf("#");
  if (idx > 0) {
    const baseUuid = trimmed.slice(0, idx).trim();
    const roleUid = trimmed.slice(idx + 1).trim();
    return { baseUuid, roleUid: roleUid || null };
  }
  return { baseUuid: trimmed, roleUid: null };
}

function baseMemberKey(key: AccountKey): AccountKey {
  if (key.providerId === "cue") {
    const { baseUuid } = parseCueRoleUuid(key.uuid);
    return { providerId: key.providerId, uuid: baseUuid };
  }
  return key;
}

function findAccountPageError(
  state: ManagerSnapshot | null,
  key: AccountKey
): string | null {
  if (!state?.accountErrors) return null;
  const bk = baseMemberKey(key);
  const hit = state.accountErrors.find(
    (e) => e.providerId === bk.providerId && e.uuid === bk.uuid
  );
  return hit && hit.message.trim() ? hit.message.trim() : null;
}

function isAccountGroupEligible(state: ManagerSnapshot, acc: AccountRecord): boolean {
  const provider = state.providers.find((p) => p.id === acc.providerId);
  if (!provider || !provider.enabled) return false;
  if (acc.authState !== "authenticated") return false;
  if (typeof acc.cookieExpiresAtMs === "number" && acc.cookieExpiresAtMs <= Date.now()) {
    return false;
  }
  if (findAccountPageError(state, acc)) return false;
  return true;
}

function formatShortTime(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function formatChatDividerTime(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
  const timeStr = formatShortTime(ms);
  const sameYear = d.getFullYear() === now.getFullYear();
  const todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const targetStart = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const diffDays = Math.round((todayStart - targetStart) / 86_400_000);
  if (diffDays === 0) return timeStr;
  if (diffDays === 1) return t("昨天 {0}", timeStr);
  if (sameYear) return t("{0}月{1}日 {2}", d.getMonth() + 1, d.getDate(), timeStr);
  return t("{0}年{1}月{2}日 {3}", d.getFullYear(), d.getMonth() + 1, d.getDate(), timeStr);
}

function shouldShowChatTimeDivider(prevMs: number | null, currMs: number): boolean {
  if (prevMs === null) return true;
  if (currMs - prevMs >= 5 * 60 * 1000) return true;
  const p = new Date(prevMs);
  const c = new Date(currMs);
  return (
    p.getFullYear() !== c.getFullYear() ||
    p.getMonth() !== c.getMonth() ||
    p.getDate() !== c.getDate()
  );
}

function renderUserAvatarHtml(): string {
  return `<div class="chat-user-avatar" aria-hidden="true">${ICON_ME}</div>`;
}

function groupHasNeedsAuth(group: GroupChatRecord): boolean {
  return group.messages.some((m) => m.status === "needs_auth");
}

function isExternalProviderId(providerId: ProviderId): boolean {
  return providerId === "api" || providerId === "cli";
}

function isLocalhostApiUrl(rawUrl: string): boolean {
  const clean = rawUrl.trim();
  if (!clean) return false;
  try {
    const u = new URL(clean.includes("://") ? clean : `https://${clean}`);
    const h = u.hostname.toLowerCase();
    if (
      h === "localhost" ||
      h === "127.0.0.1" ||
      h === "::1" ||
      h === "0.0.0.0" ||
      h.endsWith(".local") ||
      h.endsWith(".localhost")
    ) {
      return true;
    }
    if (/^10\./.test(h) || /^192\.168\./.test(h) || /^172\.(1[6-9]|2\d|3[01])\./.test(h)) {
      return true;
    }
  } catch {}
  return false;
}

function isRemoteHostedAgent(state: ManagerSnapshot, ext: ExternalAgentRecord): boolean {
  const hostId = ext.hostDeviceId?.trim();
  if (!hostId) return false;
  const localId = state.localDeviceId?.trim();
  if (localId) return hostId !== localId;
  return isMobilePlatform(state.platform);
}

function getRemoteHostStatus(
  state: ManagerSnapshot,
  ext: ExternalAgentRecord
):
  | { isRemote: false }
  | { isRemote: true; hostName: string; online: boolean; remoteControlEnabled: boolean } {
  if (!isRemoteHostedAgent(state, ext)) return { isRemote: false };
  const host = (state.remoteHosts ?? []).find((h) => h.deviceId === ext.hostDeviceId);
  const online = Boolean(host && Date.now() - host.lastSeenMs <= 120_000);
  const remoteControlEnabled = Boolean(host?.remoteControlEnabled);
  const hostName = ext.hostDeviceName || host?.deviceName || t("远程电脑");
  return { isRemote: true, hostName, online, remoteControlEnabled };
}

function getLocalBrainCandidates(state: ManagerSnapshot): ExternalAgentRecord[] {
  const isMobile = isMobilePlatform(state.platform);
  return (state.externalAgents ?? []).filter((ext) => {
    if (ext.kind !== "openai_api") return false;
    if (isRemoteHostedAgent(state, ext)) return false;
    if (isMobile && isLocalhostApiUrl(ext.baseUrl)) {
      return false;
    }
    return true;
  });
}

function getConfiguredLocalBrainAgent(state: ManagerSnapshot): ExternalAgentRecord | undefined {
  const candidates = getLocalBrainCandidates(state);
  const pickedId = state.settings.computerUse?.localBrainAgentId;
  if (pickedId) {
    const matched = candidates.find((a) => a.id === pickedId);
    if (matched) return matched;
  }
  const preferredId = isMobilePlatform(state.platform)
    ? MOBILE_BRAIN_AGENT_ID
    : BUILTIN_BRAIN_AGENT_ID;
  return candidates.find((a) => a.id === preferredId);
}

function renderExternalAgentLocationBadges(
  state: ManagerSnapshot,
  ext: ExternalAgentRecord
): string {
  const remote = getRemoteHostStatus(state, ext);
  if (remote.isRemote) {
    const cls = remote.online
      ? remote.remoteControlEnabled
        ? "ok"
        : "warn"
      : "offline";
    const statusText = remote.online
      ? remote.remoteControlEnabled
        ? t("远程在线")
        : t("未开远程权限")
      : t("离线");
    return `<span class="ext-host-tag">💻 ${escapeHtml(remote.hostName)}</span><span class="ext-remote-pill ${cls}">${escapeHtml(statusText)}</span>`;
  }
  const localBrain = getConfiguredLocalBrainAgent(state);
  if (localBrain?.id === ext.id) {
    return `<span class="ext-local-pill">${tHtml("本机大脑")}</span>`;
  }
  if (ext.hostDeviceId && state.localDeviceId && ext.hostDeviceId === state.localDeviceId) {
    return `<span class="ext-local-pill">${tHtml("本机")}</span>`;
  }
  return "";
}

function findAccountRecord(state: ManagerSnapshot, key: AccountKey | null): AccountRecord | undefined {
  if (!key || isExternalProviderId(key.providerId)) return undefined;
  const bk = baseMemberKey(key);
  return state.accounts.find((a) => a.providerId === bk.providerId && a.uuid === bk.uuid);
}

function findExternalAgent(state: ManagerSnapshot, key: AccountKey | null): ExternalAgentRecord | undefined {
  if (!key || !isExternalProviderId(key.providerId)) return undefined;
  return (state.externalAgents ?? []).find((e) => e.id === key.uuid);
}

function resolveMemberMeta(
  state: ManagerSnapshot,
  key: AccountKey
): {
  key: AccountKey;
  isExternal: boolean;
  acc?: AccountRecord;
  ext?: ExternalAgentRecord;
  alias: string;
  providerShort: string;
  loggedOut: boolean;
  pageError: string | null;
  warm: boolean;
} {
  if (isExternalProviderId(key.providerId)) {
    const ext = findExternalAgent(state, key);
    return {
      key,
      isExternal: true,
      ext,
      alias: ext?.name ?? key.uuid.slice(0, 6),
      providerShort: key.providerId === "api" ? "API" : "CLI",
      loggedOut: !ext,
      pageError: null,
      warm: Boolean(ext),
    };
  }
  const acc = findAccountRecord(state, key);
  const pInfo = state.providers.find((p) => p.id === key.providerId);
  const loggedOut = !acc || acc.authState === "logged_out";
  const { roleUid } = key.providerId === "cue" ? parseCueRoleUuid(key.uuid) : { roleUid: null };
  const cueRole = roleUid ? (acc?.cueAgents ?? []).find((p) => p.agentUid === roleUid) : undefined;
  const baseAlias = acc?.alias ?? key.uuid.slice(0, 6);
  const displayAlias = cueRole?.name ? `${cueRole.name}·${baseAlias}` : baseAlias;
  return {
    key,
    isExternal: false,
    acc,
    alias: displayAlias,
    providerShort: pInfo?.shortName ?? key.providerId.toUpperCase(),
    loggedOut,
    pageError: loggedOut ? null : findAccountPageError(state, key),
    warm: state.warmAccounts.some((w) => sameAccountKey(w, baseMemberKey(key))),
  };
}

function resolveMemberCategory(
  state: ManagerSnapshot,
  key: AccountKey
): { id: string; label: string } {
  if (key.providerId === "api") {
    return { id: "api", label: "OpenAI API" };
  }
  if (key.providerId === "cli") {
    return { id: "cli", label: t("本地 CLI") };
  }
  const pInfo = state.providers.find((p) => p.id === key.providerId);
  return {
    id: pInfo?.id ?? key.providerId,
    label: pInfo?.shortName ?? key.providerId.toUpperCase(),
  };
}

function groupByMemberCategory<T extends { key: AccountKey }>(
  state: ManagerSnapshot,
  items: T[]
): Array<{ id: string; label: string; items: T[] }> {
  const buckets = new Map<string, { id: string; label: string; items: T[] }>();
  for (const item of items) {
    const cat = resolveMemberCategory(state, item.key);
    let bucket = buckets.get(cat.id);
    if (!bucket) {
      bucket = { ...cat, items: [] };
      buckets.set(cat.id, bucket);
    }
    bucket.items.push(item);
  }
  const orderedIds: string[] = [
    ...state.providers.map((p) => p.id),
    "api",
    "cli",
  ];
  const result: Array<{ id: string; label: string; items: T[] }> = [];
  for (const id of orderedIds) {
    const b = buckets.get(id);
    if (b && b.items.length > 0) {
      result.push(b);
      buckets.delete(id);
    }
  }
  for (const b of buckets.values()) {
    if (b.items.length > 0) {
      result.push(b);
    }
  }
  return result;
}

function resolveGroupMessageSenderName(state: ManagerSnapshot, msg: GroupChatMessage): string {
  if (msg.sender && isExternalProviderId(msg.sender.providerId)) {
    return findExternalAgent(state, msg.sender)?.name || msg.senderName;
  }
  if (msg.sender) {
    const meta = resolveMemberMeta(state, msg.sender);
    if (meta.acc) return meta.alias;
  }
  return msg.senderName;
}

function resolveAccountAvatarUrl(
  acc?: { providerId?: string; avatarUrl?: string | null } | null
): string | undefined {
  if (acc?.avatarUrl) return acc.avatarUrl;
  if (acc?.providerId === "dot") return "/logos/dot.png";
  return undefined;
}

function renderMemberAvatarNode(
  _state: ManagerSnapshot,
  acc: AccountRecord | undefined,
  fallbackName: string,
  extraClass = "",
  externalKind?: ExternalAgentKind
): string {
  if (externalKind) {
    const extCls = externalKind === "openai_api" ? "ext-api" : "ext-cli";
    const badge = externalKind === "openai_api" ? "API" : "CLI";
    return `<div class="avatar ${extCls} ${escapeHtml(extraClass)}">${badge}</div>`;
  }
  const avUrl = resolveAccountAvatarUrl(acc);
  if (avUrl) {
    return `<div class="avatar has-photo ${escapeHtml(extraClass)}"><img src="${escapeHtml(avUrl)}" class="avatar-photo" alt="" draggable="false" /></div>`;
  }
  const cls = acc ? acc.providerId : "custom";
  const initial = Array.from((acc?.alias || fallbackName).trim())[0]?.toUpperCase() || "#";
  return `<div class="avatar ${cls} ${escapeHtml(extraClass)}">${escapeHtml(initial)}</div>`;
}

function effectiveSwitchingKey(state: ManagerSnapshot): AccountKey | null {
  return state.switchingAccount ?? optimisticSwitching;
}

function renderProviderLogo(provider: ProviderInfo, extraClass = ""): string {
  const unsupportedCls = isUnsupportedProvider(provider) ? "icon-unsupported" : "";
  const cfg = PROVIDER_LOGOS[provider.id];
  if (cfg) {
    const cls = `${extraClass} ${cfg.fullBleed ? "full-bleed" : ""} ${cfg.monoDark ? "mono-dark-logo" : ""} ${unsupportedCls}`.trim();
    return `<img src="${cfg.src}" alt="${escapeHtml(provider.shortName)}" class="${cls}" draggable="false" />`;
  }
  const initial = Array.from(provider.shortName.trim())[0]?.toUpperCase() || "A";
  const color = provider.isCustom ? customProviderBadgeColor(provider.id) : "";
  const styleAttr = color ? ` style="background:${color};color:#fff"` : "";
  const tagCls = `group-provider-tag ${extraClass} ${unsupportedCls}`.trim();
  return `<span class="${escapeHtml(tagCls)}"${styleAttr}>${escapeHtml(initial)}</span>`;
}

function renderCategoryIcon(
  state: ManagerSnapshot,
  cat: { id: string; label: string }
): string {
  if (cat.id === "api") {
    return `<span class="cat-ext-icon ext-api" aria-hidden="true">API</span>`;
  }
  if (cat.id === "cli") {
    return `<span class="cat-ext-icon ext-cli" aria-hidden="true">&gt;_</span>`;
  }
  const provider = state.providers.find((p) => p.id === cat.id);
  if (provider) {
    return renderProviderLogo(provider, "cat-logo-img");
  }
  const initial = Array.from(cat.label.trim())[0]?.toUpperCase() || "A";
  return `<span class="group-provider-tag">${escapeHtml(initial)}</span>`;
}

function computeAvatarText(acc: AccountRecord): string {
  if (acc.autoAlias) {
    return "@";
  }
  const clean = acc.alias.trim();
  const first = Array.from(clean)[0];
  return first ? first.toUpperCase() : "#";
}

function splitQuotaValue(raw: string): { main: string; note: string | null } {
  const m = raw.trim().match(/^(.*?)\s*[（(]([^）)]+)[）)]\s*$/);
  if (m && m[1].trim()) {
    return { main: m[1].trim(), note: m[2].trim() };
  }
  return { main: raw.trim(), note: null };
}

type QuotaStatus = "normal" | "extra" | "low" | "critical";

function resolveQuotaState(acc: AccountRecord): {
  status: QuotaStatus;
  label: string;
  extraDepleted: boolean;
} {
  if (acc.quotaDetail) {
    const d = acc.quotaDetail;
    const planUsed = d.planUsedPercent;
    const planVal = d.planValue || "";
    const planDepleted =
      (planUsed !== null && planUsed >= 100) ||
      planVal.includes("用尽") ||
      planVal.includes("DEPLETED");
    const planLow =
      !planDepleted &&
      ((planUsed !== null && planUsed >= 85) ||
        planVal.includes("偏低") ||
        planVal.includes("LOW"));
    const hasExtra = Boolean(
      d.extraLabel || d.extraValue || d.extraUsedPercent !== null
    );
    const extraUsed = d.extraUsedPercent;
    const extraVal = d.extraValue || "";
    const extraDepleted =
      hasExtra &&
      ((extraUsed !== null && extraUsed >= 100) ||
        extraVal.includes("用尽") ||
        extraVal.includes("耗尽") ||
        extraVal.includes("DEPLETED") ||
        /剩余\s*0(\s|个|口|$)/.test(extraVal));
    const extraLow =
      hasExtra &&
      !extraDepleted &&
      ((extraUsed !== null && extraUsed >= 85) ||
        extraVal.includes("偏低") ||
        extraVal.includes("LOW"));
    const extraIsCap = Boolean(d.extraLabel && /月|周|monthly|weekly/i.test(d.extraLabel));

    if (extraIsCap) {
      if (planDepleted) {
        return {
          status: "critical",
          label: /5小时|5h/i.test(d.planLabel) ? t("已限额") : t("日满"),
          extraDepleted,
        };
      }
      if (extraDepleted) {
        return {
          status: "critical",
          label: d.extraLabel && /周|weekly/i.test(d.extraLabel) ? t("周满") : t("月满"),
          extraDepleted,
        };
      }
      if (planLow || extraLow) {
        return { status: "low", label: t("偏低"), extraDepleted };
      }
      return { status: "normal", label: "", extraDepleted };
    }

    if (planDepleted) {
      if (!hasExtra || extraDepleted) {
        return { status: "critical", label: t("用尽"), extraDepleted };
      }
      if (extraLow) {
        return { status: "low", label: t("偏低"), extraDepleted };
      }
      return { status: "extra", label: t("用额外"), extraDepleted };
    }
    if (planLow) {
      if (!hasExtra || extraDepleted) {
        return { status: "low", label: t("偏低"), extraDepleted };
      }
      return { status: "normal", label: "", extraDepleted };
    }
    return { status: "normal", label: "", extraDepleted };
  }

  if (acc.quotaPercent === 0 || Boolean(acc.quotaText?.includes("用尽"))) {
    return { status: "critical", label: t("用尽"), extraDepleted: false };
  }
  if (
    (typeof acc.quotaPercent === "number" && acc.quotaPercent <= 15) ||
    Boolean(acc.quotaText?.includes("偏低"))
  ) {
    return { status: "low", label: t("偏低"), extraDepleted: false };
  }
  return { status: "normal", label: "", extraDepleted: false };
}

function scoreAccountAvailability(
  acc: AccountRecord,
  pageError?: string | null
): {
  tier: number;
  score: number;
  available: boolean;
} {
  if (acc.authState === "logged_out" || pageError) {
    return { tier: 0, score: -1, available: false };
  }
  const q = resolveQuotaState(acc);
  if (q.status === "critical") {
    return { tier: 1, score: 0, available: false };
  }
  const d = acc.quotaDetail;
  if (d) {
    if (d.planUsedPercent === null && /无限|UNLIMITED/i.test(d.planValue)) {
      return { tier: 6, score: 100, available: true };
    }
    const extraIsCap = Boolean(d.extraLabel && /月|周|monthly|weekly/i.test(d.extraLabel));
    if (q.status === "extra") {
      const extraRem =
        typeof d.extraUsedPercent === "number" ? Math.max(0, 100 - d.extraUsedPercent) : 50;
      return { tier: 2, score: 200 + extraRem, available: true };
    }
    let rem =
      typeof d.planUsedPercent === "number"
        ? Math.max(0, 100 - d.planUsedPercent)
        : typeof acc.quotaPercent === "number"
          ? acc.quotaPercent
          : 50;
    if (extraIsCap && typeof d.extraUsedPercent === "number") {
      rem = Math.min(rem, Math.max(0, 100 - d.extraUsedPercent));
    }
    return { tier: q.status === "low" ? 3 : 5, score: rem, available: true };
  }
  if (typeof acc.quotaPercent === "number") {
    return { tier: q.status === "low" ? 3 : 5, score: acc.quotaPercent, available: true };
  }
  if (acc.authState === "authenticated") {
    return { tier: 4, score: 50, available: true };
  }
  return { tier: 2, score: 50, available: true };
}

function compareAccountAvailability(
  a: AccountRecord,
  b: AccountRecord,
  state?: ManagerSnapshot | null
): number {
  const sa = scoreAccountAvailability(a, state ? findAccountPageError(state, a) : null);
  const sb = scoreAccountAvailability(b, state ? findAccountPageError(state, b) : null);
  if (sb.tier !== sa.tier) return sb.tier - sa.tier;
  return sb.score - sa.score;
}

function formatShortResetText(raw: string | null): string {
  const clean = (raw ?? "").trim();
  if (!clean) return "";
  const m = clean.match(/^(?:每周限额将在|周限额重置时间[:：]?|将在)\s*(.+?)\s*$/);
  if (m && m[1]) {
    const inner = m[1].trim();
    const zhReset = inner.endsWith("重置") ? inner : t("{0}重置", inner);
    return tBackend(zhReset);
  }
  return tBackend(clean);
}

function formatShortExtraText(
  detail: QuotaDetail,
  extraDepleted: boolean
): string | null {
  if (
    !detail.extraLabel &&
    !detail.extraValue &&
    detail.extraUsedPercent === null
  ) {
    return null;
  }
  const prefix =
    detail.extraLabel && /月|monthly/i.test(detail.extraLabel)
      ? t("月")
      : detail.extraLabel && /周|weekly/i.test(detail.extraLabel)
        ? t("周")
        : t("额外");
  if (extraDepleted) {
    return t("{0} 100% · 已耗尽", prefix);
  }
  const parsed = splitQuotaValue(detail.extraValue ?? "");
  const pctPart =
    typeof detail.extraUsedPercent === "number"
      ? `${detail.extraUsedPercent}%`
      : tBackend(parsed.main.replace(/^已使用\s*/, "").trim());
  const rawNote = parsed.note
    ? parsed.note
        .replace(/个?口令$/, "")
        .replace(/\s*tokens?$/i, "")
        .trim()
    : "";
  const remMatch = rawNote.match(/^剩余\s*(.+)$/);
  const notePart = remMatch ? t("余 {0}", remMatch[1].trim()) : tBackend(rawNote);
  if (pctPart && notePart) {
    return `${prefix} ${pctPart} · ${notePart}`;
  }
  if (notePart) {
    return `${prefix} · ${notePart}`;
  }
  if (pctPart) {
    return `${prefix} ${pctPart}`;
  }
  return detail.extraLabel ? tBackend(detail.extraLabel) : t("额外额度");
}

type CookieExpiryTone = "normal" | "warn" | "critical" | "expired" | "session";

interface CookieExpiryDisplay {
  tone: CookieExpiryTone;
  shortText: string;
  detailText: string;
  tooltip: string;
}

function formatLocalDateTime(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function formatCookieExpiry(acc: AccountRecord): CookieExpiryDisplay | null {
  if (acc.authState === "logged_out") return null;

  if (typeof acc.cookieExpiresAtMs === "number") {
    const diffMs = acc.cookieExpiresAtMs - Date.now();
    const absStr = formatLocalDateTime(acc.cookieExpiresAtMs);
    if (diffMs <= 0) {
      return {
        tone: "expired",
        shortText: t("Cookie 已过期"),
        detailText: t("Cookie 已于 {0} 过期（需重新登录或刷新）", absStr),
        tooltip: t("Cookie 过期时间：{0}", absStr),
      };
    }

    const days = Math.floor(diffMs / 86_400_000);
    const hours = Math.floor((diffMs % 86_400_000) / 3_600_000);
    const mins = Math.max(1, Math.floor((diffMs % 3_600_000) / 60_000));

    const shortText =
      days >= 365
        ? t("Cookie 约 {0} 年", (days / 365).toFixed(1).replace(/\.0$/, ""))
        : days >= 1
          ? t("Cookie 剩 {0} 天", days)
          : hours >= 1
            ? t("Cookie 剩 {0} 小时", hours)
            : t("Cookie 剩 {0} 分钟", mins);

    const fullRem =
      days >= 1 && hours > 0
        ? t("{0} 天 {1} 小时", days, hours)
        : days >= 1
          ? t("{0} 天", days)
          : hours >= 1
            ? t("{0} 小时 {1} 分钟", hours, mins)
            : t("{0} 分钟", mins);

    const tone: CookieExpiryTone =
      diffMs <= 24 * 3_600_000
        ? "critical"
        : diffMs <= 7 * 86_400_000
          ? "warn"
          : "normal";

    return {
      tone,
      shortText,
      detailText: t("Cookie 有效期至 {0}（剩余 {1}）", absStr, fullRem),
      tooltip: t("Cookie 有效期至 {0}", absStr),
    };
  }

  if (acc.cookieSessionOnly) {
    return {
      tone: "session",
      shortText: t("仅本次会话有效"),
      detailText: t("会话级 Cookie（关闭应用后可能需重新登录）"),
      tooltip: t("浏览器会话级 Cookie，未设置固定过期时间"),
    };
  }

  return null;
}

function renderQuotaDetailPanel(
  detail: QuotaDetail,
  status: QuotaStatus,
  extraDepleted: boolean
): string {
  const shortVal =
    typeof detail.planUsedPercent === "number"
      ? `${detail.planUsedPercent}%`
      : tBackend(splitQuotaValue(detail.planValue).main);
  const clamped =
    typeof detail.planUsedPercent === "number"
      ? Math.max(0, Math.min(100, detail.planUsedPercent))
      : null;
  const barHtml =
    clamped !== null
      ? `<div class="quota-bar-track ${status}"><div class="quota-bar-fill ${status} ${clamped > 0 ? "has-fill" : ""}" style="width:${clamped}%"></div></div>`
      : `<div class="quota-compact-spacer"></div>`;

  const rawReset = tBackend(detail.planSubtext ?? "");
  const shortReset = formatShortResetText(detail.planSubtext ?? null);
  const shortExtra = formatShortExtraText(detail, extraDepleted);
  const fullExtraTitle = [
    detail.extraLabel ? tBackend(detail.extraLabel) : "",
    detail.extraValue ? tBackend(detail.extraValue) : "",
    detail.extraSubtext ? tBackend(detail.extraSubtext) : "",
  ]
    .filter(Boolean)
    .join(" · ");

  const metaHtml =
    shortReset || shortExtra
      ? `
        <div class="quota-compact-meta">
          <span class="quota-sub-text" title="${escapeHtml(rawReset)}">${escapeHtml(shortReset)}</span>
          ${shortExtra ? `<span class="quota-extra-pill ${status}" title="${escapeHtml(fullExtraTitle)}">${escapeHtml(shortExtra)}</span>` : ""}
        </div>
      `
      : "";

  return `
    <div class="quota-compact-main">
      <span class="quota-plan-label ${status}">${escapeHtml(tBackend(detail.planLabel))}</span>
      ${barHtml}
      <span class="quota-val ${status}">${escapeHtml(shortVal)}</span>
    </div>
    ${metaHtml}
  `;
}

function setChatScrollTopProgrammatically(
  msgEl: HTMLElement,
  targetTop: number,
  atBottom: boolean
): void {
  const key = msgEl.dataset.chatScrollKey;
  delete msgEl.dataset.userInteracted;
  msgEl.scrollTop = targetTop;
  msgEl.dataset.progScrollExpected = String(msgEl.scrollTop);
  if (key && msgEl.clientHeight > 0) {
    chatScrollStates[key] = {
      scrollTop: atBottom ? msgEl.scrollTop : targetTop,
      atBottom,
    };
  }
}

function reconcileChatScrollAfterMediaLoad(imgEl: HTMLElement): void {
  const msgEl = imgEl.closest<HTMLElement>(".group-messages[data-chat-scroll-key]");
  if (!msgEl || msgEl.clientHeight <= 0) return;
  const key = msgEl.dataset.chatScrollKey;
  if (!key) return;
  const saved = chatScrollStates[key];
  const forceBottom = forceChatScrollBottomKeys.has(key);
  if (forceBottom || !saved || saved.atBottom) {
    setChatScrollTopProgrammatically(msgEl, msgEl.scrollHeight, true);
  } else if (msgEl.dataset.userScrolled !== "1") {
    setChatScrollTopProgrammatically(msgEl, saved.scrollTop, false);
  }
}

function bindChatMessageScrollTracking(): void {
  document.querySelectorAll<HTMLElement>(".group-messages[data-chat-scroll-key]").forEach((msgEl) => {
    const key = msgEl.dataset.chatScrollKey;
    if (!key) return;
    const markUserIntent = () => {
      msgEl.dataset.userInteracted = "1";
    };
    msgEl.addEventListener("wheel", markUserIntent, { passive: true });
    msgEl.addEventListener("touchstart", markUserIntent, { passive: true });
    msgEl.addEventListener("pointerdown", markUserIntent, { passive: true });
    msgEl.addEventListener("scroll", () => {
      const expectedRaw = msgEl.dataset.progScrollExpected;
      if (
        msgEl.dataset.userInteracted !== "1" &&
        expectedRaw !== undefined &&
        Math.abs(msgEl.scrollTop - Number(expectedRaw)) <= 2
      ) {
        delete msgEl.dataset.progScrollExpected;
        return;
      }
      delete msgEl.dataset.progScrollExpected;
      if (msgEl.dataset.userInteracted !== "1") {
        return;
      }
      msgEl.dataset.userScrolled = "1";
      const atBottom = msgEl.scrollHeight - msgEl.scrollTop - msgEl.clientHeight <= 96;
      chatScrollStates[key] = {
        scrollTop: msgEl.scrollTop,
        atBottom,
      };
      if (!atBottom) {
        forceChatScrollBottomKeys.delete(key);
      }
    });
  });

  document.querySelectorAll<HTMLImageElement>(".group-messages img.group-media-img").forEach((img) => {
    const recordDimAndReconcile = () => {
      if (img.naturalWidth > 0 && img.naturalHeight > 0) {
        const size = computeMediaImgDisplaySize(img.naturalWidth, img.naturalHeight);
        const dimKey = img.dataset.dimKey;
        if (dimKey) {
          mediaImageDimensions.set(dimKey, size);
        }
        if (!img.style.width || !img.style.height) {
          img.style.width = `${size.width}px`;
          img.style.height = `${size.height}px`;
        }
        reconcileChatScrollAfterMediaLoad(img);
      }
    };
    if (img.complete && img.naturalWidth > 0) {
      recordDimAndReconcile();
    }
    img.addEventListener("load", recordDimAndReconcile);
  });

  document.querySelectorAll<HTMLVideoElement>(".group-messages video.group-media-video").forEach((video) => {
    const onVideoMeta = () => reconcileChatScrollAfterMediaLoad(video);
    if (video.readyState >= 1) {
      onVideoMeta();
    }
    video.addEventListener("loadedmetadata", onVideoMeta);
  });
}

function saveChatMessageScrollPositions(): void {
  document.querySelectorAll<HTMLElement>(".group-messages[data-chat-scroll-key]").forEach((msgEl) => {
    const key = msgEl.dataset.chatScrollKey;
    if (!key || msgEl.clientHeight <= 0) return;
    if (chatScrollStates[key] && msgEl.dataset.userScrolled !== "1") {
      return;
    }
    const atBottom = msgEl.scrollHeight - msgEl.scrollTop - msgEl.clientHeight <= 96;
    chatScrollStates[key] = {
      scrollTop: msgEl.scrollTop,
      atBottom,
    };
  });
}

function restoreChatMessageScrollPositions(): void {
  document.querySelectorAll<HTMLElement>(".group-messages[data-chat-scroll-key]").forEach((msgEl) => {
    const key = msgEl.dataset.chatScrollKey;
    if (!key) return;
    const saved = chatScrollStates[key];
    const forceBottom = forceChatScrollBottomKeys.has(key);
    if (forceBottom || !saved || saved.atBottom) {
      setChatScrollTopProgrammatically(msgEl, msgEl.scrollHeight, true);
      if (forceBottom && msgEl.clientHeight > 0) {
        forceChatScrollBottomKeys.delete(key);
      }
      if (msgEl.clientHeight > 0) {
        requestAnimationFrame(() => {
          if (
            msgEl.isConnected &&
            msgEl.dataset.userScrolled !== "1" &&
            (chatScrollStates[key]?.atBottom ?? true) &&
            msgEl.scrollHeight - msgEl.scrollTop - msgEl.clientHeight > 2
          ) {
            setChatScrollTopProgrammatically(msgEl, msgEl.scrollHeight, true);
          }
        });
      }
    } else {
      setChatScrollTopProgrammatically(msgEl, saved.scrollTop, false);
    }
  });
  if (pendingScrollMessageId) {
    const targetId = pendingScrollMessageId;
    const hitEl = document.querySelector<HTMLElement>(`.group-msg[data-msg-id="${CSS.escape(targetId)}"]`);
    if (hitEl) {
      pendingScrollMessageId = null;
      hitEl.scrollIntoView({ behavior: "smooth", block: "center" });
      hitEl.classList.add("is-search-hit");
      window.setTimeout(() => {
        hitEl.classList.remove("is-search-hit");
      }, 2200);
    }
  }
}

function saveScrollPosition(preserveModalScroll = true): void {
  if (!snapshot) return;
  const listEl = document.querySelector<HTMLElement>(".account-list");
  if (listEl) {
    if (viewMode === "groups") {
      lastGroupListScroll = listEl.scrollTop;
    } else {
      scrollOffsets[snapshot.selectedProviderId] = listEl.scrollTop;
    }
  }
  const mobileScrollEl = document.querySelector<HTMLElement>(".mobile-im-scroll");
  if (mobileScrollEl) {
    scrollOffsets[`mobile:${mobileTab}`] = mobileScrollEl.scrollTop;
  }
  const desktopScrollEl = document.querySelector<HTMLElement>(".wx-list-scroll");
  if (desktopScrollEl) {
    scrollOffsets[`desktop:${desktopTab}`] = desktopScrollEl.scrollTop;
  }
  const chatFilterBarEl = document.querySelector<HTMLElement>(".wx-chat-filter-bar");
  if (chatFilterBarEl) {
    lastChatFilterBarScrollLeft = chatFilterBarEl.scrollLeft;
  }
  saveChatMessageScrollPositions();
  if (preserveModalScroll) {
    const modalOverlayEl = document.querySelector<HTMLElement>(".inline-modal");
    if (modalOverlayEl) {
      modalOverlayScrollTop = modalOverlayEl.scrollTop;
    }
    const pickerEl = document.querySelector<HTMLElement>(".group-member-picker");
    if (pickerEl) {
      groupMemberPickerScrollTop = pickerEl.scrollTop;
    }
    const modalCardEl = document.querySelector<HTMLElement>(".modal-card");
    if (modalCardEl) {
      modalCardScrollTop = modalCardEl.scrollTop;
    }
    const nextInner: Record<string, number> = {};
    for (const sel of MODAL_INNER_SCROLL_SELECTORS) {
      const el = document.querySelector<HTMLElement>(sel);
      if (el) {
        nextInner[sel] = el.scrollTop;
      }
    }
    modalInnerScrollTops = nextInner;
  } else {
    modalOverlayScrollTop = 0;
    groupMemberPickerScrollTop = 0;
    modalCardScrollTop = 0;
    modalInnerScrollTops = {};
  }
}

function restoreScrollPosition(): void {
  if (!snapshot) return;
  suppressQuotaScrollHideUntil = Date.now() + 180;
  const listEl = document.querySelector<HTMLElement>(".account-list");
  if (listEl) {
    listEl.scrollTop =
      viewMode === "groups"
        ? lastGroupListScroll
        : (scrollOffsets[snapshot.selectedProviderId] ?? 0);
  }
  const mobileScrollEl = document.querySelector<HTMLElement>(".mobile-im-scroll");
  if (mobileScrollEl) {
    mobileScrollEl.scrollTop = scrollOffsets[`mobile:${mobileTab}`] ?? 0;
  }
  const desktopScrollEl = document.querySelector<HTMLElement>(".wx-list-scroll");
  if (desktopScrollEl) {
    desktopScrollEl.scrollTop = scrollOffsets[`desktop:${desktopTab}`] ?? 0;
  }
  const chatFilterBarEl = document.querySelector<HTMLElement>(".wx-chat-filter-bar");
  if (chatFilterBarEl) {
    chatFilterBarEl.scrollLeft = lastChatFilterBarScrollLeft;
  }
  restoreChatMessageScrollPositions();
  if (modal.kind !== "none") {
    const modalOverlayEl = document.querySelector<HTMLElement>(".inline-modal");
    if (modalOverlayEl) {
      modalOverlayEl.scrollTop = modalOverlayScrollTop;
    }
    const pickerEl = document.querySelector<HTMLElement>(".group-member-picker");
    if (pickerEl) {
      pickerEl.scrollTop = groupMemberPickerScrollTop;
    }
    const modalCardEl = document.querySelector<HTMLElement>(".modal-card");
    if (modalCardEl) {
      modalCardEl.scrollTop = modalCardScrollTop;
    }
    for (const sel of MODAL_INNER_SCROLL_SELECTORS) {
      const saved = modalInnerScrollTops[sel];
      if (typeof saved === "number") {
        const el = document.querySelector<HTMLElement>(sel);
        if (el) {
          el.scrollTop = saved;
        }
      }
    }
  }
}

function rerenderPreservingScroll(): void {
  render();
}

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let idx = 0;
  let val = bytes;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return idx === 0 ? `${Math.round(val)} B` : `${val.toFixed(1)} ${units[idx]}`;
}

function formatProgressSummary(evt: UpdateProgressEvent): string {
  if (evt.stage === "verifying") return t("校验中");
  if (evt.stage === "installing") return t("正在替换");
  if (evt.stage === "ready") return t("完成");
  if (evt.stage === "needs_permission") return t("待授权");
  const pct = typeof evt.percent === "number" ? `${evt.percent}%` : "";
  const transferred = evt.total
    ? `${formatBytes(evt.downloaded)} / ${formatBytes(evt.total)}`
    : evt.downloaded > 0
      ? formatBytes(evt.downloaded)
      : "";
  if (pct && transferred) return `${pct} · ${transferred}`;
  return pct || transferred;
}

async function runCheckForUpdates(silent: boolean): Promise<void> {
  if (updateState.checking || updateState.installing) return;
  updateState.checking = true;
  if (!silent) {
    updateState.error = null;
    updateState.outcomeStatus = null;
    updateState.outcomeMessage = null;
    if (modal.kind === "update") {
      rerenderPreservingScroll();
    }
  }
  try {
    const res = await invoke<UpdateCheckResult>("check_for_updates");
    updateState.result = res;
    updateState.error = null;
    updateState.lastCheckedAt = Date.now();
    updateState.lastFailedAt = 0;
  } catch (err) {
    updateState.lastFailedAt = Date.now();
    if (!silent) {
      updateState.error = String(err);
    }
  } finally {
    updateState.checking = false;
    if (!silent || updateState.result?.hasUpdate || modal.kind === "update") {
      rerenderPreservingScroll();
    }
  }
}

async function maybeAutoCheckForUpdates(): Promise<void> {
  return; // self-built fork: in-app update check disabled
  if (updateState.checking || updateState.installing) return;
  const now = Date.now();
  if (updateState.lastCheckedAt === 0) {
    if (updateState.lastFailedAt === 0 || now - updateState.lastFailedAt >= 2 * 60 * 1000) {
      await runCheckForUpdates(true);
    }
    return;
  }
  const interval = updateState.result?.hasUpdate ? 2 * 60 * 60 * 1000 : 30 * 60 * 1000;
  if (now - updateState.lastCheckedAt >= interval) {
    await runCheckForUpdates(true);
  }
}

async function runDownloadAndInstall(): Promise<void> {
  const res = updateState.result;
  if (!res?.downloadUrl || updateState.checking || updateState.installing) return;
  updateState.installing = true;
  updateState.error = null;
  updateState.outcomeStatus = null;
  updateState.outcomeMessage = null;
  lastRenderedUpdateStage = "downloading";
  updateState.progress = {
    stage: "downloading",
    downloaded: 0,
    total: res.size,
    percent: 0,
    message: t("正在准备下载..."),
  };
  rerenderPreservingScroll();
  try {
    const outcome = await invoke<InstallUpdateOutcome>("download_and_install_update", {
      request: {
        version: res.latestVersion,
        downloadUrl: res.downloadUrl,
        sha256: res.sha256,
        filename: res.filename,
      },
    });
    updateState.outcomeStatus = outcome.status;
    updateState.outcomeMessage = outcome.message;
  } catch (err) {
    updateState.error = String(err);
  } finally {
    updateState.installing = false;
    rerenderPreservingScroll();
  }
}

function isModalCloseBlocked(m: ModalMode): boolean {
  if (m.kind === "none") return false;
  if (m.kind === "update") return updateState.installing;
  if (
    m.kind === "add" ||
    m.kind === "rename" ||
    m.kind === "group" ||
    m.kind === "group-knowledge" ||
    m.kind === "brain" ||
    m.kind === "external-agents" ||
    m.kind === "custom-provider" ||
    m.kind === "prompt-templates" ||
    m.kind === "note-editor"
  ) {
    return Boolean(m.saving);
  }
  if (m.kind === "settings") {
    return Boolean(m.saving || m.bridgeSaving || m.imSaving);
  }
  if (m.kind === "sync") {
    return Boolean(
      m.lanShareBusy ||
        m.lanPullBusy ||
        m.lanScanBusy ||
        m.webdavTestBusy ||
        m.webdavPushBusy ||
        m.webdavPullBusy ||
        m.webdavAutoSaving ||
        m.selfHostedAuthBusy ||
        m.selfHostedPullEventsBusy ||
        m.selfHostedDevicesBusy ||
        m.selfHostedLogoutBusy ||
        m.selfHostedRevokingId ||
        m.cloudConfigQrBusy ||
        m.cloudConfigImportBusy ||
        m.fileExportBusy ||
        m.fileImportBusy
    );
  }
  return false;
}

let lastModalTriggerRect: DOMRect | null = null;
if (typeof document !== "undefined") {
  document.addEventListener(
    "pointerdown",
    (ev) => {
      const target = (ev.target as HTMLElement | null)?.closest<HTMLElement>(
        "button, .wx-rail-btn, .wx-rail-util-btn, .account-row, [role='button']"
      );
      if (target && !target.closest(".inline-modal")) {
        lastModalTriggerRect = target.getBoundingClientRect();
      }
    },
    true
  );
}

async function closeCurrentModal(): Promise<void> {
  const prev = modalReturnStack.pop();
  if (prev) {
    await setModal(prev, { preserveReturnStack: true });
    return;
  }
  if (snapshot && !isMobilePlatform(snapshot.platform)) {
    const card = document.querySelector<HTMLElement>(".wx-desktop > .inline-modal .modal-card");
    if (card) {
      await animateModalMorphClose(card, lastModalTriggerRect);
    }
  }
  await setModal({ kind: "none" });
}

async function setModal(
  next: ModalMode,
  opts?: { preserveReturnStack?: boolean }
): Promise<void> {
  if (modal.kind === "sync" && next.kind !== "sync" && modal.lanShareInfo) {
    void invoke("stop_lan_sync_share").catch(() => {});
  }
  if (!opts?.preserveReturnStack) {
    const isParentModal = modal.kind === "cue-auth" || modal.kind === "notes-mobile";
    const isChildModal =
      next.kind === "media-preview" ||
      next.kind === "note-picker" ||
      next.kind === "note-editor";
    if (isParentModal && isChildModal) {
      modalReturnStack.push(modal);
    } else if (next.kind === "none") {
      modalReturnStack = [];
    }
  }
  const prevKind = modal.kind;
  const wasActive = prevKind !== "none";
  const isActive = next.kind !== "none";
  if (isActive) {
    hideQuotaHoverPopover();
  }
  if (prevKind === "cue-auth" && next.kind !== "cue-auth") {
    cueStageBusy = false;
    cueDirectSending = false;
  }
  if (next.kind !== prevKind) {
    if (prevKind === "settings" && modal.kind === "settings" && next.kind !== "settings") {
      imQrPollSeq += 1;
      stopImStatusPolling();
      const savedZoom = clampUiZoomPercent(snapshot?.settings?.uiZoomPercent);
      if (modal.uiZoomPercent !== savedZoom) {
        void applyFrontendUiZoom(savedZoom, false);
      }
    }
    shouldAnimateModal = isActive;
    modalOverlayScrollTop = 0;
    groupMemberPickerScrollTop = 0;
    modalCardScrollTop = 0;
    modalInnerScrollTops = {};
  }
  const wasOverlay = wasActive;
  const nextOverlay = isActive;
  modal = next;
  if (wasOverlay !== nextOverlay) {
    lastSyncedDesktopOverlayActive = nextOverlay;
    try {
      snapshot = await invoke<ManagerSnapshot>("set_modal_active", {
        active: nextOverlay,
      });
    } catch (err) {
      if (snapshot) {
        snapshot = { ...snapshot, notice: String(err) };
      }
    }
  }
  render();
  if (next.kind === "add" || next.kind === "rename") {
    const input = document.querySelector<HTMLInputElement>("#modal-alias-input");
    if (input) {
      input.focus();
      input.select();
    }
  } else if (next.kind === "group") {
    const input = document.querySelector<HTMLInputElement>("#modal-group-name-input");
    if (input) {
      input.focus();
      input.select();
    }
  } else if (next.kind === "group-knowledge") {
    document.querySelector<HTMLTextAreaElement>("#modal-group-context-input")?.focus();
  } else if (next.kind === "settings") {
    document.querySelector<HTMLInputElement>("#modal-shortcut-input")?.focus();
  } else if (next.kind === "remove" || next.kind === "delete-group") {
    document.querySelector<HTMLButtonElement>("#modal-confirm-btn")?.focus();
  }
}

let navSwitchGen = 0;

async function callCommand(
  cmd: string,
  args: Record<string, unknown> = {},
  optimisticTarget: AccountKey | null = null
): Promise<boolean> {
  const isNavCmd =
    cmd === "switch_account" || cmd === "select_group_chat" || cmd === "select_provider";
  const isGroupSendCmd = cmd === "send_group_message";
  if (isNavCmd) {
    const myGen = ++navSwitchGen;
    saveScrollPosition();
    if (optimisticTarget) {
      optimisticSwitching = optimisticTarget;
      if (snapshot) {
        snapshot = { ...snapshot, activeAccount: null };
      }
      render();
      restoreScrollPosition();
    }
    try {
      const nextSnap = await invoke<ManagerSnapshot>(cmd, args);
      if (myGen !== navSwitchGen) return true;
      snapshot = nextSnap;
      syncViewModeFromSnapshot(snapshot);
      return true;
    } catch (err) {
      if (myGen === navSwitchGen && snapshot) {
        snapshot = { ...snapshot, notice: String(err) };
      }
      return false;
    } finally {
      if (myGen === navSwitchGen) {
        optimisticSwitching = null;
        render();
        restoreScrollPosition();
      }
    }
  }
  if (isGroupSendCmd) {
    saveScrollPosition();
    try {
      snapshot = await invoke<ManagerSnapshot>(cmd, args);
      syncViewModeFromSnapshot(snapshot);
      return true;
    } catch (err) {
      if (snapshot) {
        snapshot = { ...snapshot, notice: String(err) };
      }
      return false;
    } finally {
      render();
      restoreScrollPosition();
    }
  }
  if (busy) return false;
  busy = true;
  saveScrollPosition();
  if (optimisticTarget) {
    optimisticSwitching = optimisticTarget;
    if (snapshot) {
      snapshot = { ...snapshot, activeAccount: null };
    }
    render();
    restoreScrollPosition();
  }
  try {
    snapshot = await invoke<ManagerSnapshot>(cmd, args);
    syncViewModeFromSnapshot(snapshot);
    return true;
  } catch (err) {
    if (
      (cmd === "add_account" && modal.kind === "add") ||
      (cmd === "rename_account" && modal.kind === "rename") ||
      (cmd === "clear_account_data" && modal.kind === "rename") ||
      (cmd === "import_account_cookies" && modal.kind === "rename") ||
      ((cmd === "create_group_chat" || cmd === "update_group_chat") && modal.kind === "group") ||
      ((cmd === "update_group_knowledge" || cmd === "reset_group_thread_binding") &&
        modal.kind === "group-knowledge") ||
      ((cmd === "upsert_external_agent" || cmd === "delete_external_agent") &&
        (modal.kind === "external-agents" || modal.kind === "brain")) ||
      (cmd === "update_app_settings" && modal.kind === "settings")
    ) {
      modal.error = String(err);
    } else if (snapshot) {
      snapshot = { ...snapshot, notice: String(err) };
    }
    return false;
  } finally {
    optimisticSwitching = null;
    busy = false;
    render();
    restoreScrollPosition();
  }
}

function currentProvider(state: ManagerSnapshot): ProviderInfo {
  return (
    state.providers.find((p) => p.id === state.selectedProviderId) ??
    state.providers[0]
  );
}

function renderUpdateModal(): string {
  const res = updateState.result;
  const curVer = res ? res.currentVersion : "...";
  const hasUpdate = Boolean(res?.hasUpdate);
  const title = hasUpdate
    ? t("发现新版本 v{0}", escapeHtml(res!.latestVersion))
    : t("检查更新");

  const versionRow = res
    ? `
      <div class="update-version-row">
        <span class="update-version-pill">${tHtml("当前 v{0}", escapeHtml(curVer))}</span>
        ${
          hasUpdate
            ? `<span>→</span><span class="update-version-pill latest">${tHtml("最新 v{0}", escapeHtml(res.latestVersion))}</span>`
            : ""
        }
        ${res.size ? `<span class="update-size-label">${escapeHtml(formatBytes(res.size))}</span>` : ""}
      </div>
    `
    : `<div class="modal-desc">${tHtml("正在连接 GitHub Releases 检查版本信息...")}</div>`;

  let bodyHtml = "";
  if (updateState.checking && !res) {
    bodyHtml = `
      <div class="update-progress-wrap">
        <div class="update-progress-track"><div class="update-progress-fill indeterminate"></div></div>
      </div>
    `;
  } else if (res) {
    const noteText = res.releaseNotes.trim();
    if (hasUpdate) {
      bodyHtml += `<div class="update-notes">${escapeHtml(noteText || t("包含稳定性改进与问题修复。"))}</div>`;
      if (!res.downloadUrl) {
        bodyHtml += `<div class="modal-desc">${tHtml("当前发布尚未包含本平台自动安装包，请点击「发布页」手动下载。")}</div>`;
      }
    } else {
      bodyHtml += `<div class="modal-desc">${escapeHtml(noteText || t("当前已是最新版本。"))}</div>`;
    }
  }

  const prog = updateState.progress;
  const showProgress =
    prog &&
    prog.stage !== "error" &&
    (updateState.installing ||
      updateState.outcomeStatus === "restarting" ||
      prog.stage === "ready");
  if (showProgress) {
    lastRenderedUpdateStage = prog.stage;
    const isIndeterminate = prog.percent === null;
    const widthStyle = isIndeterminate ? "" : `style="width:${Math.max(0, Math.min(100, prog.percent!))}%"`;
    bodyHtml += `
      <div class="update-progress-wrap">
        <div class="update-progress-meta">
          <span id="update-progress-text">${escapeHtml(tBackend(prog.message))}</span>
          <span id="update-progress-pct" class="update-progress-pct">${escapeHtml(formatProgressSummary(prog))}</span>
        </div>
        <div class="update-progress-track">
          <div id="update-progress-bar" class="update-progress-fill ${isIndeterminate ? "indeterminate" : ""}" ${widthStyle}></div>
        </div>
      </div>
    `;
  }

  if (updateState.outcomeMessage) {
    bodyHtml += `<div class="update-outcome-box">${escapeHtml(tBackend(updateState.outcomeMessage))}</div>`;
  }
  if (updateState.error) {
    bodyHtml += `<div class="update-error-box">${escapeHtml(tBackend(updateState.error))}</div>`;
  }

  const canInstall = hasUpdate && Boolean(res?.downloadUrl);
  const disablePrimary =
    updateState.checking ||
    updateState.installing ||
    updateState.outcomeStatus === "restarting";
  const primaryBtn = canInstall
    ? `<button id="update-install-btn" class="btn primary" type="button" ${disablePrimary ? "disabled" : ""}>${
        updateState.installing
          ? t("更新中...")
          : updateState.outcomeStatus === "needs_permission"
            ? t("已授权，继续安装")
            : snapshot?.platform === "ios"
              ? t("前往下载 IPA")
              : t("立即下载并更新")
      }</button>`
    : `<button id="update-recheck-btn" class="btn primary" type="button" ${disablePrimary ? "disabled" : ""}>${
        updateState.checking ? t("检查中...") : t("重新检查")
      }</button>`;

  const pageBtn = res?.releasePageUrl
    ? `<button id="update-open-page-btn" class="btn" type="button">${tHtml("发布页")}</button>`
    : "";

  return `
    <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
      <div class="modal-card">
        <div class="modal-title">${title}</div>
        ${versionRow}
        ${bodyHtml}
        <div class="modal-footer">
          <button id="modal-cancel-btn" class="btn" type="button" ${updateState.installing ? "disabled" : ""}>${tHtml("关闭")}</button>
          <button id="update-community-btn" class="btn" type="button">${tHtml("交流群")}</button>
          ${pageBtn}
          ${primaryBtn}
        </div>
      </div>
    </div>
  `;
}

function supportsAccountProxy(platform: ManagerSnapshot["platform"]): boolean {
  return (
    platform === "macos" ||
    platform === "windows" ||
    platform === "ios" ||
    platform === "android"
  );
}

function formatGroupPickerHint(
  eligibleCount: number,
  ineligibleCount: number,
  selectedCount: number,
  hasPickerContent: boolean
): string {
  if (eligibleCount === 0 && !hasPickerContent) {
    return t("暂无可用成员，请先登录网页账号或添加 API / CLI 成员。");
  }
  if (ineligibleCount > 0) {
    return t("已自动过滤 {0} 个未登录或登录失效网页账号（已选 {1}/30）。", ineligibleCount, selectedCount);
  }
  return t("支持网页账号与 API / CLI 混合协同（已选 {0}/30）。", selectedCount);
}

function renderModal(state: ManagerSnapshot, provider: ProviderInfo): string {
  const platform = state.platform;
  if (modal.kind === "none") {
    if (!isMobilePlatform(platform)) {
      const extCtx = buildDesktopExtensionContext(state);
      for (const ext of getDesktopExtensions()) {
        const html = ext.renderModal?.(extCtx);
        if (html) return html;
      }
    }
    return "";
  }
  if (modal.kind === "update") {
    return renderUpdateModal();
  }
  if (modal.kind === "community") {
    const info = modal.data;
    const qqQrSrc = info?.qrDataUrl || "/community-qr.jpg";
    const wechatQrSrc = info?.wechatQrDataUrl || "/community-wechat-qr.jpg";
    const groupNumber = info?.wechatId || "1134249277";
    const telegramUrl = info?.telegramUrl || "https://t.me/+MvesIGdQFGxiODk9";
    const qrBody = modal.loading
      ? `<div class="community-qr-placeholder"><div class="community-spinner"></div><span>${tHtml("正在获取最新交流群二维码…")}</span></div>`
      : `
        <div class="community-qr-grid">
          <div class="community-qr-item">
            <div class="community-qr-label">${tHtml("QQ 交流群")}</div>
            <div class="community-qr-frame"><img src="${escapeHtml(qqQrSrc)}" alt="${tHtml("QQ交流群二维码")}" class="community-qr-img" /></div>
          </div>
          <div class="community-qr-item">
            <div class="community-qr-label">${tHtml("微信交流群")}</div>
            <div class="community-qr-frame"><img src="${escapeHtml(wechatQrSrc)}" alt="${tHtml("微信交流群二维码")}" class="community-qr-img" /></div>
          </div>
        </div>
      `;

    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card community-modal-card">
          <div class="modal-title">${escapeHtml(t(info?.title || "加入「叠号」AI交流群"))}</div>
          <div class="modal-desc">${escapeHtml(t(info?.subtitle || "问题反馈 · 许愿新 AI 平台适配 · 交流多账号玩法"))}</div>
          <div class="community-qr-stage">${qrBody}</div>
          <div class="community-tip-box">${escapeHtml(t(info?.groupTip || "可扫码加入 QQ 群（群号 1134249277）或微信群，也可直接加入 Telegram 群组。"))}</div>
          <div class="community-wechat-row">
            <span>${tHtml("QQ 群号：")}<code>${escapeHtml(groupNumber)}</code></span>
            <button id="community-copy-wechat-btn" class="btn mini-test-btn" data-copy-wechat="${escapeHtml(groupNumber)}" type="button">${tHtml("复制群号")}</button>
          </div>
          <div class="community-wechat-row">
            <span>${tHtml("Telegram 群组：")}</span>
            <button id="community-open-telegram-btn" class="btn mini-test-btn" data-telegram-url="${escapeHtml(telegramUrl)}" type="button">${tHtml("打开 Telegram 群")}</button>
            <button id="community-copy-telegram-btn" class="btn mini-test-btn" data-copy-telegram="${escapeHtml(telegramUrl)}" type="button">${tHtml("复制链接")}</button>
          </div>
          ${info?.updatedAt ? `<div class="modal-hint">${tHtml("更新时间：{0}", escapeHtml(info.updatedAt))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("关闭")}</button>
            <button id="community-open-github-btn" class="btn" data-github-url="${escapeHtml(info?.githubUrl || "https://github.com/santian2026/multi-agent-account-manager/discussions")}" type="button">${tHtml("GitHub 讨论区")}</button>
            <button id="community-refresh-btn" class="btn primary" type="button" ${modal.loading ? "disabled" : ""}>${modal.loading ? t("刷新中...") : t("刷新二维码")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "sponsor") {
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card sponsor-modal-card">
          <div class="modal-title">${tHtml("Token 赞助")}</div>
          <div class="modal-desc">${tHtml("如果「叠号」帮你省下了时间，欢迎赞助一点 AI Token 续命 ☕")}</div>
          <div class="sponsor-qr-grid">
            <div class="community-qr-item">
              <div class="community-qr-label">${tHtml("微信支付")}</div>
              <div class="community-qr-frame"><img src="/sponsor-wechat.jpg" alt="${tHtml("微信支付二维码")}" class="sponsor-qr-img" /></div>
            </div>
            <div class="community-qr-item">
              <div class="community-qr-label">${tHtml("支付宝")}</div>
              <div class="community-qr-frame"><img src="/sponsor-alipay.jpg" alt="${tHtml("支付宝二维码")}" class="sponsor-qr-img" /></div>
            </div>
            <div class="community-qr-item">
              <div class="community-qr-label">${tHtml("币安支付")}</div>
              <div class="community-qr-frame"><img src="/sponsor-binance.png" alt="${tHtml("币安支付二维码")}" class="sponsor-qr-img" /></div>
            </div>
          </div>
          <div class="community-tip-box">${tHtml("开源免费、纯属自愿，感谢每一份支持！")}</div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn primary" type="button">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "sync") {
    const busyAny = Boolean(
      modal.lanShareBusy ||
        modal.lanPullBusy ||
        modal.lanScanBusy ||
        modal.webdavTestBusy ||
        modal.webdavPushBusy ||
        modal.webdavPullBusy ||
        modal.webdavAutoSaving ||
        modal.selfHostedAuthBusy ||
        modal.selfHostedPullEventsBusy ||
        modal.selfHostedDevicesBusy ||
        modal.selfHostedLogoutBusy ||
        Boolean(modal.selfHostedRevokingId) ||
        modal.cloudConfigQrBusy ||
        modal.cloudConfigImportBusy ||
        modal.fileExportBusy ||
        modal.fileImportBusy
    );
    const shareInfo = modal.lanShareInfo;
    const isRelayActive = shareInfo?.mode === "relay";
    const exportRes = modal.fileExportResult;
    const summary = modal.importSummary;
    const selectedKeySet = new Set(modal.selectedAccountKeys.map((k) => k.toLowerCase()));
    const totalSyncAccounts = state.accounts.length;
    const selectedSyncAccounts = state.accounts.filter((a) =>
      selectedKeySet.has(`${a.providerId}:${a.uuid}`.toLowerCase())
    ).length;
    const syncAccountPickerHtml =
      totalSyncAccounts > 0
        ? `
          <div class="sync-account-picker">
            <div class="sync-account-picker-head">
              <span id="sync-account-picker-count">${tHtml("同步 / 导出账号：{0}", selectedSyncAccounts === totalSyncAccounts ? t("全部 {0} 个", totalSyncAccounts) : t("已选 {0} / {1} 个", selectedSyncAccounts, totalSyncAccounts))}</span>
              <button id="sync-account-picker-toggle" class="mini-btn" type="button" ${busyAny ? "disabled" : ""}>${modal.accountPickerExpanded ? t("收起") : t("选择账号")}</button>
            </div>
            ${
              modal.accountPickerExpanded
                ? `
              <div class="sync-account-picker-actions">
                <button id="sync-account-select-all" class="mini-btn" type="button" ${busyAny ? "disabled" : ""}>${tHtml("全选")}</button>
                <button id="sync-account-select-none" class="mini-btn" type="button" ${busyAny ? "disabled" : ""}>${tHtml("清空")}</button>
              </div>
              <div class="sync-account-picker-list">
                ${state.accounts
                  .map((acc) => {
                    const key = `${acc.providerId}:${acc.uuid}`;
                    const checked = selectedKeySet.has(key.toLowerCase());
                    const providerLabel = acc.providerId === "muse" ? "Muse" : acc.providerId === "hark" ? "Hark" : acc.providerId === "cue" ? "Cue" : acc.providerId === "xiaodou" ? t("小豆") : acc.providerId === "dot" ? "Dot" : acc.providerId;
                    const authLabel = acc.authState === "authenticated" ? t("已登录") : t("未登录");
                    return `
                      <label class="sync-account-pick-item">
                        <input class="sync-account-pick-cb" type="checkbox" data-account-key="${escapeHtml(key)}" ${checked ? "checked" : ""} ${busyAny ? "disabled" : ""} />
                        <span class="sync-account-pick-tag">${escapeHtml(providerLabel)}</span>
                        <span class="sync-account-pick-name">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
                        <span class="sync-account-pick-auth ${acc.authState === "authenticated" ? "ok" : ""}">${authLabel}</span>
                      </label>
                    `;
                  })
                  .join("")}
              </div>
            `
                : ""
            }
          </div>
        `
        : "";
    const tabBody =
      modal.tab === "lan"
        ? `
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("作为发送端（生成临时加密共享）")}</div>
            <label class="sync-relay-toggle">
              <input id="sync-relay-toggle" type="checkbox" ${modal.relayEnabled ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("启用官网 / Cloudflare 加密中转通道（默认关闭，跨网或开代理时可选）")}</span>
            </label>
            ${
              modal.relayEnabled
                ? `
              <div class="sync-privacy-note">${tHtml("不收集任何用户数据：每次同步均在本地随机生成一次性 256-bit 密钥进行 AES-256-GCM 端到端加密，密钥仅包含在二维码/同步串中，绝不上传服务端；服务端仅临时暂存纯密文，无法解密，3 分钟或拉取完成后立即销毁。")}</div>
              <div class="sync-inline-row">
                <input id="sync-relay-url" class="modal-input" maxlength="260" placeholder="${tHtml("官网或自建 Cloudflare Worker 地址（https://...）")}" value="${escapeHtml(modal.relayUrlDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
                <button id="sync-lan-start-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.lanShareBusy ? t("上传密文中...") : isRelayActive ? t("重新生成") : t("生成随机加密中转码")}</button>
              </div>
            `
                : `
              <div class="modal-hint">${tHtml("默认仅通过本地局域网点对点直连（3 分钟或最多 3 次拉取后自动关闭）。")}</div>
              <div class="sync-inline-row">
                <input id="sync-lan-share-pass" class="modal-input" maxlength="64" placeholder="${tHtml("同步口令（留空自动生成 6 位数字 PIN）")}" value="${escapeHtml(modal.lanSharePassDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
                <button id="sync-lan-start-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.lanShareBusy ? t("开启中...") : shareInfo && !isRelayActive ? t("重新开启") : t("开启共享")}</button>
              </div>
            `
            }
            ${
              shareInfo
                ? `
              <div class="sync-qr-wrap">
                <div class="sync-qr-box">${shareInfo.qrSvg}</div>
                <div class="sync-meta-grid">
                  <span class="sync-meta-label">${isRelayActive ? t("中转通道") : t("局域网地址")}</span>
                  <span class="sync-meta-val">${escapeHtml(shareInfo.address)}</span>
                  <span class="sync-meta-label">${isRelayActive ? t("端到端加密") : t("同步口令")}</span>
                  <span class="sync-meta-val">${escapeHtml(shareInfo.passphrase)}</span>
                  <span class="sync-meta-label">${tHtml("打包内容")}</span>
                  <span>${tHtml("{0} 个账号（含 {1} 个登录态）", shareInfo.accountCount, shareInfo.cookieAccountCount)}</span>
                  <span class="sync-meta-label">${isRelayActive ? t("销毁策略") : t("有效期")}</span>
                  <span>${tHtml("约 3 分钟 / 最多 {0} 次拉取{1}", shareInfo.maxDownloads, isRelayActive ? t("后自动销毁") : "")}</span>
                </div>
                <div class="sync-ops-row">
                  <button id="sync-lan-copy-uri-btn" class="mini-btn" type="button">${tHtml("复制同步串")}</button>
                  <button id="sync-lan-stop-btn" class="mini-btn danger-btn" type="button">${isRelayActive ? t("立即销毁并停止") : t("停止共享")}</button>
                </div>
              </div>
            `
                : ""
            }
          </div>
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("作为接收端（扫码或输入同步串拉取）")}</div>
            ${
              isMobilePlatform(state.platform)
                ? `<button id="sync-lan-scan-btn" class="btn primary sync-scan-btn" type="button" ${busyAny ? "disabled" : ""}>${ICON_QR_SCAN}<span>${modal.lanScanBusy ? t("正在识别并同步...") : t("扫码直接同步")}</span></button>`
                : ""
            }
            <input id="sync-lan-pull-addr" class="modal-input" maxlength="512" placeholder="${tHtml("输入局域网地址或粘贴 maam-sync:// 同步串（支持局域网与中转码）")}" value="${escapeHtml(modal.lanPullAddrDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
            <div class="sync-inline-row">
              <input id="sync-lan-pull-pass" class="modal-input" maxlength="128" placeholder="${tHtml("口令或二维码自动填入的端到端密钥片段")}" value="${escapeHtml(modal.lanPullPassDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
              <button id="sync-lan-pull-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.lanPullBusy ? t("拉取中...") : t("拉取并合并")}</button>
            </div>
          </div>
        `
        : modal.tab === "webdav"
          ? (() => {
              const syncModal = modal;
              const qrDetailsHtml = (summaryText: string, showGen: boolean) => `
          <details class="sync-section sync-collapse-box" ${syncModal.cloudConfigQr ? "open" : ""}>
            <summary class="sync-collapse-summary">${summaryText}</summary>
            <div class="sync-collapse-body">
              <div class="modal-hint">${tHtml("配置码包含当前服务地址、账号凭据与端到端加密口令，仅限本人设备间绑定。")}</div>
              <div class="sync-ops-row">
                ${showGen ? `<button id="sync-cloud-cfg-gen-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${syncModal.cloudConfigQrBusy ? t("生成中...") : t("生成配置二维码")}</button>` : ""}
                ${
                  isMobilePlatform(state.platform)
                    ? `<button id="sync-cloud-cfg-scan-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${syncModal.cloudConfigImportBusy ? t("识别中...") : t("扫码导入云配置")}</button>`
                    : ""
                }
              </div>
              ${
                syncModal.cloudConfigQr
                  ? `
                <div class="sync-qr-wrap">
                  <div class="sync-qr-box">${syncModal.cloudConfigQr.qrSvg}</div>
                  <div class="sync-ops-row">
                    <button id="sync-cloud-cfg-copy-btn" class="mini-btn" type="button">${tHtml("复制配置串")}</button>
                  </div>
                </div>
              `
                  : ""
              }
              <div class="sync-inline-row">
                <input id="sync-cloud-cfg-input" class="modal-input" maxlength="8192" placeholder="${tHtml("粘贴另一台设备生成的 maam-cloud-cfg://... 配置串")}" value="${escapeHtml(syncModal.cloudConfigImportDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
                <button id="sync-cloud-cfg-import-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${syncModal.cloudConfigImportBusy ? t("导入中...") : t("导入并拉取同步")}</button>
              </div>
            </div>
          </details>
        `;
              const providerTabsHtml = `
            <div class="cloud-provider-tabs">
              <button class="cloud-provider-tab ${modal.cloudProvider === "self_hosted" ? "active" : ""}" data-cloud-provider="self_hosted" type="button" ${busyAny ? "disabled" : ""}>${tHtml("自建同步服务")}</button>
              <button class="cloud-provider-tab ${modal.cloudProvider === "webdav" ? "active" : ""}" data-cloud-provider="webdav" type="button" ${busyAny ? "disabled" : ""}>WebDAV</button>
            </div>
        `;
              if (modal.cloudProvider === "self_hosted") {
                const shLoggedIn =
                  state.settings.webdav?.provider === "self_hosted" &&
                  Boolean(state.settings.webdav?.authToken);
                const shStatus = state.selfHostedSyncStatus;
                const badgeClass = shStatus?.connected
                  ? "online"
                  : shStatus?.connecting
                    ? "connecting"
                    : "offline";
                const badgeLabel = shStatus?.connected
                  ? t("已实时连接")
                  : shStatus?.connecting
                    ? t("连接中...")
                    : t("未实时连接");
                const seqVal =
                  shStatus?.latestSeq ?? state.settings.webdav?.syncEventsCursor ?? 0;
                const revokingId = modal.selfHostedRevokingId;
                const devicesHtml =
                  modal.selfHostedDevicesOpen && modal.selfHostedDevices
                    ? `<div class="self-hosted-device-list">
                        ${
                          modal.selfHostedDevices.length === 0
                            ? `<div class="modal-hint">${tHtml("暂无其他设备记录")}</div>`
                            : modal.selfHostedDevices
                                .map(
                                  (dev) => `
                              <div class="self-hosted-device-row">
                                <div class="self-hosted-device-meta">
                                  <div class="self-hosted-device-name">${escapeHtml(dev.deviceName)} ${dev.current ? `<span class="self-hosted-badge online">${tHtml("本机")}</span>` : ""}</div>
                                  <div class="self-hosted-device-sub">${escapeHtml(dev.platform)} · ${escapeHtml(formatLocalDateTime(dev.lastSeenMs))}</div>
                                </div>
                                <button class="mini-btn danger" data-revoke-device="${escapeHtml(dev.deviceId)}" type="button" ${busyAny ? "disabled" : ""}>${revokingId === dev.deviceId ? t("处理中...") : t("踢出")}</button>
                              </div>
                            `
                                )
                                .join("")
                        }
                      </div>`
                    : "";
                if (shLoggedIn) {
                  return `
          <div class="sync-section">
            ${providerTabsHtml}
            <div class="self-hosted-status-card">
              <div class="self-hosted-status-head">
                <div>
                  <div class="self-hosted-account-label">${tHtml("已登录：{0}", escapeHtml(state.settings.webdav?.username || "-"))}</div>
                  <div class="self-hosted-server-url">${escapeHtml(state.settings.webdav?.url || "")}</div>
                </div>
                <span class="self-hosted-badge ${badgeClass}">${escapeHtml(badgeLabel)} · seq #${seqVal}</span>
              </div>
              ${
                shStatus?.lastError
                  ? `<div class="modal-hint">${escapeHtml(tBackend(shStatus.lastError))}</div>`
                  : ""
              }
              ${
                state.settings.webdav?.lastSyncStatus
                  ? `<div class="modal-hint">${tHtml("最近同步：{0}{1}", escapeHtml(tBackend(state.settings.webdav.lastSyncStatus)), state.settings.webdav.lastSyncAtMs ? ` (${escapeHtml(formatLocalDateTime(state.settings.webdav.lastSyncAtMs))})` : "")}</div>`
                  : ""
              }
              <div class="sync-ops-row">
                <button id="sync-sh-pull-events-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.selfHostedPullEventsBusy ? t("同步中...") : t("立即同步")}</button>
                <button id="sync-webdav-push-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavPushBusy ? t("上传中...") : t("上传快照")}</button>
                <button id="sync-sh-devices-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${modal.selfHostedDevicesBusy ? t("加载中...") : t("已登录设备")}</button>
                <button id="sync-sh-logout-btn" class="btn danger" type="button" ${busyAny ? "disabled" : ""}>${modal.selfHostedLogoutBusy ? t("退出中...") : t("退出账号")}</button>
              </div>
              ${devicesHtml}
            </div>
            ${modal.webdavHint ? `<div class="modal-hint">${escapeHtml(tBackend(modal.webdavHint))}</div>` : ""}
          </div>
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("实时同步与端到端加密设置")}</div>
            <label class="sync-relay-toggle">
              <input id="sync-sh-realtime" type="checkbox" ${modal.selfHostedRealtimeEnabled ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("开启 WebSocket 毫秒级实时推拉（消息 / 笔记 / 账号 / 附件）")}</span>
            </label>
            <div class="sync-inline-row">
              <input id="sync-webdav-sync-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("端到端加密口令（至少 4 位，本机加密不传服务端）")}" value="${escapeHtml(modal.webdavSyncPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              <button id="sync-webdav-auto-save-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavAutoSaving ? t("保存中...") : t("保存设置")}</button>
            </div>
          </div>
          ${qrDetailsHtml(tHtml("跨设备一键绑定（二维码 / 配置串）"), true)}
        `;
                }
                return `
          <div class="sync-section">
            ${providerTabsHtml}
            <div class="modal-hint">${tHtml("连接你自己部署的同步服务端（Docker 或 Cloudflare），基于 WebSocket 实时同步群聊、单聊、笔记、账号与加密附件，服务端只存密文。")}</div>
            <input id="sync-webdav-url" class="modal-input" maxlength="512" placeholder="${tHtml("自建服务端地址（如 https://hub.example.com 或 http://127.0.0.1:8787）")}" value="${escapeHtml(modal.webdavUrlDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
            <div class="self-hosted-auth-card">
              <div class="self-hosted-mode-tabs">
                <button class="cloud-provider-tab ${modal.selfHostedAuthMode === "login" ? "active" : ""}" data-sh-auth-mode="login" type="button" ${busyAny ? "disabled" : ""}>${tHtml("登录已有账号")}</button>
                <button class="cloud-provider-tab ${modal.selfHostedAuthMode === "register" ? "active" : ""}" data-sh-auth-mode="register" type="button" ${busyAny ? "disabled" : ""}>${tHtml("注册新账号")}</button>
              </div>
              <div class="sync-inline-row">
                <input id="sync-webdav-user" class="modal-input" maxlength="64" placeholder="${tHtml("同步用户名（3~64 位）")}" value="${escapeHtml(modal.webdavUserDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
                <input id="sync-sh-pass" class="modal-input" type="password" maxlength="256" placeholder="${tHtml("账号登录密码（至少 6 位）")}" value="${escapeHtml(modal.selfHostedPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              </div>
              ${
                modal.selfHostedAuthMode === "register"
                  ? `<input id="sync-sh-invite" class="modal-input" maxlength="128" placeholder="${tHtml("注册邀请码（若服务端未设置 INVITE_CODE 可留空）")}" value="${escapeHtml(modal.selfHostedInviteDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />`
                  : ""
              }
              <input id="sync-sh-e2ee-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("端到端加密口令（至少 4 位，本机加密不传服务端）")}" value="${escapeHtml(modal.webdavSyncPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              <div class="sync-ops-row">
                <button id="sync-sh-submit-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.selfHostedAuthBusy ? t("连接中...") : modal.selfHostedAuthMode === "register" ? t("注册并连接同步") : t("登录并连接同步")}</button>
              </div>
            </div>
            ${modal.webdavHint ? `<div class="modal-hint">${escapeHtml(tBackend(modal.webdavHint))}</div>` : ""}
          </div>
          ${qrDetailsHtml(tHtml("已有设备？扫码或粘贴配置串快速接入"), false)}
        `;
              }
              return `
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("WebDAV 私有云配置")}</div>
            <div class="modal-hint">${tHtml("支持坚果云、Nextcloud、AList / OpenList、NAS 等标准 WebDAV，所有数据均在本机 AES-256-GCM 端到端加密后上传。")}</div>
            ${providerTabsHtml}
            <input id="sync-webdav-url" class="modal-input" maxlength="512" placeholder="${tHtml("WebDAV 地址（如 https://dav.jianguoyun.com/dav/diehao/）")}" value="${escapeHtml(modal.webdavUrlDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
            <div class="sync-inline-row">
              <input id="sync-webdav-user" class="modal-input" maxlength="128" placeholder="${tHtml("用户名 / 邮箱")}" value="${escapeHtml(modal.webdavUserDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
              <input id="sync-webdav-pass" class="modal-input" type="password" maxlength="256" placeholder="${tHtml("应用密码")}" value="${escapeHtml(modal.webdavPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
            </div>
            <div class="sync-inline-row">
              <input id="sync-webdav-filename" class="modal-input" maxlength="128" placeholder="${tHtml("同步文件名（默认 maam-sync.maam）")}" value="${escapeHtml(modal.webdavFilenameDraft)}" autocomplete="off" spellcheck="false" ${busyAny ? "disabled" : ""} />
              <button id="sync-webdav-test-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavTestBusy ? t("测试中...") : t("测试连接")}</button>
            </div>
            ${modal.webdavHint ? `<div class="modal-hint">${escapeHtml(tBackend(modal.webdavHint))}</div>` : ""}
          </div>
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("端到端加密上传与合并")}</div>
            <input id="sync-webdav-sync-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("设置/输入端到端加密口令（至少 4 位，两端需一致）")}" value="${escapeHtml(modal.webdavSyncPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
            <div class="sync-ops-row">
              <button id="sync-webdav-push-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavPushBusy ? t("加密上传中...") : t("加密上传到云端")}</button>
              <button id="sync-webdav-pull-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavPullBusy ? t("拉取解密中...") : t("从云端拉取并合并")}</button>
            </div>
          </div>
          <div class="sync-section webdav-auto-box">
            <div class="sync-section-title">${tHtml("WebDAV 定时自动同步")}</div>
            <label class="sync-relay-toggle">
              <input id="sync-webdav-auto-enabled" type="checkbox" ${modal.webdavAutoEnabled ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("开启后台定时自动推送变更")}</span>
            </label>
            <label class="sync-relay-toggle">
              <input id="sync-webdav-auto-pull" type="checkbox" ${modal.webdavAutoPullStartup ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("应用启动时自动从云端拉取并合并")}</span>
            </label>
            <label class="sync-relay-toggle">
              <input id="sync-cloud-auto-push-auth" type="checkbox" ${modal.cloudAutoPushOnAuth ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("账号登录 / 导入 Cookie 后即时自动推送最新登录态")}</span>
            </label>
            <label class="sync-relay-toggle">
              <input id="sync-cloud-auto-pull-resume" type="checkbox" ${modal.cloudAutoPullOnResume ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("切回前台或切到失效账号时自动拉取云端最新登录态恢复")}</span>
            </label>
            <label class="sync-relay-toggle">
              <input id="sync-webdav-auto-proxy" type="checkbox" ${modal.webdavAutoIncludeProxy ? "checked" : ""} ${busyAny ? "disabled" : ""} />
              <span>${tHtml("自动同步中包含代理与代理池配置")}</span>
            </label>
            <div class="sync-inline-row">
              <label class="modal-desc" for="sync-webdav-auto-interval">${tHtml("定时同步间隔（分钟）")}</label>
              <select id="sync-webdav-auto-interval" class="modal-input webdav-interval-select" ${busyAny ? "disabled" : ""}>
                ${(() => {
                  const intervalMins = modal.webdavAutoIntervalMins;
                  return [5, 15, 30, 60]
                    .map(
                      (m) =>
                        `<option value="${m}" ${intervalMins === m ? "selected" : ""}>${tHtml("每 {0} 分钟", m)}</option>`
                    )
                    .join("");
                })()}
              </select>
              <button id="sync-webdav-auto-save-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.webdavAutoSaving ? t("保存中...") : t("保存自动同步设置")}</button>
            </div>
            ${
              state.settings.webdav?.lastSyncStatus
                ? `<div class="modal-hint">${tHtml("最近同步：{0}{1}", escapeHtml(tBackend(state.settings.webdav.lastSyncStatus)), state.settings.webdav.lastSyncAtMs ? ` (${escapeHtml(formatLocalDateTime(state.settings.webdav.lastSyncAtMs))})` : "")}</div>`
                : ""
            }
          </div>
          ${qrDetailsHtml(tHtml("跨设备一键绑定（二维码 / 配置串）"), true)}
        `;
            })()
          : `
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("导出加密备份（.maam）")}</div>
            <div class="modal-hint">${tHtml("AES-256-GCM 端到端加密包含所有账号、时区、群聊与 Cookie 登录态（代理配置按上方开关决定）。")}</div>
            <div class="sync-inline-row">
              <input id="sync-file-export-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("设置加密口令（至少 4 位）")}" value="${escapeHtml(modal.fileExportPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              <button id="sync-file-export-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.fileExportBusy ? t("导出中...") : t("导出备份")}</button>
            </div>
            ${
              exportRes
                ? `
              <div class="modal-hint">${tHtml("已加密 {0} 个账号（{1} 个含 Cookie）。{2}", exportRes.accountCount, exportRes.cookieAccountCount, exportRes.savedPath ? `<br/>${tHtml("已保存：")}<code>${escapeHtml(exportRes.savedPath)}</code>` : "")}</div>
              <div class="sync-ops-row">
                ${exportRes.downloadId != null ? `<button id="sync-file-reveal-btn" class="mini-btn" type="button">${tHtml("打开文件位置")}</button>` : ""}
                ${!exportRes.savedPath ? `<button id="sync-file-download-btn" class="mini-btn" type="button">${tHtml("保存 .maam 文件")}</button>` : ""}
                <button id="sync-file-copy-btn" class="mini-btn" type="button">${tHtml("复制密文")}</button>
              </div>
            `
                : ""
            }
          </div>
          <div class="sync-section">
            <div class="sync-section-title">${tHtml("导入并解密备份")}</div>
            <input id="sync-file-picker" class="sync-file-input" type="file" accept=".maam,.json,application/json,text/plain" ${busyAny ? "disabled" : ""} />
            ${modal.fileImportFileName ? `<div class="modal-hint">${tHtml("已读取文件：{0}", escapeHtml(modal.fileImportFileName))}</div>` : ""}
            <textarea id="sync-file-import-json" class="modal-textarea compact-cookie-textarea" rows="3" placeholder="${tHtml("或直接在此粘贴 .maam 加密备份全文")}" spellcheck="false" ${busyAny ? "disabled" : ""}>${escapeHtml(modal.fileImportJsonDraft)}</textarea>
            <div class="sync-inline-row">
              <input id="sync-file-import-pass" class="modal-input" type="password" maxlength="128" placeholder="${tHtml("输入备份时的解密口令")}" value="${escapeHtml(modal.fileImportPassDraft)}" autocomplete="off" ${busyAny ? "disabled" : ""} />
              <button id="sync-file-import-btn" class="btn primary" type="button" ${busyAny ? "disabled" : ""}>${modal.fileImportBusy ? t("导入中...") : t("解密并导入")}</button>
            </div>
          </div>
        `;
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card sync-modal-card">
          <div class="modal-title">${tHtml("多端加密同步")}</div>
          <div class="sync-tabs">
            <button id="sync-tab-lan" class="sync-tab-btn ${modal.tab === "lan" ? "active" : ""}" type="button" ${busyAny ? "disabled" : ""}>${tHtml("扫码 / 局域网")}</button>
            <button id="sync-tab-webdav" class="sync-tab-btn ${modal.tab === "webdav" ? "active" : ""}" type="button" ${busyAny ? "disabled" : ""}>${tHtml("云端自动同步")}</button>
            <button id="sync-tab-file" class="sync-tab-btn ${modal.tab === "file" ? "active" : ""}" type="button" ${busyAny ? "disabled" : ""}>${tHtml("加密备份文件")}</button>
          </div>
          <label class="sync-relay-toggle">
            <input id="sync-include-proxy-toggle" type="checkbox" ${modal.includeProxy ? "checked" : ""} ${busyAny ? "disabled" : ""} />
            <span>${tHtml("同步 / 导出时包含账号代理与代理池配置（默认关闭，跨设备建议关闭）")}</span>
          </label>
          ${syncAccountPickerHtml}
          ${tabBody}
          ${
            summary
              ? `<div class="sync-summary-box">${tHtml("同步成功：新增 {0} 个账号，更新 {1} 个账号，写入 {2} 个登录态{3}{4}{5}", summary.addedAccounts, summary.updatedAccounts, summary.importedCookieAccounts, summary.mergedGroups > 0 ? t("，合并 {0} 个群聊", summary.mergedGroups) : "", (summary.mergedProxyPools ?? 0) > 0 ? t("，合并 {0} 个代理池", summary.mergedProxyPools ?? 0) : "", summary.skippedCookieAccounts > 0 ? t("（{0} 个 Cookie 写入跳过）", summary.skippedCookieAccounts) : "")}</div>`
              : ""
          }
          ${modal.copyHint ? `<div class="modal-hint">${escapeHtml(tBackend(modal.copyHint))}</div>` : ""}
          ${modal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(modal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${busyAny ? "disabled" : ""}>${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "settings") {
    const saving = Boolean(modal.saving);
    const shortcutPresets = [
      { label: t("默认"), val: "CommandOrControl+Shift+M" },
      { label: "Alt+Space", val: "Alt+Space" },
      { label: "Cmd/Ctrl+Alt+A", val: "CommandOrControl+Alt+A" },
      { label: t("禁用"), val: "" },
    ];
    const statusText = state.globalShortcutActive
      ? t("快捷键已生效")
      : state.globalShortcutError
        ? state.globalShortcutError
        : state.settings.globalShortcut
          ? t("未激活")
          : t("已禁用");
    const intervalPresets = [
      { label: t("5 分钟"), val: 5 },
      { label: t("15 分钟"), val: 15 },
      { label: t("30 分钟"), val: 30 },
      { label: t("仅手动"), val: 0 },
    ];
    const maxWarmPresets = [
      { label: t("4 省内存"), val: 4 },
      { label: t("10 均衡"), val: 10 },
      { label: t("16 高保活"), val: 16 },
      { label: t("24 极限"), val: 24 },
    ];
    const idleReclaimPresets = [
      { label: t("不回收"), val: 0 },
      { label: t("15 分钟"), val: 15 },
      { label: t("30 分钟"), val: 30 },
      { label: t("60 分钟"), val: 60 },
    ];
    const mhAccounts = state.accounts.filter(
      (a) => a.providerId === "muse" || a.providerId === "hark"
    );
    const mhLightweightCount = mhAccounts.filter((a) => Boolean(a.lightweightChat)).length;
    const mhWebCount = mhAccounts.length - mhLightweightCount;
    const isMobile = isMobilePlatform(state.platform);
    const supportsProxy = supportsAccountProxy(state.platform);
    const settingsTabs: Array<{ id: SettingsTab; label: string }> = [
      { id: "general", label: t("常规") },
      { id: "appearance", label: t("外观") },
      { id: "automation", label: t("智能与保活") },
      { id: "notifications", label: t("消息提醒") },
      ...(!isMobile ? [{ id: "integrations" as const, label: t("扩展与通道") }] : []),
      ...(supportsProxy || !isMobile ? [{ id: "network" as const, label: t("网络与诊断") }] : []),
    ];
    const requestedTab = modal.tab;
    const activeTab: SettingsTab = settingsTabs.some((tb) => tb.id === requestedTab)
      ? requestedTab
      : "general";

    const generalTabHtml = `
      <label class="setting-row" for="modal-language-select">
        <span class="setting-label">${tHtml("界面语言")}</span>
        <select id="modal-language-select" class="modal-input setting-select">
          <option value="zh-CN" lang="zh-CN" ${getLanguage() === "zh-CN" ? "selected" : ""}>简体中文</option>
          <option value="en" lang="en" ${getLanguage() === "en" ? "selected" : ""}>English</option>
        </select>
      </label>
      <div class="appearance-section">
        <div class="appearance-row-head">
          <div>
            <div class="appearance-title">${tHtml("消息列表排序")}</div>
            <div class="appearance-sub">${desktopChatSortMode === "recent" ? tHtml("有新消息自动跳到最上方；置顶会话始终优先") : isMobile ? tHtml("保持手动长按拖动排定的顺序，不随新消息跳动；置顶会话始终优先") : tHtml("保持手动拖拽排定的顺序，不随新消息跳动；置顶会话始终优先")}</div>
          </div>
          <div class="appearance-seg" role="group">
            <button class="appearance-seg-btn ${desktopChatSortMode === "manual" ? "active" : ""}" data-chat-sort-mode="manual" type="button">${tHtml("固定顺序")}</button>
            <button class="appearance-seg-btn ${desktopChatSortMode === "recent" ? "active" : ""}" data-chat-sort-mode="recent" type="button">${tHtml("新消息置前")}</button>
          </div>
        </div>
      </div>
      ${!isMobile ? `
      <label class="setting-row" for="modal-tray-checkbox">
        <span class="setting-label">${tHtml("关闭主窗口时最小化到系统托盘")}</span>
        <input id="modal-tray-checkbox" class="setting-checkbox" type="checkbox" ${modal.minimizeToTray ? "checked" : ""} ${saving ? "disabled" : ""} />
      </label>
      <div class="setting-field">
        <div class="setting-field-head">
          <label class="modal-desc" for="modal-download-directory">${tHtml("文件下载位置")}</label>
        </div>
        <input id="modal-download-directory" class="modal-input" readonly value="${escapeHtml(modal.downloadDirectory || t("系统默认下载目录"))}" />
        <div class="preset-chips">
          <button id="modal-pick-download-directory" class="btn mini-test-btn" type="button" ${saving || modal.pickingDownloadDirectory ? "disabled" : ""}>${tHtml("选择文件夹")}</button>
          <button id="modal-reset-download-directory" class="btn mini-test-btn" type="button" ${saving || modal.pickingDownloadDirectory || !modal.downloadDirectory ? "disabled" : ""}>${tHtml("恢复默认")}</button>
        </div>
      </div>
      <div class="setting-field">
        <div class="setting-field-head">
          <label class="modal-desc" for="modal-shortcut-input">${tHtml("全局呼出 / 隐藏快捷键")}</label>
          <span class="shortcut-status-pill ${state.globalShortcutActive ? "ok" : state.globalShortcutError ? "err" : ""}" title="${escapeHtml(statusText)}">${escapeHtml(state.globalShortcutActive ? t("已生效") : state.globalShortcutError ? t("注册失败") : t("未启用"))}</span>
        </div>
        <input id="modal-shortcut-input" class="modal-input" maxlength="80" placeholder="${tHtml("CommandOrControl+Shift+M（留空禁用）")}" value="${escapeHtml(modal.globalShortcut)}" autocomplete="off" spellcheck="false" ${saving ? "disabled" : ""} />
        <div class="preset-chips">
          ${shortcutPresets
            .map(
              (p) =>
                `<button class="preset-chip" data-shortcut-preset="${escapeHtml(p.val)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
            )
            .join("")}
        </div>
        ${state.globalShortcutError && !modal.error ? `<div class="modal-hint error-hint">${escapeHtml(tBackend(state.globalShortcutError))}</div>` : `<div class="modal-hint">${tHtml("在任意应用中按下快捷键即可显示或隐藏主窗口；托盘菜单可完全退出。")}</div>`}
      </div>
      ` : ""}
    `;

    const automationTabHtml = `
      <label class="setting-row" for="modal-auto-approve-checkbox">
        <span class="setting-label">${isMobile ? t("自动审批权限请求（协议模式）") : t("自动审批权限请求（前台与后台保活账号）")}</span>
        <input id="modal-auto-approve-checkbox" class="setting-checkbox" type="checkbox" ${modal.autoApprove ? "checked" : ""} ${saving ? "disabled" : ""} />
      </label>
      <div class="modal-hint">${isMobile ? t("开启后，单聊/群聊协议模式的工具授权请求将自动允许，并跳过删除/退出/支付等高危操作。") : t("开启后，单聊/群聊协议模式与保活网页的工具授权请求将自动允许，并跳过删除/退出/支付等高危操作。")}</div>
      <label class="setting-row" for="modal-protocol-transport-checkbox">
        <span class="setting-label">${tHtml("启用协议直连加速（Hark / Muse / Cue / 小豆，失败自动回退 WebView）")}</span>
        <input id="modal-protocol-transport-checkbox" class="setting-checkbox" type="checkbox" ${modal.enableProtocolTransport ? "checked" : ""} ${saving ? "disabled" : ""} />
      </label>
      <label class="setting-row" for="modal-ai-note-access-checkbox">
        <span class="setting-label">${tHtml("允许 AI 读写全局笔记本（单聊与群聊）")}</span>
        <input id="modal-ai-note-access-checkbox" class="setting-checkbox" type="checkbox" data-ai-note-access-toggle="1" ${state.settings.aiNoteAccessEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
      </label>
      <div class="modal-hint">${tHtml("开启后，所有单聊与群聊成员可自动新建/追加/读取笔记；改写或删除整篇笔记前仍需你点击确认。")}</div>
      ${!isMobile ? `
      <label class="setting-row" for="modal-isolate-proxy-checkbox">
        <span class="setting-label">${tHtml("同代理仅保活当前账号（防多号同 IP 限流）")}</span>
        <input id="modal-isolate-proxy-checkbox" class="setting-checkbox" type="checkbox" ${modal.isolateSameProxyKeepAlive ? "checked" : ""} ${saving ? "disabled" : ""} />
      </label>
      <div class="modal-hint">${tHtml("开启后，未配独立代理或共用同一代理的同平台账号仅保持当前活跃窗口，切号自动释放旧窗口；关闭则恢复全部后台预热保活。")}</div>
      <div class="setting-field">
        <div class="setting-field-head">
          <label class="modal-desc" for="modal-max-warm-input">${tHtml("后台保活窗口上限")}</label>
        </div>
        <input id="modal-max-warm-input" class="modal-input" type="number" min="2" max="24" step="1" value="${escapeHtml(String(modal.maxWarmDesktopViews))}" ${saving ? "disabled" : ""} />
        <div class="preset-chips">
          ${maxWarmPresets
            .map(
              (p) =>
                `<button class="preset-chip" data-max-warm-preset="${p.val}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
            )
            .join("")}
        </div>
        <div class="modal-hint">${tHtml("同时保留在后台的网页实例数（2–24）。常用账号多可调大至 16–24；调大将增加内存占用。")}</div>
      </div>
      <div class="setting-field">
        <div class="setting-field-head">
          <label class="modal-desc" for="modal-idle-reclaim-input">${tHtml("后台空闲自动回收（分钟）")}</label>
        </div>
        <input id="modal-idle-reclaim-input" class="modal-input" type="number" min="0" max="180" step="1" value="${escapeHtml(String(modal.idleReclaimMins))}" ${saving ? "disabled" : ""} />
        <div class="preset-chips">
          ${idleReclaimPresets
            .map(
              (p) =>
                `<button class="preset-chip" data-idle-reclaim-preset="${p.val}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
            )
            .join("")}
        </div>
        <div class="modal-hint">${tHtml("超过此时长未使用的后台网页将自动释放（最低保留一半热槽位，切入群聊不再清空）；设为 0 表示不自动回收。")}</div>
      </div>
      ${
        mhAccounts.length > 0
          ? `
        <div class="setting-field">
          <div class="setting-field-head">
            <span class="modal-desc">${tHtml("Muse / Hark 原生轻量模式")}</span>
            <span class="modal-hint">${tHtml("{0} 个网页端 · {1} 个轻量", mhWebCount, mhLightweightCount)}</span>
          </div>
          <div class="preset-chips">
            <button id="modal-batch-lightweight-on-btn" class="btn mini-test-btn" type="button" ${saving || mhWebCount === 0 ? "disabled" : ""}>${tHtml("一键全部切轻量")}</button>
            <button id="modal-batch-lightweight-off-btn" class="btn mini-test-btn" type="button" ${saving || mhLightweightCount === 0 ? "disabled" : ""}>${tHtml("全部切回网页")}</button>
          </div>
          <div class="modal-hint">${tHtml("轻量模式不启网页视图、不占保活名额，几十个账号也能秒切并收发消息；遇到风控验证时点「切回网页端」即可。")}</div>
        </div>
      `
          : ""
      }
      <div class="setting-field">
        <div class="setting-field-head">
          <label class="modal-desc" for="modal-sync-interval-input">${tHtml("后台静默保活 / 额度检测间隔（分钟）")}</label>
        </div>
        <input id="modal-sync-interval-input" class="modal-input" type="number" min="0" max="120" step="1" value="${escapeHtml(String(modal.silentSyncIntervalMins))}" ${saving ? "disabled" : ""} />
        <div class="preset-chips">
          ${intervalPresets
            .map(
              (p) =>
                `<button class="preset-chip" data-sync-interval-preset="${p.val}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.label)}</button>`
            )
            .join("")}
        </div>
        <div class="modal-hint">${tHtml("窗口切回与定时检查均受此间隔限制；设为 0 则仅手动刷新。")}</div>
      </div>
      ` : ""}
    `;

    const notificationsTabHtml = `
      <div class="setting-field">
        <div class="setting-field-head">
          <span class="modal-desc">${tHtml("消息提醒与提示音（协议直聊 / 群聊回复）")}</span>
          <button id="modal-test-notify-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("测试通知")}</button>
        </div>
        <label class="setting-row" for="modal-reply-notification-checkbox">
          <span class="setting-label">${tHtml("AI 回复时弹出系统通知")}</span>
          <input id="modal-reply-notification-checkbox" class="setting-checkbox" type="checkbox" ${modal.replyNotificationEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        <label class="setting-row" for="modal-reply-sound-checkbox">
          <span class="setting-label">${tHtml("AI 回复时播放提示音")}</span>
          <input id="modal-reply-sound-checkbox" class="setting-checkbox" type="checkbox" ${modal.replySoundEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        <div class="notify-sound-panel">
          <div class="notify-sound-row">
            <span class="notify-sound-label">${tHtml("提示音音量")}</span>
            <div class="notify-sound-controls">
              <input id="modal-reply-sound-volume" class="notify-volume-slider" type="range" min="10" max="100" step="5" value="${escapeHtml(String(modal.replySoundVolume))}" ${saving ? "disabled" : ""} />
              <span id="modal-reply-sound-volume-pct" class="notify-volume-pct">${escapeHtml(String(modal.replySoundVolume))}%</span>
              <button id="modal-preview-sound-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("试听")}</button>
            </div>
          </div>
          <div class="notify-sound-row">
            <span class="notify-sound-label">${tHtml("内置音效")}</span>
            <div class="notify-sound-presets">
              ${(() => {
                const currentPreset = modal.replySoundPreset;
                const hasCustomSound = Boolean(modal.replySoundCustomDataUrl);
                return REPLY_SOUND_PRESETS.map((preset) => {
                  const active = !hasCustomSound && currentPreset === preset.id;
                  return `<button class="notify-preset-btn${active ? " active" : ""}" type="button" data-reply-sound-preset="${preset.id}" ${saving ? "disabled" : ""}>${tHtml(preset.label)}</button>`;
                }).join("");
              })()}
            </div>
          </div>
          <div class="notify-sound-row">
            <span class="notify-sound-label">${tHtml("通知音效")}</span>
            ${(() => {
              const soundTitle = modal.replySoundCustomDataUrl
                ? modal.replySoundCustomName || t("自定义通知音")
                : `${t("内置")} · ${t(resolveReplySoundPreset(modal.replySoundPreset).label)}`;
              return `<span class="notify-sound-name" title="${escapeHtml(soundTitle)}">${escapeHtml(soundTitle)}</span>`;
            })()}
            <div class="notify-sound-actions">
              <input id="modal-reply-sound-file" type="file" accept="audio/*,.mp3,.wav,.ogg,.m4a,.aac,.flac,.webm" hidden />
              <button id="modal-pick-sound-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("选择音频")}</button>
              ${modal.replySoundCustomDataUrl ? `<button id="modal-clear-sound-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("恢复默认")}</button>` : ""}
            </div>
          </div>
          <div class="modal-hint">${tHtml("内置 4 套通知音效，也可上传 MP3 / WAV / M4A / OGG 自定义音频（2MB 以内）。")}</div>
        </div>
        <label class="setting-row" for="modal-notify-background-only-checkbox">
          <span class="setting-label">${tHtml("仅窗口后台或非当前会话时提醒")}</span>
          <input id="modal-notify-background-only-checkbox" class="setting-checkbox" type="checkbox" ${modal.notifyOnlyWhenBackground ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        <div class="modal-hint">${tHtml("覆盖协议直聊与群聊 AI 回复，可随时关闭通知或声音；网页模式不触发。")}</div>
      </div>
    `;

    const integrationsTabHtml = !isMobile
      ? `
      <div class="setting-field bridge-settings-card">
        <div class="setting-field-head">
          <span class="modal-desc">${tHtml("Chrome 浏览器伴侣（多账号操控 Chrome）")}</span>
          ${(() => {
            const st = modal.bridgeStatus;
            const badgeCls = st?.running
              ? "ok"
              : st?.lastError
              ? "err"
              : "";
            const badgeTxt = st?.running
              ? t("监听中 · {0} 个扩展已连接", st.connectedClients)
              : st?.lastError
              ? t("启动失败")
              : t("未启用");
            return `<span class="shortcut-status-pill ${badgeCls}" title="${escapeHtml(st?.lastError ?? "")}">${escapeHtml(badgeTxt)}</span>`;
          })()}
        </div>
        <label class="setting-row" for="modal-bridge-enabled-checkbox">
          <span class="setting-label">${tHtml("启用桌面端本地桥接服务（仅限 127.0.0.1 扩展连接）")}</span>
          <input id="modal-bridge-enabled-checkbox" class="setting-checkbox" type="checkbox" ${modal.bridgeEnabled ? "checked" : ""} ${saving || modal.bridgeSaving ? "disabled" : ""} />
        </label>
        <div class="bridge-grid">
          <div>
            <label class="bridge-sub-label" for="modal-bridge-port-input">${tHtml("本地端口（1024–65535）")}</label>
            <input id="modal-bridge-port-input" class="modal-input" type="number" min="1024" max="65535" value="${escapeHtml(String(modal.bridgePort))}" ${saving || modal.bridgeSaving ? "disabled" : ""} />
          </div>
          <div>
            <label class="bridge-sub-label" for="modal-bridge-steps-input">${tHtml("自动执行最大步数（1–30）")}</label>
            <input id="modal-bridge-steps-input" class="modal-input" type="number" min="1" max="30" value="${escapeHtml(String(modal.bridgeMaxSteps))}" ${saving || modal.bridgeSaving ? "disabled" : ""} />
          </div>
        </div>
        <label class="setting-row" for="modal-bridge-approval-checkbox">
          <span class="setting-label">${tHtml("高危操作（密码框/付款/删除/提交）前人工确认")}</span>
          <input id="modal-bridge-approval-checkbox" class="setting-checkbox" type="checkbox" ${modal.bridgeRequireApproval ? "checked" : ""} ${saving || modal.bridgeSaving ? "disabled" : ""} />
        </label>
        <div>
          <span class="bridge-sub-label">${tHtml("配对密钥")}</span>
          <div class="bridge-token-row">
            <input id="modal-bridge-token-input" class="modal-input" type="text" readonly value="${escapeHtml(state.settings.browserBridge?.token ?? "")}" placeholder="${tHtml("点击「应用并启用」自动生成")}" />
            <button id="modal-bridge-copy-token-btn" class="btn mini-test-btn" type="button" ${!(state.settings.browserBridge?.token ?? "").trim() ? "disabled" : ""}>${tHtml("复制密钥")}</button>
            <button id="modal-bridge-regen-token-btn" class="btn mini-test-btn" type="button" ${saving || modal.bridgeSaving ? "disabled" : ""}>${tHtml("重置密钥")}</button>
          </div>
        </div>
        <div class="bridge-actions-row">
          <button id="modal-bridge-apply-btn" class="btn mini-test-btn primary" type="button" ${saving || modal.bridgeSaving ? "disabled" : ""}>${modal.bridgeSaving ? t("处理中...") : modal.bridgeEnabled ? t("应用并启用") : t("保存配置")}</button>
          <button id="modal-bridge-open-ext-btn" class="btn mini-test-btn" type="button" ${saving || modal.bridgeSaving ? "disabled" : ""}>${tHtml("一键准备扩展目录")}</button>
          <button id="modal-bridge-copy-chrome-url-btn" class="btn mini-test-btn" type="button">${tHtml("复制 chrome://extensions")}</button>
        </div>
        ${modal.bridgeStatus?.lastError ? `<div class="modal-hint error-hint">${escapeHtml(tBackend(modal.bridgeStatus.lastError))}</div>` : ""}
        ${modal.bridgeMessage ? `<div class="modal-hint ok-hint">${escapeHtml(modal.bridgeMessage)}</div>` : ""}
        <div class="modal-hint">${tHtml(
          "安装步骤：① 点「一键准备扩展目录」（自动定位并选中 {0} 文件夹）；② 点「复制 chrome://extensions」在 Chrome / Edge 打开并开启右上角「开发者模式」；③ 直接把选中的 {0} 文件夹拖进扩展页面（或点「加载未打包的扩展程序」选中该文件夹），再把上方端口与配对密钥填入扩展。",
          "<code>browser-extension</code>"
        )}</div>
      </div>
      ${renderImChannelsSettingsCard(modal, state)}
      ${(() => {
        const extCtx = buildDesktopExtensionContext(state);
        return getDesktopExtensions()
          .map((ext) => ext.renderSettingsSection?.(extCtx) ?? "")
          .join("");
      })()}
      `
      : "";

    const networkTabHtml = `
      ${supportsProxy ? `
      <div class="setting-field">
        <div class="setting-field-head">
          <span class="modal-desc">${tHtml("多账号独立代理池（路由器模式）")}</span>
          <button id="settings-open-proxy-pool-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("管理代理池 ({0})", (state.proxyPools ?? []).length)}</button>
        </div>
        <div class="modal-hint">${tHtml("也可在账号列表顶部工具栏直接点击「代理池」，支持 HTTP / SOCKS5（含账密）与故障自动切换。")}</div>
      </div>
      ` : ""}
      ${!isMobile ? `
      <div class="setting-field">
        <label class="setting-row" for="modal-proto-capture-checkbox">
          <span class="setting-label">${tHtml("协议接口抓包诊断（调试授权弹窗与上传）")}</span>
          <input id="modal-proto-capture-checkbox" class="setting-checkbox" type="checkbox" ${state.protocolCaptureEnabled ? "checked" : ""} ${saving ? "disabled" : ""} />
        </label>
        <div class="setting-field-head">
          <span class="modal-hint">${tHtml("开启后在右侧账号页面触发一次「允许/拒绝」或图片上传，再点击导出（自动脱敏 Cookie 与密钥）。")}</span>
          <button id="modal-export-proto-capture-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("导出抓包")}</button>
        </div>
      </div>
      ` : ""}
    `;

    const appearanceTabHtml = `
      <div class="appearance-section">
        <div class="appearance-row-head">
          <div>
            <div class="appearance-title">${tHtml("主题模式")}</div>
            <div class="appearance-sub">${tHtml("全局浅色 / 深色毛玻璃画布")}</div>
          </div>
          <div class="appearance-seg" role="group">
            ${(["light", "dark", "system"] as const)
              .map(
                (m) =>
                  `<button class="appearance-seg-btn ${themeMode === m ? "active" : ""}" data-appearance-theme="${m}" type="button">${m === "light" ? tHtml("白天") : m === "dark" ? tHtml("夜晚") : tHtml("跟随系统")}</button>`
              )
              .join("")}
          </div>
        </div>
      </div>
      <div class="appearance-section">
        <div>
          <div class="appearance-title">${tHtml("强调色")}</div>
          <div class="appearance-sub">${tHtml("仅作用于按钮、气泡与选中状态，不改变背景画布")}</div>
        </div>
        <div class="appearance-swatches">
          ${ACCENT_PRESETS.map(
            (p) =>
              `<button class="appearance-swatch ${appearanceConfig.accent.toLowerCase() === p.color.toLowerCase() ? "active" : ""}" style="background:${p.color};" title="${escapeHtml(t(p.label))}" data-appearance-accent="${p.color}" type="button">${appearanceConfig.accent.toLowerCase() === p.color.toLowerCase() ? "✓" : ""}</button>`
          ).join("")}
          <label class="appearance-custom-color-label" title="${tHtml("自定义强调色")}">
            <input id="appearance-custom-accent" class="appearance-custom-color-input" type="color" value="${escapeHtml(appearanceConfig.accent)}" />
          </label>
        </div>
      </div>
      <div class="appearance-section">
        <div class="appearance-row-head">
          <div class="appearance-title">${tHtml("界面密度")}</div>
          <div class="appearance-seg" role="group">
            <button class="appearance-seg-btn ${appearanceConfig.density === "comfortable" ? "active" : ""}" data-appearance-density="comfortable" type="button">${tHtml("舒适")}</button>
            <button class="appearance-seg-btn ${appearanceConfig.density === "compact" ? "active" : ""}" data-appearance-density="compact" type="button">${tHtml("紧凑")}</button>
          </div>
        </div>
        <div class="notify-sound-row">
          <span class="notify-sound-label">${tHtml("界面缩放")}</span>
          <div class="notify-sound-controls">
            <input id="modal-ui-zoom-slider" class="notify-volume-slider" type="range" min="${UI_ZOOM_MIN}" max="${UI_ZOOM_MAX}" step="${UI_ZOOM_STEP}" value="${escapeHtml(String(modal.uiZoomPercent))}" ${saving ? "disabled" : ""} />
            <span id="modal-ui-zoom-pct" class="notify-volume-pct">${escapeHtml(String(modal.uiZoomPercent))}%</span>
            <button id="modal-ui-zoom-reset-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("重置")}</button>
          </div>
        </div>
        <div class="notify-sound-row">
          <span class="notify-sound-label">${tHtml("常用档位")}</span>
          <div class="notify-sound-presets">
            ${(() => {
              const currentZoom = modal.uiZoomPercent;
              return UI_ZOOM_PRESETS.map((pct) => {
                const active = currentZoom === pct;
                return `<button class="notify-preset-btn${active ? " active" : ""}" type="button" data-ui-zoom-preset="${pct}" ${saving ? "disabled" : ""}>${pct}%</button>`;
              }).join("");
            })()}
          </div>
        </div>
        <div class="notify-sound-row">
          <span class="notify-sound-label">${tHtml("毛玻璃模糊强度")}</span>
          <div class="notify-sound-controls">
            <input id="appearance-blur-slider" class="notify-volume-slider" type="range" min="0" max="60" step="2" value="${appearanceConfig.glassBlurPx}" />
            <span id="appearance-blur-val" class="notify-volume-pct">${appearanceConfig.glassBlurPx}px</span>
          </div>
        </div>
      </div>
      <div class="appearance-section">
        <label class="setting-row" style="padding:0;" for="appearance-reduce-motion">
          <div>
            <div class="appearance-title">${tHtml("减少动态效果")}</div>
            <div class="appearance-sub">${tHtml("关闭滑动与淡入过渡动画")}</div>
          </div>
          <input id="appearance-reduce-motion" class="setting-checkbox" type="checkbox" ${appearanceConfig.reduceMotion ? "checked" : ""} />
        </label>
        <label class="setting-row" style="padding:4px 0 0;" for="appearance-perf-mode">
          <div>
            <div class="appearance-title">${tHtml("性能模式")}</div>
            <div class="appearance-sub">${tHtml("多开会话窗口时关闭毛玻璃与环境光晕以节省 GPU")}</div>
          </div>
          <input id="appearance-perf-mode" class="setting-checkbox" type="checkbox" ${appearanceConfig.performanceMode ? "checked" : ""} />
        </label>
      </div>
      <div class="modal-hint">${tHtml("本页外观与毛玻璃选项即时生效并自动保存在本地；其余分页设置请点击右下角「保存」。")}</div>
    `;

    const tabBodyHtml =
      activeTab === "appearance"
        ? appearanceTabHtml
        : activeTab === "automation"
        ? automationTabHtml
        : activeTab === "notifications"
        ? notificationsTabHtml
        : activeTab === "integrations" && !isMobile
        ? integrationsTabHtml
        : activeTab === "network" && (supportsProxy || !isMobile)
        ? networkTabHtml
        : generalTabHtml;

    const activeTabObj = settingsTabs.find((tb) => tb.id === activeTab) ?? settingsTabs[0];

    if (!isMobile) {
      return `
        <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
          <div class="modal-card settings-modal-card is-two-col">
            <div class="settings-shell">
              <aside class="settings-nav-col" role="tablist" aria-label="${tHtml("设置分类")}">
                <div class="settings-nav-title">${tHtml("设置")}</div>
                ${settingsTabs
                  .map(
                    (tb) => `
                      <button class="settings-nav-item${activeTab === tb.id ? " active" : ""}" type="button" role="tab" aria-selected="${activeTab === tb.id ? "true" : "false"}" data-settings-tab="${tb.id}" ${saving ? "disabled" : ""}>
                        <span class="settings-nav-dot" aria-hidden="true"></span>
                        <span>${escapeHtml(tb.label)}</span>
                      </button>
                    `
                  )
                  .join("")}
                <div class="settings-nav-footer">
                  <button id="settings-community-btn" class="settings-nav-link" type="button" title="${tHtml("QQ 群 1134249277 · 微信群 · Telegram 群")}">
                    <span class="settings-nav-link-icon">${ICON_COMMUNITY}</span>
                    <span>${tHtml("AI 交流群")}</span>
                  </button>
                  <button id="settings-sponsor-btn" class="settings-nav-link" type="button" title="${tHtml("微信支付 · 支付宝 · 币安支付")}">
                    <span class="settings-nav-link-icon">${ICON_SPONSOR}</span>
                    <span>${tHtml("Token 赞助")}</span>
                  </button>
                  <button id="settings-update-btn" class="settings-nav-link" type="button">
                    <span class="settings-nav-link-icon">${ICON_UPDATE}</span>
                    <span>${tHtml("检查更新")}</span>
                    ${updateState.result?.hasUpdate ? `<span class="settings-nav-badge">v${escapeHtml(updateState.result.latestVersion)}</span>` : ""}
                  </button>
                </div>
              </aside>
              <div class="settings-content-col">
                <div class="settings-content-head">${escapeHtml(activeTabObj.label)}</div>
                <div class="settings-tab-body" role="tabpanel">
                  ${tabBodyHtml}
                </div>
                ${modal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(modal.error))}</div>` : ""}
                <div class="settings-content-footer">
                  <span class="modal-hint">${tHtml("外观与主题即时生效；其余选项点「保存」应用")}</span>
                  <div style="display:flex;gap:8px;flex-shrink:0;">
                    <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("关闭")}</button>
                    <button id="modal-confirm-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : t("保存")}</button>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      `;
    }

    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card settings-modal-card">
          <div class="modal-title">${t("应用设置")}</div>
          <div class="settings-tabs" role="tablist">
            ${settingsTabs
              .map(
                (tb) =>
                  `<button class="settings-tab-btn${activeTab === tb.id ? " active" : ""}" type="button" role="tab" aria-selected="${activeTab === tb.id ? "true" : "false"}" data-settings-tab="${tb.id}" ${saving ? "disabled" : ""}>${escapeHtml(tb.label)}</button>`
              )
              .join("")}
          </div>
          <div class="settings-tab-body" role="tabpanel">
            ${tabBodyHtml}
          </div>
          ${modal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(modal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : t("保存")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "add" || modal.kind === "rename") {
    const creating = modal.kind === "add";
    const saving = Boolean(modal.saving);
    const proxyTesting = Boolean(modal.proxyTesting);
    const supportsProxy = supportsAccountProxy(platform);
    const targetProviderId = modal.kind === "add" ? modal.providerId : null;
    const targetProvider = targetProviderId
      ? (state.providers.find((p) => p.id === targetProviderId) ?? provider)
      : provider;
    const title = creating
      ? t("新增 {0} 账号", escapeHtml(localizeProviderShortName(targetProvider)))
      : t("账号设置");
    const aliasPlaceholder = creating
      ? t("备注名称（留空则自动获取登录邮箱）")
      : t("备注名称（留空保留原备注）");
    const testRes = modal.proxyTestResult;
    const proxyRotating = Boolean(modal.proxyRotating);
    const renameAcc = modal.kind === "rename" ? modal.account : null;
    const currentAcc = renameAcc
      ? (state.accounts.find(
          (a) => a.providerId === renameAcc.providerId && a.uuid === renameAcc.uuid
        ) ?? renameAcc)
      : null;
    const cookieInfo = currentAcc ? formatCookieExpiry(currentAcc) : null;
    const accountModal = modal;
    const pools = state.proxyPools ?? [];
    const selectedPool = accountModal.proxyPoolIdDraft
      ? pools.find((pl) => pl.id === accountModal.proxyPoolIdDraft) ?? null
      : null;
    const hasSessionTemplate = selectedPool
      ? selectedPool.proxies.some((p) => /\{session\}|%7bsession%7d/i.test(p))
      : /\{session\}|%7bsession%7d/i.test(modal.proxyDraft);
    const poolNodeOptions = selectedPool
      ? [
          ...(selectedPool.subscriptionNodes ?? [])
            .filter((n) => n.enabled)
            .map((n) => ({
              id: n.id,
              label: `[${n.protocol.toUpperCase()}] ${n.name}`,
            })),
          ...selectedPool.proxies.map((p) => ({
            id: `manual:${p}`,
            label: t("[手动] {0}", p),
          })),
        ]
      : [];
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card">
          <div class="modal-title">${title}</div>
          <input id="modal-alias-input" class="modal-input" maxlength="60" placeholder="${aliasPlaceholder}" aria-label="${tHtml("备注名称")}" value="${escapeHtml(modal.draft)}" ${saving ? "disabled" : ""} />
          ${supportsProxy ? `
            ${pools.length > 0 ? `
              <label class="modal-desc" for="modal-proxy-pool-select">${tHtml("代理方式（绑定代理池或使用独立代理）")}</label>
              <select id="modal-proxy-pool-select" class="modal-input modal-select" ${saving || proxyTesting ? "disabled" : ""}>
                <option value="" ${!selectedPool ? "selected" : ""}>${tHtml("不使用代理池（独立代理 / 系统直连）")}</option>
                ${pools
                  .map(
                    (pl) =>
                      `<option value="${escapeHtml(pl.id)}" ${accountModal.proxyPoolIdDraft === pl.id ? "selected" : ""}>${tHtml(pl.dynamicRotating ? "代理池 · {0} [动态]" : "代理池 · {0}", escapeHtml(pl.name))}</option>`
                  )
                  .join("")}
              </select>
            ` : ""}
            ${
              selectedPool
                ? `
                  <label class="modal-desc" for="modal-proxy-pool-node-select">${tHtml("池内指定节点（可选，默认按账号自动分散）")}</label>
                  <div class="proxy-input-row">
                    <select id="modal-proxy-pool-node-select" class="modal-input modal-select" ${saving || proxyTesting ? "disabled" : ""}>
                      <option value="" ${!accountModal.proxyPoolNodeIdDraft ? "selected" : ""}>${tHtml("自动分配（故障自动切换）")}</option>
                      ${poolNodeOptions
                        .map(
                          (opt) =>
                            `<option value="${escapeHtml(opt.id)}" ${accountModal.proxyPoolNodeIdDraft === opt.id ? "selected" : ""}>${escapeHtml(opt.label)}</option>`
                        )
                        .join("")}
                    </select>
                    ${!creating && hasSessionTemplate ? `<button id="proxy-rotate-session-btn" class="btn mini-test-btn" type="button" ${saving || proxyTesting || proxyRotating ? "disabled" : ""}>${proxyRotating ? t("切换中...") : t("换 IP")}</button>` : ""}
                    <button id="proxy-test-btn" class="btn mini-test-btn" type="button" ${saving || proxyTesting || proxyRotating ? "disabled" : ""}>${proxyTesting ? t("探测中...") : t("测速查IP")}</button>
                  </div>
                `
                : `
                  <label class="modal-desc" for="modal-proxy-input">${tHtml("独立代理（HTTP / HTTPS / SOCKS5，留空使用系统网络）")}</label>
                  <div class="proxy-input-row">
                    <input id="modal-proxy-input" class="modal-input" maxlength="512" placeholder="${tHtml("http:// / https:// / socks5://user:pass@ip:port")}" value="${escapeHtml(modal.proxyDraft)}" autocomplete="off" spellcheck="false" ${saving ? "disabled" : ""} />
                    ${!creating && hasSessionTemplate ? `<button id="proxy-rotate-session-btn" class="btn mini-test-btn" type="button" ${saving || proxyTesting || proxyRotating ? "disabled" : ""}>${proxyRotating ? t("切换中...") : t("换 IP")}</button>` : ""}
                    <button id="proxy-test-btn" class="btn mini-test-btn" type="button" ${saving || proxyTesting || proxyRotating ? "disabled" : ""}>${proxyTesting ? t("探测中...") : t("测速查IP")}</button>
                  </div>
                  ${
                    !isMobilePlatform(state.platform)
                      ? `
                        <label class="modal-check-row">
                          <input id="modal-proxy-via-relay-toggle" class="setting-checkbox" type="checkbox" ${modal.proxyViaRelayDraft ? "checked" : ""} ${saving || proxyTesting ? "disabled" : ""} />
                          <span>${tHtml("经全局前置线路中转（二级链式代理：前置线路 → 落地 IP）")}</span>
                        </label>
                        ${
                          modal.proxyViaRelayDraft
                            ? `<div class="modal-hint">${
                                state.settings.relayProxy?.enabled
                                  ? tHtml("当前已启用前置线路；开启后本机无需运行 Clash / 小火箭即可完成「前置线路 → 落地 IP」双层链式访问。")
                                  : tHtml("尚未在「代理池」中启用全局前置线路；请先在右上角「代理池」设置并开启前置中转。")
                              }</div>`
                            : ""
                        }
                      `
                      : ""
                  }
                `
            }
            ${testRes ? `<div id="proxy-test-result" class="proxy-test-box ${testRes.ok ? "ok" : "err"}">${escapeHtml(testRes.message)}</div>` : ""}
            <div class="modal-hint">${
              selectedPool
                ? tHtml("固定节点后该账号优先走所选节点；若全部池节点挂掉则拦截直连。点击「测速查IP」可实时验证命中节点与出口 IP。")
                : tHtml(
                    "仅作用于内嵌页面与协议直连（外部浏览器与更新检查不走此代理）；支持 Resin 粘性模板 {0}、{1}、{2}。",
                    "<code>{account}</code>",
                    "<code>{provider}</code>",
                    "<code>{short_uuid}</code>"
                  )
            }</div>
          ` : ""}
          <label class="modal-desc" for="modal-timezone-input">${tHtml("自定义时区（留空跟随系统）")}</label>
          <input id="modal-timezone-input" class="modal-input" maxlength="64" placeholder="${tHtml("IANA 时区（例如 America/New_York、Asia/Tokyo）")}" value="${escapeHtml(modal.timezoneDraft)}" autocomplete="off" spellcheck="false" ${saving ? "disabled" : ""} />
          <div class="preset-chips">
            ${TIMEZONE_PRESETS.map(
              (p) =>
                `<button class="preset-chip" data-timezone-preset="${escapeHtml(p.value)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(t(p.label))}</button>`
            ).join("")}
          </div>
          <div class="modal-hint">${platform === "windows" ? t("通过 WebView2 原生接口按账号独立生效，留空则使用系统时区。") : t("文档加载前注入该账号独立页面，支持夏令时，留空则使用系统时区。")}</div>
          ${!creating && (currentAcc?.providerId === "hark" || currentAcc?.providerId === "muse" || (currentAcc?.providerId === "dot" && !isMobilePlatform(platform))) ? `
            <label class="modal-check-row">
              <input id="modal-lightweight-toggle" class="setting-checkbox" type="checkbox" ${modal.lightweightChat ? "checked" : ""} ${saving ? "disabled" : ""} />
              <span>${tHtml("原生轻量单聊模式（直接用协议卡片对话并释放右侧 WebView 内存；遇到授权确认或复杂网页操作时可随时切回网页端）")}</span>
            </label>
          ` : ""}
          ${cookieInfo ? `<div class="cookie-detail-box ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.tooltip)}"><span class="cookie-expiry-dot"></span><span>${escapeHtml(cookieInfo.detailText)}</span></div>` : ""}
          <div class="cookie-import-section">
            <label class="modal-desc" for="modal-cookie-import-input">${creating ? t("导入 Cookie（可选，支持从 Chrome 等浏览器登录后粘贴）") : t("导入 Cookie（支持从 Chrome 等浏览器登录后粘贴）")}</label>
            <textarea id="modal-cookie-import-input" class="modal-textarea compact-cookie-textarea" rows="3" placeholder="${tHtml("粘贴 Cookie 请求头（a=1; b=2）、Netscape cookies.txt 或浏览器导出的 JSON 数组...")}" ${saving ? "disabled" : ""}>${escapeHtml(modal.cookieDraft ?? "")}</textarea>
            ${creating ? `
              <div class="modal-hint">${tHtml("留空则创建后手动登录；粘贴 Cookie 后点击「创建并打开」将直接导入并登录。")}</div>
            ` : `
              <div class="cookie-import-actions">
                <span class="modal-hint">${tHtml("适用于 Google OAuth 无法在内置窗口直接登录的场景；导入后自动刷新当前账号。")}</span>
                <button id="modal-import-cookie-btn" class="btn mini-test-btn" type="button" ${saving || modal.cookieImporting ? "disabled" : ""}>${modal.cookieImporting ? t("导入中...") : t("导入 Cookie")}</button>
              </div>
            `}
          </div>
          ${modal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(modal.error))}</div>` : ""}
          <div class="modal-footer">
            ${!creating && currentAcc ? `<div class="modal-footer-left"><button id="modal-clear-data-btn" class="btn danger-outline" type="button" ${saving ? "disabled" : ""}>${modal.confirmClear ? t("确认清空？") : t("清空登录缓存")}</button><button class="btn danger-outline" data-provider-id="${escapeHtml(currentAcc.providerId)}" data-remove-uuid="${escapeHtml(currentAcc.uuid)}" type="button" ${saving ? "disabled" : ""}>${tHtml("移除账号")}</button></div>` : ""}
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? (creating ? t("创建中...") : t("保存中...")) : (creating ? t("创建并打开") : t("保存"))}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "group") {
    const gModal = modal;
    const editing = Boolean(gModal.group);
    const saving = Boolean(gModal.saving);
    const extAgents = state.externalAgents ?? [];
    const eligibleCount =
      state.accounts.filter((a) => isAccountGroupEligible(state, a)).length + extAgents.length;
    const ineligibleCount = state.accounts.length + extAgents.length - eligibleCount;

    const providerGroupsHtml = state.providers
      .filter((p) => p.enabled)
      .map((p) => {
        const accs = state.accounts.filter((a) => {
          if (a.providerId !== p.id) return false;
          if (isAccountGroupEligible(state, a)) return true;
          return Boolean(
            editing &&
              a.authState !== "logged_out" &&
              gModal.selectedMembers.some((m) => m.providerId === a.providerId && m.uuid === a.uuid)
          );
        });
        if (accs.length === 0) return "";
        return `
          <div class="group-picker-section">
            <div class="group-picker-provider">${renderProviderLogo(p, "group-picker-plogo")}<span>${escapeHtml(localizeProviderShortName(p))}</span></div>
            <div class="group-member-list">
              ${accs
                .map((acc) => {
                  const checked = gModal.selectedMembers.some(
                    (m) => m.providerId === acc.providerId && m.uuid === acc.uuid
                  );
                  const cookieHint = formatCookieExpiry(acc);
                  const cueRoles = acc.providerId === "cue" ? (acc.cueAgents ?? []) : [];
                  const subRolesHtml =
                    cueRoles.length > 0
                      ? `<div class="cue-subroles-box">
                          <div class="cue-subroles-tip">${tHtml("可选 Cue 角色作为独立成员入群：")}</div>
                          <div class="cue-subroles-grid">
                            ${cueRoles
                              .map((ag) => {
                                const compUuid = `${acc.uuid}#${ag.agentUid}`;
                                const subChecked = gModal.selectedMembers.some(
                                  (m) => m.providerId === "cue" && m.uuid === compUuid
                                );
                                return `
                                  <button
                                    class="cue-subrole-chip ${subChecked ? "selected" : ""}"
                                    data-toggle-group-member="1"
                                    data-member-provider="cue"
                                    data-member-uuid="${escapeHtml(compUuid)}"
                                    title="${escapeHtml(ag.rolePrompt || ag.description || ag.name)}"
                                    type="button"
                                    ${saving ? "disabled" : ""}
                                  >
                                    <span class="cue-subrole-check">${subChecked ? "✓" : "+"}</span>
                                    <span>${escapeHtml(ag.name)}</span>
                                  </button>
                                `;
                              })
                              .join("")}
                          </div>
                        </div>`
                      : "";
                  return `
                    <div class="group-member-wrap">
                      <button
                        class="group-member-option ${checked ? "selected" : ""}"
                        data-toggle-group-member="1"
                        data-member-provider="${escapeHtml(acc.providerId)}"
                        data-member-uuid="${escapeHtml(acc.uuid)}"
                        type="button"
                        ${saving ? "disabled" : ""}
                      >
                        <span class="group-check-box">${checked ? "✓" : ""}</span>
                        ${renderMemberAvatarNode(state, acc, acc.alias, "mini")}
                        <span class="group-option-meta">
                          <span class="group-option-name">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
                          ${cookieHint ? `<span class="group-option-sub">${escapeHtml(cookieHint.shortText)}</span>` : ""}
                        </span>
                      </button>
                      ${subRolesHtml}
                    </div>
                  `;
                })
                .join("")}
            </div>
          </div>
        `;
      })
      .filter(Boolean)
      .join("");

    const extKindGroups: Array<{ kind: ExternalAgentKind; title: string; pid: "api" | "cli" }> = [
      { kind: "openai_api", title: "OpenAI API", pid: "api" },
      { kind: "local_cli", title: t("本地 CLI"), pid: "cli" },
    ];
    const externalGroupHtml = extKindGroups
      .map(({ kind, title, pid }) => {
        const list = extAgents.filter((e) => e.kind === kind);
        if (list.length === 0) return "";
        return `
          <div class="group-picker-section">
            <div class="group-picker-provider"><span>${escapeHtml(title)}</span><span class="group-provider-tag">${tHtml("直连")}</span></div>
            <div class="group-member-list">
              ${list
                .map((ext) => {
                  const checked = gModal.selectedMembers.some(
                    (m) => m.providerId === pid && m.uuid === ext.id
                  );
                  const sub =
                    ext.kind === "openai_api"
                      ? ext.model
                      : ext.command;
                  return `
                    <button
                      class="group-member-option ${checked ? "selected" : ""}"
                      data-toggle-group-member="1"
                      data-member-provider="${pid}"
                      data-member-uuid="${escapeHtml(ext.id)}"
                      type="button"
                      ${saving ? "disabled" : ""}
                    >
                      <span class="group-check-box">${checked ? "✓" : ""}</span>
                      ${renderMemberAvatarNode(state, undefined, ext.name, "mini", ext.kind)}
                      <span class="group-option-meta">
                        <span class="group-option-name">${escapeHtml(ext.name)}</span>
                        <span class="group-option-sub">${escapeHtml(sub)}</span>
                      </span>
                    </button>
                  `;
                })
                .join("")}
            </div>
          </div>
        `;
      })
      .filter(Boolean)
      .join("");

    const pickerContent = `${providerGroupsHtml}${externalGroupHtml}`;
    const hintText = formatGroupPickerHint(
      eligibleCount,
      ineligibleCount,
      gModal.selectedMembers.length,
      Boolean(pickerContent)
    );

    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card group-modal-card">
          <div class="modal-title">${editing ? t("编辑「{0}」", escapeHtml(gModal.group!.name)) : t("创建群聊")}</div>
          <input id="modal-group-name-input" class="modal-input" maxlength="32" placeholder="${tHtml("群聊名称（如：产品头脑风暴）")}" aria-label="${tHtml("群聊名称")}" value="${escapeHtml(gModal.nameDraft)}" ${saving ? "disabled" : ""} />
          <div class="group-picker-head-row">
            <div class="modal-desc">${tHtml("选择参与群聊的网页账号或 API / CLI 成员")}</div>
            <button id="open-external-agents-from-group-btn" class="mini-btn primary-text" type="button" ${saving ? "disabled" : ""}>${tHtml("+ 管理 API/CLI")}</button>
          </div>
          <div class="group-member-picker">
            ${pickerContent || `<div class="group-picker-empty">${tHtml("当前没有可用成员，可登录网页或点击右上角添加 API / CLI")}</div>`}
          </div>
          <div id="modal-group-hint" class="modal-hint">${escapeHtml(hintText)}</div>
          ${gModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(gModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving || gModal.selectedMembers.length === 0 ? "disabled" : ""}>${saving ? (editing ? t("保存中...") : t("创建中...")) : (editing ? t("保存") : t("创建群聊"))}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "group-knowledge") {
    const kModal = modal;
    const saving = Boolean(kModal.saving);
    const enabledCount = kModal.skillsDraft.filter((s) => s.enabled).length;
    const latestGroup = state.groupChats.find((g) => g.id === kModal.group.id) ?? kModal.group;

    let tabBody = "";
    if (kModal.tab === "context") {
      tabBody = `
        <div class="modal-desc">${tHtml("所有被 @ 唤醒的成员在首次进入或配置变更后自动增量同步此上下文，API / CLI 成员每轮自动携带。")}</div>
        <textarea
          id="modal-group-context-input"
          class="modal-textarea"
          rows="8"
          maxlength="8000"
          placeholder="${tHtml("例如：项目采用 Tauri + Rust + TypeScript；核心约束是低内存；当前正在排查…")}"
          ${saving ? "disabled" : ""}
        >${escapeHtml(kModal.contextDraft)}</textarea>
        <div class="modal-hint"><span id="modal-group-context-count">${kModal.contextDraft.length}</span>${tHtml("/8000 字符 · 也可点消息「沉淀上下文」或顶部「沉淀本轮结论」")}</div>
      `;
    } else if (kModal.tab === "skills") {
      const presetsHtml = GROUP_SKILL_PRESETS.map((p, idx) => {
        const added = kModal.skillsDraft.some((s) => s.name === p.name);
        return `<button class="skill-preset-chip" data-add-skill-preset="${idx}" type="button" title="${escapeHtml(t(p.description))}" ${saving || added ? "disabled" : ""}>${added ? "✓" : "+"} ${escapeHtml(t(p.name))}</button>`;
      }).join("");

      const skillsHtml =
        kModal.skillsDraft.length === 0
          ? `<div class="group-picker-empty">${tHtml("暂未添加共享技能，可点击上方预设或下方自定义添加。")}</div>`
          : kModal.skillsDraft
              .map(
                (s) => `
              <div class="skill-card ${s.enabled ? "" : "disabled"}">
                <div class="skill-card-head">
                  <label class="skill-toggle-label">
                    <input type="checkbox" data-toggle-skill-id="${escapeHtml(s.id)}" ${s.enabled ? "checked" : ""} ${saving ? "disabled" : ""} />
                    <span class="skill-card-name">${escapeHtml(s.name)}</span>
                  </label>
                  <div class="skill-card-ops">
                    <button class="mini-btn" data-edit-skill-id="${escapeHtml(s.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("编辑")}</button>
                    <button class="mini-btn danger-text" data-delete-skill-id="${escapeHtml(s.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                  </div>
                </div>
                <div class="skill-card-desc">${escapeHtml(s.description || s.content)}</div>
              </div>
            `
              )
              .join("");

      tabBody = `
        <div class="skill-presets-row">
          <span class="skill-presets-label">${tHtml("预设：")}</span>
          ${presetsHtml}
        </div>
        <div class="skills-list">${skillsHtml}</div>
        <div class="skill-editor-box">
          <div class="skill-editor-title">${kModal.editingSkillId ? t("编辑共享技能") : t("添加自定义技能")}</div>
          <input id="modal-skill-name-input" class="modal-input" maxlength="48" placeholder="${tHtml("技能名称（如：代码审查规范）")}" value="${escapeHtml(kModal.skillNameDraft)}" ${saving ? "disabled" : ""} />
          <input id="modal-skill-desc-input" class="modal-input" maxlength="120" placeholder="${tHtml("简短说明（选填）")}" value="${escapeHtml(kModal.skillDescDraft)}" ${saving ? "disabled" : ""} />
          <textarea id="modal-skill-content-input" class="modal-textarea" rows="3" maxlength="2000" placeholder="${tHtml("输入注入给各 AI 成员的技能指令原文…")}" ${saving ? "disabled" : ""}>${escapeHtml(kModal.skillContentDraft)}</textarea>
          <div class="skill-editor-actions">
            ${kModal.editingSkillId ? `<button id="modal-skill-cancel-edit-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消编辑")}</button>` : ""}
            <button id="modal-skill-save-btn" class="mini-btn primary-text" type="button" ${saving ? "disabled" : ""}>${kModal.editingSkillId ? t("更新技能") : t("+ 添加技能")}</button>
          </div>
        </div>
      `;
    } else if (kModal.tab === "roles") {
      const roleRowsHtml = latestGroup.members
        .map((m) => {
          const meta = resolveMemberMeta(state, m);
          const roleRec = kModal.rolesDraft.find((r) => sameAccountKey(r.member, m));
          const curRole = roleRec?.role ?? "";
          const curCueAgentUid = roleRec?.cueAgentUid ?? "";
          const cueAgentsList =
            !meta.isExternal && meta.acc?.providerId === "cue" ? (meta.acc.cueAgents ?? []) : [];
          const cueRoleSelectHtml =
            cueAgentsList.length > 0
              ? `
                <select
                  class="modal-input modal-select role-cue-agent-select"
                  data-role-cue-agent-provider="${escapeHtml(m.providerId)}"
                  data-role-cue-agent-uuid="${escapeHtml(m.uuid)}"
                  ${saving ? "disabled" : ""}
                >
                  <option value="" ${!curCueAgentUid ? "selected" : ""}>${tHtml("默认 Cue Agent（按群聊会话自动）")}</option>
                  ${cueAgentsList
                    .map(
                      (ag) =>
                        `<option value="${escapeHtml(ag.agentUid)}" ${curCueAgentUid === ag.agentUid ? "selected" : ""}>${tHtml("Cue 角色：{0}", escapeHtml(ag.name))}</option>`
                    )
                    .join("")}
                </select>
              `
              : "";
          const binding = !meta.isExternal
            ? (latestGroup.threadBindings ?? []).find((tb) => sameAccountKey(tb.member, m))
            : undefined;
          let boundShort = "";
          if (binding) {
            try {
              const u = new URL(binding.threadUrl);
              boundShort = `${u.hostname}${u.pathname}`;
            } catch {
              boundShort = binding.threadUrl;
            }
          }
          const bindingHtml = meta.isExternal
            ? `<div class="role-thread-row"><span class="thread-stateless-tag">${tHtml("无状态直连（每轮携带完整上下文）")}</span></div>`
            : binding
              ? `
                <div class="role-thread-row">
                  <span class="thread-bound-pill" title="${escapeHtml(binding.threadUrl)}">${tHtml("已绑定专属会话 · {0}", escapeHtml(boundShort))}</span>
                  <button class="mini-btn" data-reset-thread-provider="${escapeHtml(m.providerId)}" data-reset-thread-uuid="${escapeHtml(m.uuid)}" type="button" ${saving ? "disabled" : ""}>${tHtml("重置会话")}</button>
                </div>
              `
              : `<div class="role-thread-row"><span class="thread-unbound-tag">${tHtml("首次发消息时自动创建专属会话（不污染日常聊天）")}</span></div>`;

          return `
            <div class="role-row">
              <div class="role-member-meta">
                ${renderMemberAvatarNode(state, meta.acc, meta.alias, "mini", meta.ext?.kind)}
                <span class="role-member-name">${escapeHtml(meta.alias)}</span>
                <span class="group-provider-tag">${escapeHtml(meta.providerShort)}</span>
              </div>
              <input
                class="modal-input role-input"
                maxlength="120"
                data-role-provider="${escapeHtml(m.providerId)}"
                data-role-uuid="${escapeHtml(m.uuid)}"
                placeholder="${tHtml("成员分工（如：前端性能优化与交互评审）")}"
                value="${escapeHtml(curRole)}"
                ${saving ? "disabled" : ""}
              />
              ${cueRoleSelectHtml}
              ${bindingHtml}
            </div>
          `;
        })
        .join("");

      tabBody = `
        <div class="modal-desc">${tHtml("配置各成员专属分工指令，并可查看/重置网页成员绑定的群聊独立会话 URL。")}</div>
        <div class="role-list">${roleRowsHtml || `<div class="group-picker-empty">${tHtml("暂无成员")}</div>`}</div>
      `;
    } else {
      const snap = kModal.adaptersSnap;
      const chipsHtml = (snap?.adapters ?? [])
        .map(
          (a) =>
            `<span class="adapter-chip" title="${escapeHtml(a.hostPatterns.join(", "))}">${escapeHtml(a.name)} (${escapeHtml(a.id)})</span>`
        )
        .join("");
      tabBody = `
        <div class="modal-desc">${tHtml("声明式网站适配器（内置 Muse / Hark 规则，可按需热覆盖选择器）与 Fetch/SSE 只读挂钩协同工作。")}</div>
        <div class="adapter-chip-row">${chipsHtml || `<span class="modal-hint">${tHtml("正在读取规则…")}</span>`}</div>
        <div class="modal-hint">${tHtml("覆盖规则文件（保存即热生效，无需重编译）：")}<code>${escapeHtml(snap?.overridePath ?? "site_adapters.json")}</code></div>
        <textarea
          id="modal-adapters-json-input"
          class="modal-textarea code"
          rows="7"
          placeholder='${tHtml("可选：输入 JSON 数组覆盖内置规则，例如 [{\"id\":\"muse\",\"name\":\"Muse\",\"hostPatterns\":[\"muse.ai\"],\"composerSelectors\":[\"textarea\"]}]")}'
          ${saving ? "disabled" : ""}
        >${escapeHtml(kModal.adaptersJsonDraft)}</textarea>
        <div class="skill-editor-actions">
          <button id="modal-adapters-reset-btn" class="mini-btn" type="button" ${saving || !snap?.hasOverrides ? "disabled" : ""}>${tHtml("恢复内置默认")}</button>
        </div>
      `;
    }

    const confirmLabel =
      kModal.tab === "adapters"
        ? saving ? t("保存中...") : t("保存并热生效")
        : saving ? t("保存中...") : t("保存配置");

    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("共享上下文 & 技能 · {0}", escapeHtml(latestGroup.name))}</div>
          <div class="knowledge-tabs">
            <button class="knowledge-tab ${kModal.tab === "context" ? "active" : ""}" data-knowledge-tab="context" type="button" ${saving ? "disabled" : ""}>${tHtml("共享上下文")}</button>
            <button class="knowledge-tab ${kModal.tab === "skills" ? "active" : ""}" data-knowledge-tab="skills" type="button" ${saving ? "disabled" : ""}>${tHtml("共享技能 ({0})", enabledCount)}</button>
            <button class="knowledge-tab ${kModal.tab === "roles" ? "active" : ""}" data-knowledge-tab="roles" type="button" ${saving ? "disabled" : ""}>${tHtml("分工 &amp; 会话")}</button>
            <button class="knowledge-tab ${kModal.tab === "adapters" ? "active" : ""}" data-knowledge-tab="adapters" type="button" ${saving ? "disabled" : ""}>${tHtml("站点规则{0}", kModal.adaptersSnap?.hasOverrides ? " *" : "")}</button>
          </div>
          ${tabBody}
          ${kModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(kModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${confirmLabel}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "brain") {
    const bModal = modal;
    const saving = Boolean(bModal.saving);
    const fetchingModels = Boolean(bModal.fetchingModels);
    const isDesktop = !isMobilePlatform(state.platform);
    const activeTab = isDesktop ? bModal.tab : "model";
    const localBrainCandidates = getLocalBrainCandidates(state);
    const hasSavedBrain = Boolean(getConfiguredLocalBrainAgent(state));
    const presetsHtml = BRAIN_MODEL_PRESETS.filter(
      (p) => isDesktop || p.presetId !== "magpie"
    )
      .map(
        (p) =>
          `<button class="skill-preset-chip ${bModal.providerPresetDraft === p.presetId ? "active" : ""}" data-brain-preset-id="${escapeHtml(p.presetId)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(t(p.label))}</button>`
      )
      .join("");
    const selectableRemoteOrSharedBrains = localBrainCandidates.filter(
      (c) => c.id !== MOBILE_BRAIN_AGENT_ID
    );
    const mobilePickHtml =
      !isDesktop && selectableRemoteOrSharedBrains.length > 0
        ? `
          <div class="setting-field">
            <label class="modal-desc" for="brain-local-pick-select">${tHtml("从已同步公网 API 选用")}</label>
            <select id="brain-local-pick-select" class="modal-input" ${saving ? "disabled" : ""}>
              <option value="${MOBILE_BRAIN_AGENT_ID}" ${bModal.localBrainIdDraft === MOBILE_BRAIN_AGENT_ID ? "selected" : ""}>${tHtml("自定义 / 独立配置本机大脑")}</option>
              ${selectableRemoteOrSharedBrains
                .map(
                  (c) =>
                    `<option value="${escapeHtml(c.id)}" ${bModal.localBrainIdDraft === c.id ? "selected" : ""}>${escapeHtml(`${c.name} · ${c.model || c.baseUrl}`)}</option>`
                )
                .join("")}
            </select>
          </div>
        `
        : "";
    const modelOptionsHtml =
      bModal.fetchedModels.length > 0
        ? `
          <select id="brain-model-select" class="modal-input ext-model-select" ${saving || fetchingModels ? "disabled" : ""}>
            <option value="">${tHtml("从拉取的 {0} 个模型中快速选择…", bModal.fetchedModels.length)}</option>
            ${bModal.fetchedModels
              .map(
                (m) =>
                  `<option value="${escapeHtml(m)}" ${bModal.modelDraft === m ? "selected" : ""}>${escapeHtml(m)}</option>`
              )
              .join("")}
          </select>
        `
        : "";
    const macPermsHtml =
      isDesktop && state.platform === "macos"
        ? `
          <div class="cu-perms-row">
            <span class="cu-perm-pill ${bModal.cuPerms?.screenRecording ? "ok" : "warn"}">${tHtml("屏幕录制")}: ${bModal.cuPerms ? (bModal.cuPerms.screenRecording ? tHtml("已授权") : tHtml("未授权")) : tHtml("检测中")}</span>
            <span class="cu-perm-pill ${bModal.cuPerms?.accessibility ? "ok" : "warn"}">${tHtml("辅助功能")}: ${bModal.cuPerms ? (bModal.cuPerms.accessibility ? tHtml("已授权") : tHtml("未授权")) : tHtml("检测中")}</span>
            <button id="cu-refresh-perms-btn" class="mini-btn" type="button">${tHtml("刷新权限")}</button>
            ${!bModal.cuPerms?.screenRecording ? `<button id="cu-open-screen-perm-btn" class="mini-btn" type="button">${tHtml("授权录屏")}</button>` : ""}
            ${!bModal.cuPerms?.accessibility ? `<button id="cu-open-ax-perm-btn" class="mini-btn" type="button">${tHtml("授权辅助功能")}</button>` : ""}
          </div>
        `
        : "";

    const modelTabHtml = `
      ${
        !isDesktop
          ? `<div class="brain-mobile-note">${tHtml("本机内置大脑仅在当前设备生效，不会覆盖电脑端大脑（如 Magpie）；远程控电脑请直接点击消息列表中的 💻 电脑 Agent。")}</div>${mobilePickHtml}`
          : ""
      }
      <div class="skill-presets-row">
        <span class="skill-presets-label">${tHtml("快速填充：")}</span>
        ${presetsHtml}
      </div>
      <div class="setting-field">
        <label class="modal-desc" for="brain-name-input">${tHtml("显示名称")}</label>
        <input id="brain-name-input" class="modal-input" maxlength="40" placeholder="${tHtml("例如：内置大脑")}" value="${escapeHtml(bModal.nameDraft)}" ${saving ? "disabled" : ""} />
      </div>
      <div class="setting-field">
        <label class="modal-desc" for="brain-url-input">Base URL</label>
        <input id="brain-url-input" class="modal-input" maxlength="260" placeholder="${tHtml("例如 http://127.0.0.1:3425/v1 或 https://api.openai.com/v1")}" value="${escapeHtml(bModal.baseUrlDraft)}" ${saving ? "disabled" : ""} />
      </div>
      <div class="setting-field">
        <label class="modal-desc" for="brain-key-input">API Key</label>
        <input id="brain-key-input" class="modal-input" maxlength="512" type="password" placeholder="${tHtml("本机 Magpie / Ollama 无鉴权可留空")}" value="${escapeHtml(bModal.apiKeyDraft)}" ${saving ? "disabled" : ""} />
      </div>
      <div class="setting-field">
        <label class="modal-desc" for="brain-model-input">${tHtml("模型名称")}</label>
        <div class="ext-model-row">
          <input id="brain-model-input" class="modal-input" maxlength="120" placeholder="${tHtml("例如 gpt-4o / claude-sonnet-4 / qwen2.5vl:7b")}" value="${escapeHtml(bModal.modelDraft)}" ${saving ? "disabled" : ""} />
          <button id="brain-fetch-models-btn" class="mini-btn" type="button" ${saving || fetchingModels ? "disabled" : ""}>${fetchingModels ? t("拉取中...") : t("拉取模型")}</button>
        </div>
        ${modelOptionsHtml}
      </div>
      <label class="modal-check-row ext-cap-check">
        <input id="brain-vision-checkbox" class="setting-checkbox" type="checkbox" ${bModal.supportsVisionDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
        <span>${tHtml("支持视觉识图 (Vision · 控电脑截屏识图必需)")}</span>
      </label>
    `;

    const computerTabHtml = `
      <label class="modal-check-row">
        <input id="cu-enabled-checkbox" class="setting-checkbox" type="checkbox" ${bModal.cuEnabledDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
        <span>${tHtml("允许叠号中的 AI 助手控制当前电脑（Muse / Hark / Cue / 内置大脑均可用，无需强制配置大脑）")}</span>
      </label>
      <label class="modal-check-row">
        <input id="cu-remote-control-checkbox" class="setting-checkbox" type="checkbox" ${bModal.cuAllowRemoteControlDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
        <span>${tHtml("允许已同步设备远程控制本机（默认关闭，需登录自建实时同步，端到端加密）")}</span>
      </label>
      ${macPermsHtml}
      <div class="cu-grid-row">
        <div class="cu-field">
          <label class="modal-desc" for="cu-approval-select">${tHtml("安全审批策略")}</label>
          <select id="cu-approval-select" class="modal-input" ${saving ? "disabled" : ""}>
            <option value="auto_gui_ask_shell" ${bModal.cuApprovalModeDraft === "auto_gui_ask_shell" ? "selected" : ""}>${tHtml("键鼠自动 · Shell/写文件审批（推荐）")}</option>
            <option value="always_ask" ${bModal.cuApprovalModeDraft === "always_ask" ? "selected" : ""}>${tHtml("每步操作前都确认")}</option>
            <option value="auto_all" ${bModal.cuApprovalModeDraft === "auto_all" ? "selected" : ""}>${tHtml("全部自动执行（仅黑名单拦截）")}</option>
          </select>
        </div>
        <div class="cu-field cu-field-sm">
          <label class="modal-desc" for="cu-max-steps-input">${tHtml("单次最大轮次（0 = 不限）")}</label>
          <input id="cu-max-steps-input" class="modal-input" type="number" min="0" max="100" list="cu-max-steps-presets" value="${bModal.cuMaxStepsDraft}" ${saving ? "disabled" : ""} />
          <datalist id="cu-max-steps-presets">
            <option value="0"></option>
            <option value="20"></option>
            <option value="40"></option>
            <option value="80"></option>
          </datalist>
        </div>
      </div>
      <div class="setting-field">
        <label class="modal-desc" for="cu-blocklist-input">${tHtml("安全黑名单（禁止在这些前台应用内执行键鼠操作，每行一个）")}</label>
        <textarea id="cu-blocklist-input" class="modal-input" rows="3" ${saving ? "disabled" : ""}>${escapeHtml(bModal.cuBlocklistDraft)}</textarea>
      </div>
      <div class="modal-hint">${tHtml("急停快捷键：Cmd/Ctrl+Shift+Esc（执行中可随时一键中止）")}</div>
    `;

    const localMcpSt = bModal.localMcpStatus;
    const mcpServers = state.settings.mcpServers ?? [];
    const mcpListHtml =
      mcpServers.length === 0
        ? `<div class="group-picker-empty">${tHtml("暂未接入外部 MCP 工具，可点击下方预设或手动添加。")}</div>`
        : mcpServers
            .map((srv) => {
              const summary =
                srv.transport === "stdio"
                  ? `${srv.command} ${srv.args.join(" ")}`.trim()
                  : srv.url;
              const testing = bModal.mcpTestingId === srv.id;
              const testRes = bModal.mcpTestResults[srv.id];
              const testBadge = testRes
                ? testRes.ok
                  ? `<div class="mcp-test-ok">${tHtml("已发现 {0} 个工具：{1}", testRes.tools.length, escapeHtml(testRes.tools.map((x) => x.name).slice(0, 6).join(", ")))}</div>`
                  : `<div class="mcp-test-err">${escapeHtml(testRes.error || t("连接失败"))}</div>`
                : "";
              return `
                <div class="ext-agent-card mcp-server-row">
                  <div class="ext-agent-main">
                    <div class="ext-agent-meta">
                      <div class="ext-agent-name">${escapeHtml(srv.name)} <span class="ext-cap-badge">${srv.transport === "http" ? "HTTP" : "Stdio"}</span></div>
                      <div class="ext-agent-desc">${escapeHtml(summary)}</div>
                      ${testBadge}
                    </div>
                  </div>
                  <div class="ext-agent-actions">
                    <label class="mcp-toggle-label">
                      <input type="checkbox" class="setting-checkbox" data-mcp-toggle-id="${escapeHtml(srv.id)}" ${srv.enabled ? "checked" : ""} ${saving ? "disabled" : ""} />
                      <span>${tHtml("启用")}</span>
                    </label>
                    <button class="mini-btn" data-mcp-test-id="${escapeHtml(srv.id)}" type="button" ${saving || testing ? "disabled" : ""}>${testing ? t("测试中...") : t("测试连接")}</button>
                    <button class="mini-link-btn danger" data-mcp-del-id="${escapeHtml(srv.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                  </div>
                </div>
              `;
            })
            .join("");

    const mcpTabHtml = `
      <div class="mcp-section-box">
        <div class="mcp-section-head">
          <span class="mcp-section-title">${tHtml("本地 MCP Server（开放叠号能力给 Claude Code / Codex）")}</span>
          <span class="cu-perm-pill ${localMcpSt?.running ? "ok" : "warn"}">${localMcpSt?.running ? tHtml("运行中") : tHtml("未启动")}</span>
        </div>
        <label class="modal-check-row">
          <input id="mcp-local-enabled" class="setting-checkbox" type="checkbox" ${bModal.localMcpEnabledDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
          <span>${tHtml("开启本地 HTTP MCP 服务（仅监听 127.0.0.1，需开启桌面控制后调用）")}</span>
        </label>
        <div class="cu-grid-row">
          <div class="cu-field cu-field-sm">
            <label class="modal-desc" for="mcp-local-port">${tHtml("监听端口")}</label>
            <input id="mcp-local-port" class="modal-input" type="number" min="1024" max="65535" value="${bModal.localMcpPortDraft}" ${saving ? "disabled" : ""} />
          </div>
          <div class="cu-field">
            <label class="modal-desc">${tHtml("服务地址")}</label>
            <input class="modal-input" readonly value="${escapeHtml(localMcpSt?.endpoint || `http://127.0.0.1:${bModal.localMcpPortDraft}/mcp`)}" />
          </div>
        </div>
        <div class="mcp-btn-row">
          <button id="mcp-local-save-btn" class="mini-btn primary" type="button" ${saving ? "disabled" : ""}>${tHtml("保存本地服务")}</button>
          <button id="mcp-local-regen-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("重置密钥")}</button>
          <button id="mcp-local-copy-cfg-btn" class="mini-btn" type="button">${tHtml("复制 Claude / Codex 配置")}</button>
        </div>
        ${localMcpSt?.lastError ? `<div class="mcp-test-err">${escapeHtml(localMcpSt.lastError)}</div>` : ""}
      </div>

      <div class="mcp-section-box">
        <div class="mcp-section-title">${tHtml("接入外部 MCP 工具（内置大脑自动调用）")}</div>
        <div class="skill-presets-row">
          <span class="skill-presets-label">${tHtml("预设：")}</span>
          <button class="skill-preset-chip" data-mcp-preset="playwright" type="button">+ Playwright ${tHtml("浏览器")}</button>
          <button class="skill-preset-chip" data-mcp-preset="filesystem" type="button">+ ${tHtml("桌面文件")}</button>
          <button class="skill-preset-chip" data-mcp-preset="http" type="button">+ HTTP MCP</button>
        </div>
        <div class="cu-grid-row">
          <div class="cu-field">
            <input id="mcp-srv-name" class="modal-input" maxlength="40" placeholder="${tHtml("扩展名称（如：Playwright）")}" value="${escapeHtml(bModal.mcpNameDraft)}" ${saving ? "disabled" : ""} />
          </div>
          <div class="cu-field cu-field-sm">
            <select id="mcp-srv-transport" class="modal-input" ${saving ? "disabled" : ""}>
              <option value="stdio" ${bModal.mcpTransportDraft === "stdio" ? "selected" : ""}>Stdio</option>
              <option value="http" ${bModal.mcpTransportDraft === "http" ? "selected" : ""}>HTTP</option>
            </select>
          </div>
        </div>
        ${
          bModal.mcpTransportDraft === "stdio"
            ? `
              <div class="cu-grid-row">
                <div class="cu-field cu-field-sm">
                  <input id="mcp-srv-cmd" class="modal-input" placeholder="${tHtml("命令（如 npx）")}" value="${escapeHtml(bModal.mcpCommandDraft)}" ${saving ? "disabled" : ""} />
                </div>
                <div class="cu-field">
                  <input id="mcp-srv-args" class="modal-input" placeholder="${tHtml("参数（空格分隔，如 @playwright/mcp@latest）")}" value="${escapeHtml(bModal.mcpArgsDraft)}" ${saving ? "disabled" : ""} />
                </div>
              </div>
            `
            : `
              <div class="cu-grid-row">
                <div class="cu-field">
                  <input id="mcp-srv-url" class="modal-input" placeholder="http://127.0.0.1:8931/mcp" value="${escapeHtml(bModal.mcpUrlDraft)}" ${saving ? "disabled" : ""} />
                </div>
                <div class="cu-field cu-field-sm">
                  <input id="mcp-srv-token" class="modal-input" type="password" placeholder="${tHtml("Bearer Token（可选）")}" value="${escapeHtml(bModal.mcpTokenDraft)}" ${saving ? "disabled" : ""} />
                </div>
              </div>
            `
        }
        <div class="mcp-btn-row">
          <button id="mcp-srv-add-btn" class="mini-btn primary" type="button" ${saving ? "disabled" : ""}>+ ${tHtml("添加 MCP 扩展")}</button>
        </div>
        <div class="mcp-list-wrap">${mcpListHtml}</div>
      </div>
    `;

    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card brain-modal-card">
          <div class="modal-title">${tHtml("内置大脑")}</div>
          <div class="modal-desc">${tHtml("为叠号配置唯一的主大模型（支持视觉识图与控制电脑），可用于单聊与群聊协作。")}</div>
          ${
            isDesktop
              ? `
                <div class="settings-tabs" role="tablist">
                  <button class="settings-tab-btn${activeTab === "model" ? " active" : ""}" data-brain-tab="model" type="button" role="tab" aria-selected="${activeTab === "model" ? "true" : "false"}" ${saving ? "disabled" : ""}>${tHtml("模型配置")}</button>
                  <button class="settings-tab-btn${activeTab === "computer" ? " active" : ""}" data-brain-tab="computer" type="button" role="tab" aria-selected="${activeTab === "computer" ? "true" : "false"}" ${saving ? "disabled" : ""}>${tHtml("电脑控制")}</button>
                  <button class="settings-tab-btn${activeTab === "mcp" ? " active" : ""}" data-brain-tab="mcp" type="button" role="tab" aria-selected="${activeTab === "mcp" ? "true" : "false"}" ${saving ? "disabled" : ""}>${tHtml("MCP 扩展")}</button>
                </div>
              `
              : ""
          }
          <div class="settings-tab-body" role="tabpanel">
            ${activeTab === "computer" ? computerTabHtml : activeTab === "mcp" ? mcpTabHtml : modelTabHtml}
          </div>
          ${bModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(bModal.error))}</div>` : ""}
          <div class="modal-footer brain-footer">
            <div class="brain-footer-left">
              ${hasSavedBrain ? `<button id="brain-open-direct-btn" class="mini-btn primary-text" type="button" ${saving ? "disabled" : ""}>${tHtml("开始单聊")}</button>` : ""}
              <button id="brain-open-external-btn" class="mini-link-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("其他外部 API/CLI →")}</button>
            </div>
            <div class="brain-footer-right">
              <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
              <button id="brain-save-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : t("保存")}</button>
            </div>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "chat-filter-config") {
    const cfModal = modal;
    const allItems = buildAllChatPlatformFilterPills(state).filter((p) => p.id !== "all");
    const byId = new Map(allItems.map((p) => [p.id, p]));
    const hiddenSet = new Set(cfModal.hiddenDraft);
    const orderedIds = [
      ...cfModal.orderDraft.filter((id) => byId.has(id)),
      ...allItems.map((p) => p.id).filter((id) => !cfModal.orderDraft.includes(id)),
    ];
    const rowsHtml = orderedIds
      .map((id, idx) => {
        const item = byId.get(id)!;
        const checked = !hiddenSet.has(id);
        return `
          <div class="filter-cfg-row">
            <label class="filter-cfg-check">
              <input class="setting-checkbox" type="checkbox" data-filter-toggle-id="${escapeHtml(id)}" ${checked ? "checked" : ""} />
              <span class="filter-cfg-name">${escapeHtml(item.label)}</span>
              <span class="filter-cfg-count">${tHtml("{0} 项", item.count)}</span>
            </label>
            <div class="reorder-stack filter-cfg-ops">
              <button class="reorder-btn" data-filter-move-id="${escapeHtml(id)}" data-filter-move-dir="up" type="button" title="${tHtml("上移")}" aria-label="${tHtml("上移")}" ${idx === 0 ? "disabled" : ""}>▲</button>
              <button class="reorder-btn" data-filter-move-id="${escapeHtml(id)}" data-filter-move-dir="down" type="button" title="${tHtml("下移")}" aria-label="${tHtml("下移")}" ${idx === orderedIds.length - 1 ? "disabled" : ""}>▼</button>
            </div>
          </div>
        `;
      })
      .join("");
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card filter-cfg-modal-card">
          <div class="modal-title">${tHtml("自定义顶部筛选标签")}</div>
          <div class="modal-desc">${tHtml("勾选要显示的平台或分组，使用上下按钮调整先后顺序（「全部」固定在首位）。")}</div>
          <div class="filter-cfg-list">${rowsHtml}</div>
          <div class="modal-footer brain-footer">
            <div class="brain-footer-left">
              <button id="chat-filter-reset-btn" class="mini-link-btn" type="button">${tHtml("恢复默认")}</button>
            </div>
            <div class="brain-footer-right">
              <button id="modal-cancel-btn" class="btn" type="button">${tHtml("取消")}</button>
              <button id="chat-filter-save-btn" class="btn primary" type="button">${tHtml("保存")}</button>
            </div>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "external-agents") {
    const eModal = modal;
    const saving = Boolean(eModal.saving);
    const agents = state.externalAgents ?? [];
    const presetsHtml = EXTERNAL_AGENT_PRESETS.map(
      (p, idx) =>
        `<button class="skill-preset-chip" data-ext-preset-idx="${idx}" type="button" ${saving ? "disabled" : ""}>+ ${escapeHtml(t(p.label))}</button>`
    ).join("");
    const listHtml =
      agents.length === 0
        ? `<div class="group-picker-empty">${tHtml("暂未配置 API 或本地 CLI 成员，可点击下方预设或手动添加。")}</div>`
        : agents
            .map((ext) => {
              const desc =
                ext.kind === "openai_api"
                  ? `${ext.model} · ${ext.baseUrl}`
                  : `${ext.command} ${ext.args.join(" ")}`.trim();
              const isRemote = isRemoteHostedAgent(state, ext);
              const badges = [
                ext.supportsVision ? `<span class="ext-cap-badge">${tHtml("视觉")}</span>` : "",
                ext.enableComputerUse ? `<span class="ext-cap-badge cu">${tHtml("控电脑")}</span>` : "",
                renderExternalAgentLocationBadges(state, ext),
              ]
                .filter(Boolean)
                .join("");
              return `
                <div class="ext-agent-card">
                  <div class="ext-agent-main">
                    ${renderMemberAvatarNode(state, undefined, ext.name, "mini", ext.kind)}
                    <div class="ext-agent-meta">
                      <div class="ext-agent-name">${escapeHtml(ext.name)} ${badges}</div>
                      <div class="ext-agent-sub">${escapeHtml(desc)}</div>
                    </div>
                  </div>
                  <div class="skill-card-ops">
                    <button class="mini-btn primary-text" data-ext-direct-id="${escapeHtml(ext.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("单聊")}</button>
                    ${isRemote ? "" : `<button class="mini-btn" data-edit-ext-id="${escapeHtml(ext.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("编辑")}</button>`}
                    <button class="mini-btn danger-text" data-delete-ext-id="${escapeHtml(ext.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                  </div>
                </div>
              `;
            })
            .join("");

    const isDesktop = !isMobilePlatform(state.platform);
    const fetchingModels = Boolean(eModal.fetchingModels);
    const modelOptionsHtml =
      eModal.fetchedModels.length > 0
        ? `
          <select id="ext-agent-model-select" class="modal-input ext-model-select" ${saving || fetchingModels ? "disabled" : ""}>
            <option value="">${tHtml("从拉取的 {0} 个模型中快速选择…", eModal.fetchedModels.length)}</option>
            ${eModal.fetchedModels
              .map(
                (m) =>
                  `<option value="${escapeHtml(m)}" ${eModal.modelDraft === m ? "selected" : ""}>${escapeHtml(m)}</option>`
              )
              .join("")}
          </select>
        `
        : "";

    const fieldsHtml =
      eModal.formKind === "openai_api"
        ? `
          <input id="ext-agent-url-input" class="modal-input" maxlength="260" placeholder="${tHtml("Base URL（例如 https://api.deepseek.com/v1 或 http://127.0.0.1:11434/v1）")}" value="${escapeHtml(eModal.baseUrlDraft)}" ${saving ? "disabled" : ""} />
          <input id="ext-agent-key-input" class="modal-input" maxlength="512" type="password" placeholder="${tHtml("API Key（本机 Ollama 可留空）")}" value="${escapeHtml(eModal.apiKeyDraft)}" ${saving ? "disabled" : ""} />
          <div class="ext-model-row">
            <input id="ext-agent-model-input" class="modal-input" maxlength="120" placeholder="${tHtml("模型名称（例如 gpt-4o / deepseek-chat / qwen2.5:14b）")}" value="${escapeHtml(eModal.modelDraft)}" ${saving ? "disabled" : ""} />
            <button id="ext-agent-fetch-models-btn" class="mini-btn" type="button" ${saving || fetchingModels ? "disabled" : ""}>${fetchingModels ? t("拉取中...") : t("拉取模型")}</button>
          </div>
          ${modelOptionsHtml}
          <div class="ext-caps-row">
            <label class="modal-check-row ext-cap-check">
              <input id="ext-agent-vision-checkbox" class="setting-checkbox" type="checkbox" ${eModal.supportsVisionDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
              <span>${tHtml("支持视觉识图 (Vision)")}</span>
            </label>
            ${isDesktop ? `
              <label class="modal-check-row ext-cap-check">
                <input id="ext-agent-cu-checkbox" class="setting-checkbox" type="checkbox" ${eModal.enableComputerUseDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
                <span>${tHtml("启用控制电脑 (Computer Use)")}</span>
              </label>
            ` : ""}
          </div>
        `
        : `
          <input id="ext-agent-cmd-input" class="modal-input" maxlength="260" placeholder="${tHtml("CLI 命令（例如 claude / codex / gemini）")}" value="${escapeHtml(eModal.commandDraft)}" ${saving ? "disabled" : ""} />
          <input id="ext-agent-args-input" class="modal-input" maxlength="400" placeholder="${tHtml("命令参数，空格分隔（例如 -p 或 exec {prompt}；无 {prompt} 时走 stdin）")}" value="${escapeHtml(eModal.argsDraft)}" ${saving ? "disabled" : ""} />
          <input id="ext-agent-workdir-input" class="modal-input" maxlength="260" placeholder="${tHtml("工作目录（选填，例如 /Users/name/project）")}" value="${escapeHtml(eModal.workdirDraft)}" ${saving ? "disabled" : ""} />
        `;

    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("外部 API / 本地 CLI 成员")}</div>
          <div class="modal-desc">${tHtml("配置额外的 OpenAI 兼容接口或本地 CLI（如 Claude Code / Codex），与网页端账号混编入同一个群聊。")}</div>
          <div class="ext-agent-list">${listHtml}</div>
          <div class="skill-presets-row">
            <span class="skill-presets-label">${tHtml("快速填充：")}</span>
            ${presetsHtml}
          </div>
          <div class="skill-editor-box">
            <div class="ext-form-head">
              <span class="skill-editor-title">${eModal.editingId ? t("编辑成员") : t("新增直连成员")}</span>
              <div class="ext-kind-switch">
                <button class="mini-btn ${eModal.formKind === "openai_api" ? "primary-text" : ""}" data-ext-kind="openai_api" type="button" ${saving ? "disabled" : ""}>OpenAI API</button>
                <button class="mini-btn ${eModal.formKind === "local_cli" ? "primary-text" : ""}" data-ext-kind="local_cli" type="button" ${saving ? "disabled" : ""}>${tHtml("本地 CLI")}</button>
              </div>
            </div>
            <input id="ext-agent-name-input" class="modal-input" maxlength="40" placeholder="${tHtml("群聊显示名称（如：GPT-4o / Claude-Code / DeepSeek）")}" value="${escapeHtml(eModal.nameDraft)}" ${saving ? "disabled" : ""} />
            ${fieldsHtml}
            <div class="skill-editor-actions">
              ${eModal.editingId ? `<button id="ext-agent-cancel-edit-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消编辑")}</button>` : ""}
              <button id="ext-agent-save-btn" class="mini-btn primary-text" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : eModal.editingId ? t("更新成员") : t("+ 保存成员")}</button>
            </div>
          </div>
          ${eModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(eModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${tHtml("完成")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "delete-group") {
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card">
          <div class="modal-title">${tHtml("删除群聊「{0}」", escapeHtml(modal.group.name))}</div>
          <div class="modal-desc">${tHtml("将删除该群聊及本地群聊记录。各成员账号与原生网页历史不受影响。")}</div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn danger" type="button">${tHtml("确认删除")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "proxy-pool") {
    const ppModal = modal;
    const pools = state.proxyPools ?? [];
    const saving = Boolean(ppModal.saving);
    const testing = Boolean(ppModal.testing);
    const subFetching = Boolean(ppModal.subFetching);
    const busyPool = saving || testing || subFetching;
    const editing = Boolean(ppModal.poolId);
    const poolAccounts = state.accounts;
    const providerMap = new Map(state.providers.map((p) => [p.id, localizeProviderShortName(p)]));
    const isDesktop = !isMobilePlatform(platform);
    const activeTab = ppModal.sourceTab;
    const testTargetProviderId = resolveProxyPoolTestProviderId(
      ppModal.selectedAccounts,
      provider.id,
      activeTab === "sub",
      state.providers
    );
    const testTargetShortName = providerMap.get(testTargetProviderId) ?? testTargetProviderId;
    const manualCount = ppModal.proxiesDraft
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((s) => s && !s.startsWith("#")).length;
    const filterTerms = ppModal.subFilterDraft
      .split(/[|,，\s]+/)
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean);
    const matchesSubFilter = (name: string) =>
      filterTerms.length === 0 || filterTerms.some((term) => name.toLowerCase().includes(term));
    const visibleSubNodes = ppModal.subNodes.filter((n) => matchesSubFilter(n.name));
    const enabledSubCount = ppModal.subNodes.filter((n) => n.enabled).length;
    const hasSubLatencies = Object.keys(ppModal.subTestMap ?? {}).length > 0;
    const renderSubLatency = (n: SubscriptionNode) => {
      if (testing && n.enabled) {
        return `<span class="pool-sub-latency pending">${tHtml("测速中")}</span>`;
      }
      const result = ppModal.subTestMap?.[n.id];
      if (!result) return "";
      if (result.ok) {
        const cls = result.latencyMs < 300 ? "fast" : result.latencyMs <= 1000 ? "medium" : "slow";
        return `<span class="pool-sub-latency ${cls}" title="${escapeHtml(result.message || `${result.latencyMs}ms`)}">${result.latencyMs}ms</span>`;
      }
      const shortErr = /403|451|受限|封锁|拦截/.test(result.message)
        ? t("受限")
        : /429|限流/.test(result.message)
          ? t("限流")
          : /407|鉴权/.test(result.message)
            ? t("鉴权")
            : /\btimeout\b(?!\s*=)|超时/i.test(result.message)
              ? t("超时")
              : t("失败");
      return `<span class="pool-sub-latency err" title="${escapeHtml(result.message)}">${shortErr}</span>`;
    };

    const relayPool = ppModal.relayPoolIdDraft
      ? pools.find((p) => p.id === ppModal.relayPoolIdDraft) ?? null
      : null;
    const relayPoolNodeOpts = relayPool
      ? [
          ...(relayPool.subscriptionNodes ?? [])
            .filter((n) => n.enabled)
            .map((n) => ({
              id: n.id,
              label: `[${n.protocol.toUpperCase()}] ${n.name}`,
            })),
          ...relayPool.proxies.map((p) => ({
            id: `manual:${p}`,
            label: t("[手动] {0}", p),
          })),
        ]
      : [];
    const relayBusy = Boolean(ppModal.relaySaving);

    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card proxy-pool-modal">
          <div class="modal-title">${ppModal.createOnly ? tHtml("新建代理池") : tHtml("路由器代理池（多对多绑定）")}</div>
          ${
            isDesktop
              ? `
                <div class="relay-proxy-card">
                  <div class="relay-proxy-head">
                    <label class="relay-proxy-title-row">
                      <input id="relay-enabled-checkbox" type="checkbox" ${ppModal.relayEnabledDraft ? "checked" : ""} ${relayBusy ? "disabled" : ""} />
                      <span>${tHtml("全局前置线路代理（二级中转，免开本机系统代理）")}</span>
                    </label>
                    <button id="relay-save-btn" class="btn mini-test-btn" type="button" ${relayBusy ? "disabled" : ""}>${relayBusy ? t("保存中...") : t("保存前置线路")}</button>
                  </div>
                  <div class="relay-proxy-grid">
                    <div>
                      <label class="modal-desc" for="relay-pool-select">${tHtml("选择中转代理池或手填节点")}</label>
                      <select id="relay-pool-select" class="modal-input modal-select" ${relayBusy ? "disabled" : ""}>
                        <option value="" ${!relayPool ? "selected" : ""}>${tHtml("手填节点地址")}</option>
                        ${pools
                          .map(
                            (p) =>
                              `<option value="${escapeHtml(p.id)}" ${ppModal.relayPoolIdDraft === p.id ? "selected" : ""}>${tHtml("代理池 · {0}", escapeHtml(p.name))}</option>`
                          )
                          .join("")}
                      </select>
                    </div>
                    ${
                      relayPool
                        ? `
                          <div>
                            <label class="modal-desc" for="relay-node-select">${tHtml("前置池内节点（可选）")}</label>
                            <select id="relay-node-select" class="modal-input modal-select" ${relayBusy ? "disabled" : ""}>
                              <option value="" ${!ppModal.relayNodeIdDraft ? "selected" : ""}>${tHtml("自动选择池内首个可用节点")}</option>
                              ${relayPoolNodeOpts
                                .map(
                                  (opt) =>
                                    `<option value="${escapeHtml(opt.id)}" ${ppModal.relayNodeIdDraft === opt.id ? "selected" : ""}>${escapeHtml(opt.label)}</option>`
                                )
                                .join("")}
                            </select>
                          </div>
                        `
                        : `
                          <div>
                            <label class="modal-desc" for="relay-manual-url-input">${tHtml("手填节点地址")}</label>
                            <input id="relay-manual-url-input" class="modal-input" maxlength="512" placeholder="http:// / https:// / socks5://..." value="${escapeHtml(ppModal.relayManualUrlDraft)}" autocomplete="off" spellcheck="false" ${relayBusy ? "disabled" : ""} />
                          </div>
                        `
                    }
                  </div>
                  <label class="pool-bypass-tun-row" style="margin-top:0">
                    <input id="relay-bypass-tun-checkbox" type="checkbox" ${ppModal.relayBypassTunDraft ? "checked" : ""} ${relayBusy ? "disabled" : ""} />
                    <span>${tHtml("绕过系统 TUN 直连节点（避免与小火箭/Clash 双层代理）")}</span>
                  </label>
                  <label class="pool-bypass-tun-row" style="margin-top:0">
                    <input id="relay-enable-ipv6-checkbox" type="checkbox" ${ppModal.relayEnableIpv6Draft ? "checked" : ""} ${relayBusy ? "disabled" : ""} />
                    <span>${tHtml("开启 IPv6 双栈支持（允许节点与 DNS 解析 IPv6）")}</span>
                  </label>
                  ${ppModal.relayError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(ppModal.relayError))}</div>` : ""}
                  ${ppModal.relaySavedMsg ? `<div class="relay-proxy-status">${escapeHtml(tBackend(ppModal.relaySavedMsg))}</div>` : ""}
                </div>
              `
              : ""
          }
          ${
            !ppModal.createOnly && pools.length > 0
              ? `
                <div class="pool-tabs-row">
                  ${pools
                    .map((p) => {
                      const cnt = p.proxies.length + (p.subscriptionNodes ?? []).filter((n) => n.enabled).length;
                      return `<button class="pool-tab-btn ${ppModal.poolId === p.id ? "active" : ""}" data-select-pool="${escapeHtml(p.id)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(p.name)} <span>(${cnt})</span></button>`;
                    })
                    .join("")}
                  <button id="pool-new-tab-btn" class="pool-tab-btn ${!ppModal.poolId ? "active" : ""}" type="button" ${saving ? "disabled" : ""}>${tHtml("+ 新建池")}</button>
                </div>
              `
              : ""
          }
          <div class="proxy-pool-grid">
            <div class="proxy-pool-col">
              <label class="modal-desc" for="pool-name-input">${tHtml("代理池名称")}</label>
              <input id="pool-name-input" class="modal-input" maxlength="40" placeholder="${tHtml("例如：美西住宅池")}" value="${escapeHtml(ppModal.nameDraft)}" ${saving ? "disabled" : ""} />
              <div class="pool-source-box">
                <div class="pool-source-header">
                  <div class="pool-source-tabs" role="tablist">
                    <button class="pool-source-tab ${activeTab === "sub" ? "active" : ""}" data-pool-source-tab="sub" type="button" role="tab" aria-selected="${activeTab === "sub"}" ${busyPool ? "disabled" : ""}>${tHtml("订阅节点")} <span>(${enabledSubCount})</span></button>
                    <button class="pool-source-tab ${activeTab === "manual" ? "active" : ""}" data-pool-source-tab="manual" type="button" role="tab" aria-selected="${activeTab === "manual"}" ${busyPool ? "disabled" : ""}>${tHtml("手动节点")} <span id="pool-manual-count">(${manualCount})</span></button>
                  </div>
                  <button id="pool-test-btn" class="btn mini-test-btn" type="button" title="${escapeHtml(t("按「{0}」入口真实测速", testTargetShortName))}" ${busyPool ? "disabled" : ""}>${testing ? t("测速中...") : t("测速")}</button>
                </div>
                ${
                  activeTab === "sub"
                    ? `
                      <div class="sync-inline-row">
                        <input id="pool-sub-url-input" class="modal-input" maxlength="2048" placeholder="${tHtml("粘贴机场订阅链接（Clash / Base64）或 vless:// / ss:// 节点链接")}" value="${escapeHtml(ppModal.subUrlDraft)}" autocomplete="off" spellcheck="false" ${busyPool ? "disabled" : ""} />
                        <button id="pool-sub-fetch-btn" class="btn mini-test-btn" type="button" ${busyPool ? "disabled" : ""}>${subFetching ? t("解析中...") : t("拉取解析")}</button>
                      </div>
                      ${
                        ppModal.subError
                          ? `<div class="update-error-box pool-sub-error" role="alert">${escapeHtml(tBackend(ppModal.subError))}</div>`
                          : ""
                      }
                      ${
                        ppModal.subNodes.length > 0
                          ? `
                            <div class="sync-inline-row pool-sub-filter-row">
                              <input id="pool-sub-filter-input" class="modal-input" maxlength="80" placeholder="${tHtml("按地区/关键词过滤，如：美国|日本|新加坡")}" value="${escapeHtml(ppModal.subFilterDraft)}" ${busyPool ? "disabled" : ""} />
                              <button id="pool-sub-select-matched-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("仅选匹配")}</button>
                              <button id="pool-sub-select-all-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("全选")}</button>
                              <button id="pool-sub-clear-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("清空")}</button>
                              ${hasSubLatencies ? `<button id="pool-sub-keep-ok-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("仅留可用")}</button><button id="pool-sub-sort-btn" class="mini-link-btn" type="button" ${busyPool ? "disabled" : ""}>${tHtml("按延迟")}</button>` : ""}
                            </div>
                            <div class="pool-sub-list">
                              ${
                                visibleSubNodes.length === 0
                                  ? `<div class="modal-hint">${tHtml("无匹配「{0}」的节点", escapeHtml(ppModal.subFilterDraft))}</div>`
                                  : visibleSubNodes
                                      .map(
                                        (n) => `
                                      <label class="pool-sub-item ${n.enabled ? "checked" : ""}">
                                        <input type="checkbox" data-sub-node-id="${escapeHtml(n.id)}" ${n.enabled ? "checked" : ""} ${busyPool ? "disabled" : ""} />
                                        <span class="pool-proto-tag">${escapeHtml(n.protocol.toUpperCase())}</span>
                                        <span class="pool-sub-name" title="${escapeHtml(`${n.server}:${n.port}`)}">${escapeHtml(n.name)}</span>
                                        ${renderSubLatency(n)}
                                      </label>
                                    `
                                      )
                                      .join("")
                              }
                            </div>
                          `
                          : `<div class="modal-hint">${tHtml("支持 vmess / vless / ss / trojan / hysteria2 / tuic / anytls。仅监听本机随机端口供绑定账号使用，不改系统代理。")}</div>`
                      }
                    `
                    : `
                      <textarea id="pool-proxies-input" class="modal-input pool-textarea" rows="4" placeholder="http://{account}:TOKEN@127.0.0.1:2260&#10;https://user:pass@proxy.example.com:8443&#10;http://127.0.0.1:17891-17895&#10;socks5://user:pass@1.2.3.4:1080" spellcheck="false" ${saving ? "disabled" : ""}>${escapeHtml(ppModal.proxiesDraft)}</textarea>
                      <div class="modal-hint">${tHtml("支持纯动态入口（如 socks5://user:pass@host:1000）及模板占位符：{0}（按账号粘性会话，可一键换 IP）、{1}（按连接随机换 IP）", "<code>{session}</code>", "<code>{rand}</code>")}</div>
                      ${
                        ppModal.testResults && ppModal.testResults.length > 0
                          ? `<div class="pool-test-list">
                              ${ppModal.testResults
                                .map(
                                  (r) =>
                                    `<div class="pool-test-item ${r.ok ? "ok" : "err"}"><span class="pool-test-url">${escapeHtml(r.proxy)}</span><span>${r.ok ? `${r.latencyMs}ms` : escapeHtml(r.message)}</span></div>`
                                )
                                .join("")}
                            </div>`
                          : ""
                      }
                    `
                }
              </div>
              ${ppModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(ppModal.error))}</div>` : ""}
              <label class="modal-desc" for="pool-timezone-input">${tHtml("联动默认时区（可选）")}</label>
              <input id="pool-timezone-input" class="modal-input" maxlength="64" placeholder="${tHtml("如 America/Los_Angeles（新绑定账号自动应用）")}" value="${escapeHtml(ppModal.timezoneDraft)}" ${saving ? "disabled" : ""} />
              <div class="preset-chips">
                ${TIMEZONE_PRESETS.map(
                  (p) =>
                    `<button class="preset-chip" data-pool-timezone-preset="${escapeHtml(p.value)}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(t(p.label))}</button>`
                ).join("")}
              </div>
              ${isDesktop ? `<label class="pool-bypass-tun-row">
                <input id="pool-bypass-tun-checkbox" type="checkbox" ${ppModal.bypassTunDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
                <span>${tHtml("绕过系统 TUN 直连节点（避免与小火箭/Clash 双层代理）")}</span>
              </label>` : `<label class="pool-bypass-tun-row">
                <input id="pool-enable-ipv6-checkbox" type="checkbox" ${ppModal.relayEnableIpv6Draft ? "checked" : ""} ${saving ? "disabled" : ""} />
                <span>${tHtml("开启 IPv6 双栈支持（允许节点与 DNS 解析 IPv6）")}</span>
              </label>`}
              <label class="pool-bypass-tun-row">
                <input id="pool-dynamic-rotating-checkbox" type="checkbox" ${ppModal.dynamicRotatingDraft ? "checked" : ""} ${saving ? "disabled" : ""} />
                <span>${tHtml("动态轮换模式（按请求/连接自动换 IP，适配住宅动态代理；同代理保活不冲突）")}</span>
              </label>
            </div>
            <div class="proxy-pool-col">
              <div class="pool-label-row">
                <span class="modal-desc">${tHtml("批量绑定账号（已选 {0} / {1}）", ppModal.selectedAccounts.length, poolAccounts.length)}</span>
                <div class="pool-quick-actions">
                  <button id="pool-select-all-btn" class="mini-link-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("全选")}</button>
                  <button id="pool-select-unassigned-btn" class="mini-link-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("仅未配代理")}</button>
                  <button id="pool-clear-select-btn" class="mini-link-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("清空")}</button>
                </div>
              </div>
              <div class="pool-account-list">
                ${
                  poolAccounts.length === 0
                    ? `<div class="modal-hint">${tHtml("暂无可绑定账号")}</div>`
                    : poolAccounts
                        .map((acc) => {
                          const checked = ppModal.selectedAccounts.some((k) => isSameKey(k, acc));
                          const pShort = providerMap.get(acc.providerId) ?? acc.providerId;
                          const currentPoolObj = ppModal.poolId
                            ? pools.find((p) => p.id === ppModal.poolId)
                            : undefined;
                          const pinnedName =
                            acc.proxyPoolId === ppModal.poolId && currentPoolObj
                              ? resolvePoolNodeDisplayName(currentPoolObj, acc.proxyPoolNodeId)
                              : null;
                          const otherPool =
                            acc.proxyPoolId && acc.proxyPoolId !== ppModal.poolId
                              ? pools.find((p) => p.id === acc.proxyPoolId)?.name
                              : null;
                          const badge = otherPool
                            ? `<span class="pool-acc-tag">${tHtml("池:{0}", escapeHtml(otherPool))}</span>`
                            : pinnedName
                              ? `<span class="pool-acc-tag" title="${tHtml("已在账号设置中固定此节点")}">${tHtml("固定:{0}", escapeHtml(pinnedName))}</span>`
                              : acc.proxyUrl
                                ? `<span class="pool-acc-tag">${tHtml("独立代理")}</span>`
                                : "";
                          return `
                            <label class="pool-account-item ${checked ? "checked" : ""}">
                              <input type="checkbox" data-pool-account-provider="${escapeHtml(acc.providerId)}" data-pool-account-uuid="${escapeHtml(acc.uuid)}" ${checked ? "checked" : ""} ${saving ? "disabled" : ""} />
                              <span class="pool-acc-tag">${escapeHtml(pShort)}</span>
                              <span class="pool-acc-name">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
                              ${badge}
                            </label>
                          `;
                        })
                        .join("")
                }
              </div>
              <div class="modal-hint">${tHtml(
                "支持端口区间与 Resin 粘性会话模板：用户名可用 {0}（自动派生为 {1}）、{2}、{3}、{4}。故障时自动切换池内节点，全部不可用时拦截保护不走直连。",
                "<code>{account}</code>",
                `<code>${tHtml("平台.账号ID")}</code>`,
                "<code>{provider}</code>",
                "<code>{short_uuid}</code>",
                "<code>{alias}</code>"
              )}</div>
            </div>
          </div>
          <div class="modal-footer">
            ${editing ? `<button id="pool-delete-btn" class="btn danger-outline left-action" type="button" ${saving ? "disabled" : ""}>${tHtml("删除此池")}</button>` : ""}
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="modal-confirm-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : t("保存并应用")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "custom-provider") {
    const cpModal = modal;
    const saving = Boolean(cpModal.saving);
    const customList: CustomProviderRecord[] = state.customProviders ?? [];
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("自定义隔离网页站点")}</div>
          <div class="modal-desc">${tHtml("添加任意 AI 网站（需 HTTPS），享受多号 Cookie 隔离与独立代理路由。")}</div>
          <div class="skill-presets-row custom-site-presets">
            <span class="skill-presets-label">${tHtml("常用站点预设：")}</span>
            ${CUSTOM_SITE_PRESETS.map(
              (preset, idx) =>
                `<button class="preset-chip" data-custom-site-preset="${idx}" type="button" ${saving ? "disabled" : ""}>${escapeHtml(preset.name)}</button>`
            ).join("")}
          </div>
          <div class="skill-editor-box">
            <div class="sync-inline-row">
              <input id="custom-site-name" class="modal-input" maxlength="32" placeholder="${tHtml("站点名称（如 ChatGPT）")}" value="${escapeHtml(cpModal.nameDraft)}" ${saving ? "disabled" : ""} />
              <input id="custom-site-short" class="modal-input" maxlength="12" placeholder="${tHtml("简称（如 GPT）")}" value="${escapeHtml(cpModal.shortNameDraft)}" ${saving ? "disabled" : ""} />
            </div>
            <input id="custom-site-url" class="modal-input" maxlength="256" placeholder="${tHtml("入口网址（如 https://chatgpt.com/）")}" value="${escapeHtml(cpModal.entryUrlDraft)}" ${saving ? "disabled" : ""} />
            <input id="custom-site-hosts" class="modal-input" maxlength="256" placeholder="${tHtml("附加 OAuth 登录域名（逗号分隔，如 accounts.google.com，可选）")}" value="${escapeHtml(cpModal.allowedHostsDraft)}" ${saving ? "disabled" : ""} />
            <div class="skill-editor-actions">
              <button id="custom-site-save-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("添加中...") : t("+ 添加自定义站点")}</button>
            </div>
          </div>
          ${
            customList.length > 0
              ? `<div class="ext-agent-list">
                  ${customList
                    .map(
                      (cp) => `
                    <div class="ext-agent-item">
                      <div class="ext-agent-main">
                        <div class="ext-agent-title">
                          <span>${escapeHtml(cp.name)}</span>
                          <span class="group-provider-tag" style="background:${customProviderBadgeColor(cp.id)};color:#fff">${escapeHtml(cp.shortName)}</span>
                        </div>
                        <div class="ext-agent-sub">${escapeHtml(cp.entryUrl)}</div>
                      </div>
                      <button class="mini-btn danger" data-delete-custom-provider="${escapeHtml(cp.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                    </div>
                  `
                    )
                    .join("")}
                </div>`
              : `<div class="modal-hint">${tHtml("暂未添加自定义站点")}</div>`
          }
          ${cpModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(cpModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${tHtml("完成")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "prompt-templates") {
    const tModal = modal;
    const saving = Boolean(tModal.saving);
    const templates: PromptTemplate[] = state.promptTemplates ?? [];
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("Prompt 快捷指令模板")}</div>
          <div class="modal-desc">${tHtml("在直聊或群聊输入框键入")} <code>/</code> ${tHtml("即可按指令缩写过滤并一键插入模板内容。")}</div>
          <div class="tpl-list">
            ${
              templates.length === 0
                ? `<div class="modal-hint">${tHtml("暂无模板，可在下方新增。")}</div>`
                : templates
                    .map(
                      (t) => `
                    <div class="tpl-item">
                      <div class="tpl-item-main">
                        <div class="tpl-item-head">
                          <code class="tpl-shortcut">/${escapeHtml(t.shortcut)}</code>
                          <span class="tpl-title">${escapeHtml(t.title)}</span>
                        </div>
                        <div class="tpl-preview">${escapeHtml(t.content)}</div>
                      </div>
                      <div class="tpl-item-ops">
                        <button class="mini-btn" data-edit-tpl-id="${escapeHtml(t.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("编辑")}</button>
                        <button class="mini-btn danger" data-delete-tpl-id="${escapeHtml(t.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                      </div>
                    </div>
                  `
                    )
                    .join("")
            }
          </div>
          <div class="skill-editor-box">
            <div class="ext-form-head">
              <span class="skill-editor-title">${tModal.editingId ? t("编辑模板") : t("新增模板")}</span>
            </div>
            <div class="sync-inline-row">
              <input id="tpl-shortcut-input" class="modal-input" maxlength="24" placeholder="${tHtml("指令缩写（如 sum / tr / code）")}" value="${escapeHtml(tModal.shortcutDraft)}" ${saving ? "disabled" : ""} />
              <input id="tpl-title-input" class="modal-input" maxlength="40" placeholder="${tHtml("模板名称（如 总结要点）")}" value="${escapeHtml(tModal.titleDraft)}" ${saving ? "disabled" : ""} />
            </div>
            <textarea id="tpl-content-input" class="modal-textarea" rows="3" maxlength="2000" placeholder="${tHtml("输入提示词正文内容…")}" ${saving ? "disabled" : ""}>${escapeHtml(tModal.contentDraft)}</textarea>
            <div class="skill-editor-actions">
              ${tModal.editingId ? `<button id="tpl-cancel-edit-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消编辑")}</button>` : ""}
              <button id="tpl-save-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : tModal.editingId ? t("保存修改") : t("+ 新增模板")}</button>
            </div>
          </div>
          ${tModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(tModal.error))}</div>` : ""}
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${tHtml("完成")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "notes-mobile") {
    const nm = modal;
    const notes = state.notes ?? [];
    const q = nm.query.trim().toLowerCase();
    const filtered = q
      ? notes.filter(
          (n) =>
            n.title.toLowerCase().includes(q) ||
            n.content.toLowerCase().includes(q) ||
            (n.tags ?? []).some((tg) => tg.toLowerCase().includes(q))
        )
      : notes;
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="ext-form-head">
            <div class="modal-title">${tHtml("全局笔记本 ({0})", notes.length)}</div>
            <button id="notes-new-btn" class="btn primary" type="button">${tHtml("+ 新建")}</button>
          </div>
          <label class="ai-note-toggle-row ${state.settings.aiNoteAccessEnabled ? "is-on" : ""}">
            <span class="ai-note-toggle-text">
              <strong>${tHtml("允许 AI 读写笔记本")}</strong>
              <small>${state.settings.aiNoteAccessEnabled ? tHtml("单聊与群聊 AI 可读取、新建或追加") : tHtml("关闭状态：AI 不会读取或修改笔记")}</small>
            </span>
            <input type="checkbox" class="setting-checkbox" data-ai-note-access-toggle="1" ${state.settings.aiNoteAccessEnabled ? "checked" : ""} />
          </label>
          <input id="notes-mobile-search-input" class="modal-input" placeholder="${tHtml("搜索笔记标题、正文或标签...")}" value="${escapeHtml(nm.query)}" />
          <div class="tpl-list">
            ${
              filtered.length === 0
                ? `<div class="modal-hint">${q ? t("未找到匹配的笔记") : t("暂无笔记")}</div>`
                : filtered
                    .map(
                      (n) => `
                  <div class="tpl-item" data-open-note-id="${escapeHtml(n.id)}" style="cursor:pointer;">
                    <div class="tpl-item-main">
                      <div class="tpl-item-head">
                        ${n.pinned ? `<span class="wx-note-pin">★</span>` : ""}
                        <span class="tpl-title">${escapeHtml(n.title)}</span>
                        <span class="wx-chat-time">${escapeHtml(formatShortTime(n.updatedAtMs))}</span>
                      </div>
                      <div class="tpl-preview">${escapeHtml(n.content.replace(/\s+/g, " ").trim().slice(0, 100))}</div>
                    </div>
                  </div>
                `
                    )
                    .join("")
            }
          </div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "note-editor") {
    const nModal = modal;
    const saving = Boolean(nModal.saving);
    const isNew = !nModal.noteId;
    const activeGrp = state.activeGroupId
      ? state.groupChats.find((g) => g.id === state.activeGroupId)
      : undefined;
    const canInsertChat =
      viewMode === "groups" ||
      (viewMode === "provider" && Boolean(state.activeAccount));
    const parsedTags = nModal.tagsDraft
      .split(/[,，、\n]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    const previewMetaHtml =
      parsedTags.length > 0 || nModal.sourceLabelDraft
        ? `<div class="sync-inline-row">${parsedTags
            .map((tg) => `<span class="note-tag-pill">#${escapeHtml(tg)}</span>`)
            .join("")}${
            nModal.sourceLabelDraft
              ? `<span class="group-provider-tag" title="${escapeHtml(nModal.sourceLabelDraft)}">${escapeHtml(nModal.sourceLabelDraft)}</span>`
              : ""
          }</div>`
        : "";
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card note-editor-card">
          <div class="ext-form-head">
            <div class="modal-title">${escapeHtml(
              nModal.previewMode
                ? nModal.titleDraft.trim() || t("未命名笔记")
                : isNew
                ? t("新建笔记")
                : t("编辑笔记")
            )}</div>
            <div class="note-editor-head-ops">
              <button id="note-pin-toggle-btn" class="mini-btn ${nModal.pinnedDraft ? "primary-text" : ""}" type="button" ${saving ? "disabled" : ""}>${nModal.pinnedDraft ? t("★ 已置顶") : t("☆ 置顶")}</button>
              <button id="note-preview-toggle-btn" class="mini-btn" type="button">${nModal.previewMode ? t("编辑模式") : t("Markdown 预览")}</button>
            </div>
          </div>
          ${
            nModal.previewMode
              ? `${previewMetaHtml}<div class="note-preview-box md-rendered">${renderMessageTextWithMentions(nModal.contentDraft || t("（暂无正文）"), [])}</div>`
              : `<input id="note-title-input" class="modal-input" maxlength="120" placeholder="${tHtml("笔记标题（留空将自动取正文首行）")}" value="${escapeHtml(nModal.titleDraft)}" ${saving ? "disabled" : ""} />
          <div class="sync-inline-row">
            <input id="note-tags-input" class="modal-input" maxlength="200" placeholder="${tHtml("标签（逗号分隔，如：方案, 待办）")}" value="${escapeHtml(nModal.tagsDraft)}" ${saving ? "disabled" : ""} />
            ${nModal.sourceLabelDraft ? `<span class="group-provider-tag" title="${escapeHtml(nModal.sourceLabelDraft)}">${escapeHtml(nModal.sourceLabelDraft)}</span>` : ""}
          </div>
          <textarea id="note-content-input" class="modal-textarea note-content-textarea" rows="10" maxlength="50000" placeholder="${tHtml("记录思路、要点或 AI 产出（支持 Markdown）…")}" ${saving ? "disabled" : ""}>${escapeHtml(nModal.contentDraft)}</textarea>`
          }
          ${nModal.error ? `<div id="modal-error-box" class="update-error-box" role="alert">${escapeHtml(tBackend(nModal.error))}</div>` : ""}
          <div class="note-linkage-row">
            <button id="note-copy-btn" class="mini-btn" type="button" ${!nModal.contentDraft.trim() ? "disabled" : ""}>${tHtml("复制正文")}</button>
            ${!isNew ? `<button id="note-export-md-btn" class="mini-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("导出 .md")}</button>` : ""}
            ${canInsertChat ? `<button id="note-insert-chat-btn" class="mini-btn primary-text" type="button" ${!nModal.contentDraft.trim() ? "disabled" : ""}>${tHtml("发给当前对话")}</button>` : ""}
            ${activeGrp && viewMode === "groups" ? `<button id="note-push-group-ctx-btn" class="mini-btn" type="button" ${saving || !nModal.contentDraft.trim() ? "disabled" : ""}>${tHtml("写入群共享上下文")}</button>` : ""}
            ${!isNew ? `<button id="note-delete-btn" class="mini-btn danger" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>` : ""}
          </div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button" ${saving ? "disabled" : ""}>${tHtml("取消")}</button>
            <button id="note-save-btn" class="btn primary" type="button" ${saving ? "disabled" : ""}>${saving ? t("保存中...") : t("保存笔记")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "note-picker") {
    const pModal = modal;
    const notes = state.notes ?? [];
    const q = pModal.query.trim().toLowerCase();
    const filtered = q
      ? notes.filter(
          (n) =>
            n.title.toLowerCase().includes(q) ||
            n.content.toLowerCase().includes(q) ||
            (n.tags ?? []).some((tg) => tg.toLowerCase().includes(q))
        )
      : notes;
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card group-knowledge-modal-card">
          <div class="modal-title">${tHtml("从笔记本引用内容")}</div>
          <input id="note-picker-search-input" class="modal-input" placeholder="${tHtml("搜索笔记标题或关键字...")}" value="${escapeHtml(pModal.query)}" />
          <div class="tpl-list">
            ${
              filtered.length === 0
                ? `<div class="modal-hint">${q ? t("未找到匹配的笔记") : t("暂无可引用笔记")}</div>`
                : filtered
                    .map(
                      (n) => `
                  <div class="tpl-item">
                    <div class="tpl-item-main">
                      <div class="tpl-item-head">
                        ${n.pinned ? `<span class="wx-note-pin">★</span>` : ""}
                        <span class="tpl-title">${escapeHtml(n.title)}</span>
                      </div>
                      <div class="tpl-preview">${escapeHtml(n.content.replace(/\s+/g, " ").trim().slice(0, 100))}</div>
                    </div>
                    <div class="tpl-item-ops">
                      <button class="mini-btn primary-text" data-pick-note-id="${escapeHtml(n.id)}" type="button">${tHtml("引用")}</button>
                    </div>
                  </div>
                `
                    )
                    .join("")
            }
          </div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "dashboard") {
    const dModal = modal;
    const enabledProvs = state.providers.filter((p) => p.enabled);
    const enabledSet = new Set(enabledProvs.map((p) => p.id));
    const provMap = new Map(enabledProvs.map((p) => [p.id, p]));
    const allAccs = state.accounts.filter((a) => enabledSet.has(a.providerId));
    const alerts = collectDashboardAlertItems(state);
    let availableCount = 0;
    let alertAccCount = 0;
    let expiringCookieCount = 0;

    for (const a of allAccs) {
      const pres = resolveAccountPresence(state, a);
      const err = findAccountPageError(state, a);
      const ck = formatCookieExpiry(a);
      if (a.authState === "authenticated" && !err && pres.state !== "limited") {
        availableCount += 1;
      } else {
        alertAccCount += 1;
      }
      if (ck && (ck.tone === "critical" || ck.tone === "expired")) {
        expiringCookieCount += 1;
      }
    }

    const filteredAccs = allAccs.filter((a) => {
      if (dModal.providerFilter !== "all" && a.providerId !== dModal.providerFilter) {
        return false;
      }
      const pres = resolveAccountPresence(state, a);
      const err = findAccountPageError(state, a);
      const ck = formatCookieExpiry(a);
      const hasIssue =
        a.authState !== "authenticated" ||
        Boolean(err) ||
        pres.state === "limited" ||
        (ck && (ck.tone === "critical" || ck.tone === "expired"));
      if (dModal.statusFilter === "alerts") return Boolean(hasIssue);
      if (dModal.statusFilter === "available") {
        return a.authState === "authenticated" && !err && pres.state !== "limited";
      }
      return true;
    });

    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card dashboard-modal-card">
          <div class="dash-head-row">
            <div>
              <div class="modal-title">${tHtml("额度与登录态总览看板")}</div>
              <div class="modal-desc">${tHtml("集中监控全平台账号额度、重置时间与 Cookie 有效期，异常状态支持一键切到最佳可用号。")}</div>
            </div>
            <button id="dash-refresh-all-btn" class="btn primary" type="button" ${dModal.refreshingAll ? "disabled" : ""}>${dModal.refreshingAll ? t("刷新中...") : t("刷新全部额度")}</button>
          </div>
          <div class="dash-kpi-grid">
            <div class="dash-kpi-card">
              <div class="dash-kpi-label">${tHtml("总账号")}</div>
              <div class="dash-kpi-val">${allAccs.length}</div>
            </div>
            <div class="dash-kpi-card ok">
              <div class="dash-kpi-label">${tHtml("可用账号")}</div>
              <div class="dash-kpi-val">${availableCount}</div>
            </div>
            <div class="dash-kpi-card ${alertAccCount > 0 ? "warn" : ""}">
              <div class="dash-kpi-label">${tHtml("限额 / 异常")}</div>
              <div class="dash-kpi-val">${alertAccCount}</div>
            </div>
            <div class="dash-kpi-card ${expiringCookieCount > 0 ? "danger" : ""}">
              <div class="dash-kpi-label">${tHtml("Cookie 临期/过期")}</div>
              <div class="dash-kpi-val">${expiringCookieCount}</div>
            </div>
          </div>
          ${
            alerts.length > 0
              ? `
                <div class="dash-alerts-box">
                  <div class="dash-alerts-title">${tHtml("需要关注的账号 ({0})", alerts.length)}</div>
                  <div class="dash-alerts-list">
                    ${alerts
                      .map(
                        (al) => `
                      <div class="dash-alert-item">
                        <div class="dash-alert-info">
                          <span class="wx-brand-tag">${escapeHtml(al.providerName)}</span>
                          <span class="dash-alert-alias">${escapeHtml(localizeAccountAlias(al.acc.alias))}</span>
                          <span class="dash-alert-msg">${escapeHtml(al.issueText)}</span>
                        </div>
                        <div class="dash-alert-ops">
                          ${
                            al.replacement
                              ? `<button class="btn mini-test-btn primary" data-dash-switch-provider="${escapeHtml(al.replacement.providerId)}" data-dash-switch-uuid="${escapeHtml(al.replacement.uuid)}" type="button">${tHtml("一键切至「{0}」", escapeHtml(localizeAccountAlias(al.replacement.alias)))}</button>`
                              : `<button class="btn mini-test-btn" data-dash-switch-provider="${escapeHtml(al.acc.providerId)}" data-dash-switch-uuid="${escapeHtml(al.acc.uuid)}" type="button">${tHtml("去处理")}</button>`
                          }
                          <button class="btn mini-test-btn danger-outline" data-provider-id="${escapeHtml(al.acc.providerId)}" data-remove-uuid="${escapeHtml(al.acc.uuid)}" type="button">${tHtml("移除")}</button>
                        </div>
                      </div>
                    `
                      )
                      .join("")}
                  </div>
                </div>
              `
              : ""
          }
          <div class="dash-filters-row">
            <div class="dash-filter-group">
              <button class="wx-tool-chip ${dModal.statusFilter === "all" ? "active" : ""}" data-dash-status="all" type="button">${tHtml("全部状态")}</button>
              <button class="wx-tool-chip ${dModal.statusFilter === "available" ? "active" : ""}" data-dash-status="available" type="button">${tHtml("仅可用")}</button>
              <button class="wx-tool-chip ${dModal.statusFilter === "alerts" ? "active" : ""}" data-dash-status="alerts" type="button">${tHtml("仅告警 ({0})", alerts.length)}</button>
            </div>
            <div class="dash-filter-group">
              <button class="wx-tool-chip ${dModal.providerFilter === "all" ? "active" : ""}" data-dash-provider="all" type="button">${tHtml("全平台")}</button>
              ${enabledProvs
                .map(
                  (p) =>
                    `<button class="wx-tool-chip ${dModal.providerFilter === p.id ? "active" : ""}" data-dash-provider="${escapeHtml(p.id)}" type="button">${escapeHtml(localizeProviderShortName(p))}</button>`
                )
                .join("")}
            </div>
          </div>
          <div class="dash-table-wrap">
            ${
              filteredAccs.length === 0
                ? `<div class="modal-hint">${tHtml("当前筛选条件下暂无账号。")}</div>`
                : `<table class="dash-table">
                    <thead>
                      <tr>
                        <th>${tHtml("平台 / 账号")}</th>
                        <th>${tHtml("登录态")}</th>
                        <th>${tHtml("额度 / 重置")}</th>
                        <th>${tHtml("Cookie 有效期")}</th>
                        <th>${tHtml("操作")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      ${filteredAccs
                        .map((acc) => {
                          const prov = provMap.get(acc.providerId);
                          const pres = resolveAccountPresence(state, acc);
                          const err = findAccountPageError(state, acc);
                          const ck = formatCookieExpiry(acc);
                          const statusTxt =
                            acc.authState === "logged_out"
                              ? t("已失效")
                              : err
                                ? t("状态异常")
                                : pres.state === "limited"
                                  ? t("已限额")
                                  : t("正常");
                          const statusCls =
                            acc.authState === "logged_out" || err
                              ? "err"
                              : pres.state === "limited"
                                ? "warn"
                                : "ok";
                          return `
                            <tr>
                              <td>
                                <div class="dash-acc-cell">
                                  <span class="wx-brand-tag">${escapeHtml(prov ? localizeProviderShortName(prov) : acc.providerId)}</span>
                                  <span>${escapeHtml(localizeAccountAlias(acc.alias))}</span>
                                </div>
                              </td>
                              <td><span class="dash-status-pill ${statusCls}">${escapeHtml(statusTxt)}</span></td>
                              <td>
                                <div>${escapeHtml(acc.quotaText ? tBackend(acc.quotaText) : pres.state === "limited" ? t("已耗尽") : "—")}</div>
                                ${pres.resetText ? `<div class="dash-sub-note">${tHtml("重置: {0}", escapeHtml(pres.resetText))}</div>` : ""}
                              </td>
                              <td><span class="dash-cookie-pill ${ck?.tone ?? "normal"}">${escapeHtml(ck?.shortText ?? (acc.authState === "logged_out" ? t("未登录") : t("有效/未知")))}</span></td>
                              <td>
                                <div class="dash-ops-cell">
                                  <button class="mini-btn" data-dash-switch-provider="${escapeHtml(acc.providerId)}" data-dash-switch-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("切换")}</button>
                                  <button class="mini-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除")}</button>
                                </div>
                              </td>
                            </tr>
                          `;
                        })
                        .join("")}
                    </tbody>
                  </table>`
            }
          </div>
          <div class="modal-footer">
            <button id="modal-cancel-btn" class="btn primary" type="button">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "cue-auth") {
    const cueModal = modal;
    const modalPid = cueModal.providerId ?? "cue";
    const fullscreenOverlay = isMobilePlatform(state.platform)
      ? "direct-fullscreen-overlay"
      : "";
    if (modalPid === "api" || modalPid === "cli") {
      const ext = (state.externalAgents ?? []).find((e) => e.id === cueModal.uuid);
      if (!ext) return "";
      return `
        <div class="${modalOverlayClass()} ${fullscreenOverlay}" role="dialog" aria-modal="true">
          ${renderExternalDirectStageCard(state, ext, true)}
        </div>
      `;
    }
    const acc = state.accounts.find(
      (a) => a.providerId === modalPid && a.uuid === cueModal.uuid
    );
    if (!acc) return "";
    const accProvider = state.providers.find((p) => p.id === acc.providerId) ?? provider;
    const directOverlay =
      acc.authState === "authenticated" ? fullscreenOverlay : "";
    return `
      <div class="${modalOverlayClass()} ${directOverlay}" role="dialog" aria-modal="true">
        ${renderNativeDirectStageCard(state, accProvider, acc, true)}
      </div>
    `;
  }
  if (modal.kind === "command-palette") {
    const q = modal.query.trim().toLowerCase();
    const items: Array<{ label: string; tag: string; action: string; payload?: string }> = [];
    for (const acc of state.accounts) {
      const prov = state.providers.find((p) => p.id === acc.providerId);
      const label = `${acc.alias || acc.uuid} (${prov?.shortName || acc.providerId})`;
      if (!q || label.toLowerCase().includes(q)) {
        items.push({
          label,
          tag: t("AI 账号"),
          action: "switch-account",
          payload: `${acc.providerId}::${acc.uuid}`,
        });
      }
    }
    for (const grp of state.groupChats) {
      if (!q || grp.name.toLowerCase().includes(q)) {
        items.push({ label: grp.name, tag: t("群聊"), action: "select-group", payload: grp.id });
      }
    }
    const quickCmds: Array<{ label: string; tag: string; action: string }> = [
      { label: t("打开外观与毛玻璃设置"), tag: t("设置"), action: "open-appearance" },
      { label: t("切换浅色 / 深色主题"), tag: t("主题"), action: "cycle-theme" },
      { label: t("加入 AI 交流群"), tag: t("社区"), action: "open-community" },
      { label: t("Token 赞助支持"), tag: t("赞赏"), action: "open-sponsor" },
    ];
    for (const qc of quickCmds) {
      if (!q || qc.label.toLowerCase().includes(q)) {
        items.push(qc);
      }
    }
    if (!isMobilePlatform(state.platform)) {
      const extCtx = buildDesktopExtensionContext(state);
      for (const ext of getDesktopExtensions()) {
        const extra = ext.commandPaletteItems?.(extCtx, q);
        if (extra?.length) items.push(...extra);
      }
    }
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card cmd-palette-card">
          <input id="cmd-palette-input" class="modal-input" placeholder="${tHtml("搜索账号、群聊或快捷命令...")}" value="${escapeHtml(modal.query)}" autocomplete="off" />
          <div class="cmd-palette-list">
            ${
              items.length === 0
                ? `<div class="modal-hint" style="padding:14px;text-align:center;">${tHtml("没有匹配的账号或命令")}</div>`
                : items
                    .slice(0, 24)
                    .map(
                      (it) => `
                        <button class="cmd-palette-item" data-cmd-action="${escapeHtml(it.action)}" data-cmd-payload="${escapeHtml(it.payload ?? "")}" type="button">
                          <span>${escapeHtml(it.label)}</span>
                          <span class="cmd-palette-tag">${escapeHtml(it.tag)}</span>
                        </button>
                      `
                    )
                    .join("")
            }
          </div>
          <div class="modal-footer" style="margin-top:0;">
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("关闭 (Esc)")}</button>
          </div>
        </div>
      </div>
    `;
  }
  if (modal.kind === "media-preview") {
    const mp = modal;
    const readyUrl = mp.loadedBlobUrl || (mp.localPath ? mediaObjectUrlCache.get(mp.localPath) : "") || mp.url;
    const isPdf =
      (mp.mimeType || "").toLowerCase().includes("pdf") ||
      mp.name.toLowerCase().endsWith(".pdf");
    const previewText = mp.loadedText ?? mp.textPreview ?? "";
    let bodyHtml = "";
    if (isPdf) {
      if (mp.pdfPages && mp.pdfPages.length > 0) {
        const total = mp.pdfPageCount ?? mp.pdfPages.length;
        const pageImgs = mp.pdfPages
          .map(
            (pageUrl, idx) => `
              <div class="media-preview-pdf-page">
                <img class="media-preview-pdf-page-img" src="${escapeHtml(pageUrl)}" alt="${escapeHtml(mp.name)} #${idx + 1}" />
                <div class="media-preview-pdf-page-num">${idx + 1} / ${total}</div>
              </div>
            `
          )
          .join("");
        const truncHint =
          total > mp.pdfPages.length
            ? `<div class="modal-hint">${tHtml("已渲染前 {0} 页（共 {1} 页），完整内容请保存到下载后查看。", mp.pdfPages.length, total)}</div>`
            : "";
        bodyHtml = `<div class="media-preview-pdf-list">${pageImgs}${truncHint}</div>`;
      } else if (mp.loading) {
        bodyHtml = `<div class="modal-hint">${tHtml("正在渲染 PDF 预览…")}</div>`;
      } else if (mp.error) {
        bodyHtml = `<div class="update-error-box" role="alert">${escapeHtml(tBackend(mp.error))}</div>`;
      } else if (previewText) {
        bodyHtml = `<pre class="media-preview-text">${escapeHtml(previewText)}</pre>`;
      } else {
        bodyHtml = `<div class="modal-hint">${tHtml("无法加载 PDF 预览，可保存到下载目录打开。")}</div>`;
      }
    } else if (mp.loading && !previewText && !readyUrl) {
      bodyHtml = `<div class="modal-hint">${tHtml("正在加载预览内容…")}</div>`;
    } else if (mp.error && !previewText) {
      bodyHtml = `<div class="update-error-box" role="alert">${escapeHtml(tBackend(mp.error))}</div>`;
    } else if (mp.mediaKind === "image") {
      bodyHtml = `<img class="media-preview-img" src="${escapeHtml(readyUrl)}" alt="${escapeHtml(mp.name)}" />`;
    } else if (mp.mediaKind === "video") {
      bodyHtml = `<video class="media-preview-video" src="${escapeHtml(readyUrl)}" controls autoplay></video>`;
    } else if (previewText) {
      bodyHtml = `<pre class="media-preview-text">${escapeHtml(previewText)}</pre>`;
    } else {
      bodyHtml = `<div class="modal-hint">${tHtml("当前格式暂不支持内置全文预览，可保存到下载目录打开。")}</div>`;
    }
    return `
      <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
        <div class="modal-card media-preview-modal-card">
          <div class="modal-title">${escapeHtml(mp.name)}</div>
          <div class="media-preview-stage">${bodyHtml}</div>
          <div class="modal-footer">
            ${previewText ? `<button id="media-preview-copy-btn" class="btn" type="button">${tHtml("复制全文")}</button>` : ""}
            ${mp.localPath ? `<button class="btn primary" data-media-save-cache="${escapeHtml(mp.localPath)}" data-media-save-name="${escapeHtml(mp.name)}" type="button">${tHtml("保存到下载")}</button>` : ""}
            ${!mp.localPath && isSafeExternalHttpUrl(mp.url) ? `<a class="btn primary" href="${escapeHtml(mp.url)}" target="_blank" rel="noopener noreferrer">${tHtml("打开原链接")}</a>` : ""}
            <button id="modal-cancel-btn" class="btn" type="button">${tHtml("关闭")}</button>
          </div>
        </div>
      </div>
    `;
  }
  return `
    <div class="${modalOverlayClass()}" role="dialog" aria-modal="true">
      <div class="modal-card">
        <div class="modal-title">${tHtml("移除「{0}」", escapeHtml(modal.account.alias))}</div>
        <div class="modal-desc">${tHtml("将关闭该视图并彻底清除本机独立浏览资料（Cookie 与存储）。云端账号及历史对话仍由官方保留。")}</div>
        <div class="modal-footer">
          <button id="modal-cancel-btn" class="btn" type="button">${tHtml("取消")}</button>
          <button id="modal-confirm-btn" class="btn danger" type="button">${tHtml("确认移除")}</button>
        </div>
      </div>
    </div>
  `;
}

function renderAccountRowHtml(
  state: ManagerSnapshot,
  acc: AccountRecord,
  idx: number,
  totalCount: number,
  isMobile: boolean,
  canReorder: boolean,
  supportsProxy: boolean,
  supportsCookieCopy: boolean
): string {
  const switchingKey = effectiveSwitchingKey(state);
  const switching = isSameKey(switchingKey, acc);
  const active = !switching && isSameKey(state.activeAccount, acc);
  const avatarText = computeAvatarText(acc);
  const isLoggedOut = acc.authState === "logged_out";
  const pageError = isLoggedOut ? null : findAccountPageError(state, acc);
  const hasPageError = Boolean(pageError);
  const hasDetail = !isLoggedOut && !hasPageError && Boolean(acc.quotaDetail);
  const cookieInfo = isLoggedOut || hasPageError ? null : formatCookieExpiry(acc);

  const quotaState =
    isLoggedOut || hasPageError
      ? { status: "normal" as QuotaStatus, label: "", extraDepleted: false }
      : resolveQuotaState(acc);
  const {
    status: alertStatus,
    label: alertLabel,
    extraDepleted,
  } = quotaState;

  const isMac = navigator.userAgent.includes("Mac");
  const shortcutHint =
    !isMobile && idx < 9
      ? `<span class="shortcut-pill" title="${tHtml("快捷切号")}">${isMac ? "⌘" : "^"}${idx + 1}</span>`
      : "";
  const boundPool = acc.proxyPoolId
    ? (state.proxyPools ?? []).find((p) => p.id === acc.proxyPoolId)
    : undefined;
  const hasConfiguredProxy = Boolean(boundPool || acc.proxyUrl);
  const health = proxyHealthMap.get(proxyHealthKey(acc.providerId, acc.uuid));
  let proxyBadgeHtml = "";
  if (supportsProxy) {
    if (!hasConfiguredProxy) {
      proxyBadgeHtml = `<span class="proxy-status-icon is-system" title="${tHtml("未配置独立代理（使用系统网络）")}">${ICON_PROXY_STATUS}</span>`;
    } else if (!health) {
      const label = boundPool ? t("代理池「{0}」检测中…", boundPool.name) : t("独立代理检测中… ({0})", acc.proxyUrl);
      proxyBadgeHtml = `<span class="proxy-status-icon is-pending" title="${escapeHtml(label)}">${ICON_PROXY_STATUS}</span>`;
    } else if (health.ok) {
      const msText = typeof health.latencyMs === "number" ? `${health.latencyMs}ms` : t("已连通");
      const label = boundPool
        ? `${health.message}`
        : t("代理正常 · {0} ({1})", msText, acc.proxyUrl);
      proxyBadgeHtml = `<span class="proxy-status-icon is-ok" title="${escapeHtml(label)}">${ICON_PROXY_STATUS}</span>`;
    } else {
      const label = boundPool ? health.message : t("代理异常 · {0} ({1})", health.message, acc.proxyUrl);
      proxyBadgeHtml = `<span class="proxy-status-icon is-err" title="${escapeHtml(label)}">${ICON_PROXY_STATUS}</span>`;
    }
  }
  const shortTimezone = acc.timezone ? (acc.timezone.split("/").pop() ?? acc.timezone) : "";
  const timezoneBadgeHtml = acc.timezone
    ? `<span class="proxy-pill tz-pill" title="${tHtml("时区：{0}", escapeHtml(acc.timezone))}">${escapeHtml(shortTimezone)}</span>`
    : "";
  const alertBadgeHtml = switching
    ? `<span class="loading-status-badge">${tHtml("加载中…")}</span>`
    : isLoggedOut
      ? `<span class="auth-status-badge">${tHtml("未登录")}</span>`
      : hasPageError
        ? `<span class="auth-status-badge error">${tHtml("状态异常")}</span>`
        : alertStatus !== "normal"
          ? `<span class="quota-warning-badge ${alertStatus}">${alertLabel}</span>`
          : "";

  let compactSubHtml = "";
  if (switching && !hasDetail && !hasPageError) {
    compactSubHtml = `<div class="account-sub loading-text"><span class="quota-label-text">${tHtml("正在加载…")}</span></div>`;
  } else if (isLoggedOut) {
    const loginHint = active
      ? isMobile
        ? t("登录已失效，点击进入重新登录")
        : t("登录已失效，请在右侧重新登录")
      : acc.autoAlias
        ? t("尚未登录，点击前往登录")
        : t("登录已失效，点击重新登录");
    compactSubHtml = `<div class="account-sub auth-logged-out"><span class="auth-dot-inline"></span><span class="quota-label-text">${loginHint}</span></div>`;
  } else if (hasPageError) {
    compactSubHtml = `<div class="account-sub auth-page-error"><span class="auth-dot-inline error"></span><span class="quota-label-text">${escapeHtml(tBackend(pageError!))}</span><button class="inline-relogin-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-relogin-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("清理重登")}</button></div>`;
  } else if (!hasDetail) {
    const fallbackLabel = acc.autoAlias
      ? t("登录后自动同步额度")
      : t("正在同步额度明细…");
    const quotaLabel = acc.quotaText ? tBackend(acc.quotaText) : fallbackLabel;
    const isEmpty =
      acc.quotaPercent === 0 || Boolean(acc.quotaText?.includes("用尽"));
    const isLow =
      !isEmpty &&
      ((typeof acc.quotaPercent === "number" && acc.quotaPercent <= 20) ||
        Boolean(acc.quotaText?.includes("偏低")));
    const subClass = isEmpty
      ? "account-sub quota-empty"
      : isLow
        ? "account-sub quota-low"
        : "account-sub";
    const barHtml =
      typeof acc.quotaPercent === "number"
        ? `<span class="mini-quota-track"><span class="mini-quota-fill ${isEmpty ? "empty" : isLow ? "low" : ""}" style="width:${Math.max(0, Math.min(100, acc.quotaPercent))}%"></span></span>`
        : "";
    compactSubHtml = `<div class="${subClass}">${barHtml}<span class="quota-label-text">${escapeHtml(quotaLabel)}</span></div>`;
  }

  const rowClass = [
    "account-row",
    hasDetail ? "has-detail" : "",
    active ? "active" : "",
    switching ? "switching" : "",
    isLoggedOut ? "logged-out" : "",
    hasPageError ? "has-page-error" : "",
    alertStatus !== "normal" ? `alert-${alertStatus}` : "",
  ]
    .filter(Boolean)
    .join(" ");

  const avatarClass = [
    "avatar",
    acc.autoAlias ? "pending-identity" : acc.providerId,
  ].join(" ");

  const resolvedAvatarUrl = resolveAccountAvatarUrl(acc);
  const avatarNodeHtml = resolvedAvatarUrl
    ? `<div class="avatar has-photo"><img src="${escapeHtml(resolvedAvatarUrl)}" class="avatar-photo" alt="" draggable="false" /></div>`
    : `<div class="${avatarClass}">${escapeHtml(avatarText)}</div>`;

  const showManualAliasHint =
    !isLoggedOut &&
    !hasPageError &&
    acc.authState === "authenticated" &&
    acc.autoAlias &&
    acc.alias === "已登录账号";

  return `
    <div class="${rowClass}" data-provider-id="${escapeHtml(acc.providerId)}" data-switch-uuid="${escapeHtml(acc.uuid)}" ${!isMobile && canReorder ? `draggable="true"` : ""}>
      <div class="account-header">
        <div class="avatar-wrap">
          ${avatarNodeHtml}
          ${switching ? `<span class="avatar-spinner"></span>` : ""}
          ${active ? `<span class="status-dot ${isLoggedOut ? "offline" : hasPageError ? "error" : ""}"></span>` : ""}
        </div>
        <div class="account-meta">
          <div class="account-alias-row">
            <span class="account-alias" title="${escapeHtml(localizeAccountAlias(acc.alias))}">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
            ${proxyBadgeHtml}
            ${(acc.providerId === "hark" || acc.providerId === "muse" || acc.providerId === "dot") && acc.lightweightChat ? `<span class="proxy-badge lightweight-pill" title="${tHtml("已开启原生轻量单聊")}">${tHtml("轻量")}</span>` : ""}
            ${shortcutHint}
            ${timezoneBadgeHtml}
            ${alertBadgeHtml}
          </div>
          ${showManualAliasHint ? `<div class="alias-manual-hint"><span>${tHtml("未获取到邮箱")}</span><button class="inline-rename-link" data-provider-id="${escapeHtml(acc.providerId)}" data-rename-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("手动改名")}</button></div>` : ""}
          ${compactSubHtml}
          ${!hasDetail && !isLoggedOut && !hasPageError && !switching && cookieInfo ? `<div class="cookie-expiry-line inline ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.tooltip)}"><span class="cookie-expiry-dot"></span><span>${escapeHtml(cookieInfo.shortText)}</span></div>` : ""}
        </div>
        <div class="row-ops">
          ${canReorder ? `
            <div class="reorder-stack">
              <button class="reorder-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-move-uuid="${escapeHtml(acc.uuid)}" data-move-dir="up" title="${tHtml("上移")}" aria-label="${tHtml("上移")}" type="button" ${idx === 0 ? "disabled" : ""}>▲</button>
              <button class="reorder-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-move-uuid="${escapeHtml(acc.uuid)}" data-move-dir="down" title="${tHtml("下移")}" aria-label="${tHtml("下移")}" type="button" ${idx === totalCount - 1 ? "disabled" : ""}>▼</button>
            </div>
          ` : ""}
          ${!isMobile ? `
            <button class="action-icon-btn ${switching ? "spinning" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-reload-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("强制刷新页面")}" type="button" ${switching ? "disabled" : ""}>${ICON_REFRESH}</button>
          ` : ""}
          ${(acc.providerId === "hark" || acc.providerId === "muse") && (acc.authState === "authenticated" || acc.lightweightChat) ? `
            <button class="action-icon-btn lightweight-toggle-btn ${acc.lightweightChat ? "active" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-toggle-lightweight-uuid="${escapeHtml(acc.uuid)}" data-lightweight-enabled="${acc.lightweightChat ? "1" : "0"}" title="${acc.lightweightChat ? t("当前为原生轻量单聊，点击切回网页端") : t("开启原生轻量单聊（省内存防遮挡）")}" aria-label="${tHtml("切换原生轻量单聊")}" type="button">${ICON_BOLT}</button>
          ` : ""}
          ${supportsCookieCopy ? `
            <button class="action-icon-btn copy-cookie-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-copy-cookie-uuid="${escapeHtml(acc.uuid)}" data-copy-label="${tHtml("复制 Cookie")}" aria-label="${tHtml("复制 Cookie")}" type="button">
              <span class="copy-cookie-icon" aria-hidden="true"></span>
            </button>
          ` : ""}
          <button class="action-icon-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-rename-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("账号设置")}" type="button">${ICON_EDIT}</button>
          <button class="action-icon-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("从本机移除")}" type="button">${ICON_TRASH}</button>
          ${isMobile && canReorder ? `<button class="mob-drag-handle" data-mob-drag-provider="${escapeHtml(acc.providerId)}" data-mob-drag-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("长按拖动排序")}" aria-label="${tHtml("长按拖动排序")}" type="button">${ICON_GRIP_SIX}</button>` : ""}
        </div>
      </div>
      ${!isLoggedOut && !hasPageError && acc.quotaDetail ? renderQuotaDetailPanel(acc.quotaDetail, alertStatus, extraDepleted) : ""}
      ${hasDetail && cookieInfo ? `<div class="cookie-expiry-line ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.tooltip)}"><span class="cookie-expiry-dot"></span><span>${escapeHtml(cookieInfo.shortText)}</span></div>` : ""}
    </div>
  `;
}

function renderConflictsHtml(state: ManagerSnapshot): string {
  return state.conflicts
    .map(
      (c) => `
      <div class="conflict-box">
        <div>${tHtml("检测到 UUID 归属冲突（{0}…），请选择保留归属服务：", escapeHtml(c.uuid.slice(0, 8)))}</div>
        <div class="conflict-actions">
          ${c.providers
            .map(
              (pid) =>
                `<button class="mini-btn" data-resolve-uuid="${escapeHtml(c.uuid)}" data-resolve-provider="${escapeHtml(pid)}" type="button">${tHtml("归属 {0}", escapeHtml(pid.toUpperCase()))}</button>`
            )
            .join("")}
        </div>
      </div>
    `
    )
    .join("");
}

function renderMobileQuickMenu(state: ManagerSnapshot): string {
  if (!mobileQuickMenuOpen) return "";
  const enabledProviders = state.providers.filter((p) => p.enabled);
  return `
    <div id="mobile-quick-backdrop" class="mobile-quick-backdrop"></div>
    <div class="mobile-quick-menu" role="menu">
      <button class="mobile-quick-item" data-quick-action="create-group" type="button">${ICON_GROUP}<span>${tHtml("发起群聊")}</span></button>
      ${enabledProviders
        .map((p) => {
          const unsupported = isUnsupportedProvider(p);
          return `<button class="mobile-quick-item ${unsupported ? "is-unsupported" : ""}" data-quick-add-provider="${escapeHtml(p.id)}" ${unsupported ? `title="${tHtml("暂未支持")}" disabled aria-disabled="true"` : ""} type="button">${renderProviderLogo(p, "mobile-quick-logo")}<span>${tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(p)))}</span></button>`;
        })
        .join("")}
      <button class="mobile-quick-item" data-quick-action="external" type="button">${ICON_USER_PLUS}<span>${tHtml("API / CLI 成员")}</span></button>
      <button class="mobile-quick-item" data-quick-action="sync" type="button">${ICON_SYNC}<span>${tHtml("多端加密同步")}</span></button>
    </div>
  `;
}

function renderMobileMessagesTab(state: ManagerSnapshot): string {
  const conflictsHtml = renderConflictsHtml(state);
  const q = mobileMessagesQuery.trim().toLowerCase();
  const effectiveFilter = resolveEffectiveChatFilter(buildChatPlatformFilterPills(state));
  const providerMap = new Map(state.providers.map((p) => [p.id, p]));
  const directChatMap = new Map(
    (state.cueDirectChats ?? []).map((c) => [`${c.providerId ?? "cue"}:${c.accountUuid}`, c])
  );

  type ImEntry = {
    id: string;
    pinned: boolean;
    orderRank: number;
    timeMs: number;
    activityMs: number;
    html: string;
  };
  const entries: ImEntry[] = [];
  const canDragMobChatRow = (isPinned: boolean) =>
    !q && state.conflicts.length === 0 && (isPinned || desktopChatSortMode === "manual");

  if (effectiveFilter === "all" || effectiveFilter === "group") {
    for (const g of state.groupChats) {
    const memberNames = g.members
      .map((m) => resolveMemberMeta(state, m).alias)
      .filter(Boolean)
      .join(" ");
    if (
      q &&
      !g.name.toLowerCase().includes(q) &&
      !memberNames.toLowerCase().includes(q)
    ) {
      continue;
    }
    const active = state.activeGroupId === g.id && viewMode === "groups";
    const hasNeedsAuth = groupHasNeedsAuth(g);
    const isStreaming = g.messages.some(
      (m) => m.status === "queued" || m.status === "sending" || m.status === "streaming"
    );
    const lastMsg = g.messages[g.messages.length - 1];
    const lastSenderName = lastMsg ? resolveGroupMessageSenderName(state, lastMsg) : "";
    const preview = lastMsg
      ? lastMsg.status === "needs_auth"
        ? t("[待授权] {0}", lastSenderName)
        : lastMsg.role === "user"
          ? t("我: {0}", lastMsg.content)
          : lastMsg.status === "queued"
            ? t("{0}: 排队等待回复…", lastSenderName)
            : lastMsg.content
              ? `${lastSenderName}: ${lastMsg.content}`
              : lastMsg.media && lastMsg.media.length > 0
                ? t("{0}: [附件 {1}]", lastSenderName, lastMsg.media.length)
                : t("{0} 正在回复…", lastSenderName)
      : t("{0} 位成员 · 点击开始群聊", g.members.length);
    const timeText = lastMsg ? formatShortTime(lastMsg.createdAtMs) : "";
    const unread = getUnreadCount(unreadKeyForGroup(g.id));
    const id = `group:${g.id}`;
    const pinned = desktopPinnedIds.has(id);
    const activityMs = lastMsg?.createdAtMs ?? 0;

    entries.push({
      id,
      pinned,
      orderRank: 0,
      timeMs: lastMsg?.createdAtMs ?? g.createdAtMs,
      activityMs,
      html: `
        <div class="wx-chat-row wx-mob-chat-row ${active ? "active" : ""} ${pinned ? "pinned" : ""}" data-select-group-id="${escapeHtml(g.id)}" data-chat-entry-id="${escapeHtml(id)}" data-chat-pinned="${pinned ? "1" : "0"}">
          <div class="wx-chat-avatar wx-group-avatar-wrap">
            ${renderGroupAvatarGrid(state, g)}
            ${unread > 0 ? renderUnreadBadgeHtml(unread) : hasNeedsAuth ? `<span class="wx-presence-dot offline" title="${tHtml("部分成员需重新认证")}">!</span>` : ""}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(g.name)}</span>
              <span class="wx-brand-tag group">${tHtml("群({0})", g.members.length)}</span>
              ${isStreaming ? `<span class="loading-status-badge">${tHtml("回复中")}</span>` : ""}
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview ${hasNeedsAuth ? "warn" : ""}">${escapeHtml(preview)}</span>
              <button class="wx-pin-btn ${pinned ? "pinned" : ""}" data-desktop-pin-id="${escapeHtml(id)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${pinned ? t("已置顶") : t("置顶")}</button>
            </div>
          </div>
          ${canDragMobChatRow(pinned) ? `<button class="mob-drag-handle" data-mob-chat-drag-id="${escapeHtml(id)}" data-mob-chat-pinned="${pinned ? "1" : "0"}" title="${tHtml("长按拖动排序")}" aria-label="${tHtml("长按拖动排序")}" type="button">${ICON_GRIP_SIX}</button>` : ""}
        </div>
      `,
    });
  }
  }

  for (const prov of state.providers) {
    if (!prov.enabled) continue;
    if (effectiveFilter !== "all" && effectiveFilter !== prov.id) continue;
    const provAccs = state.accounts.filter((a) => a.providerId === prov.id);
    for (const acc of provAccs) {
    if (
      q &&
      !acc.alias.toLowerCase().includes(q) &&
      !prov.name.toLowerCase().includes(q) &&
      !prov.shortName.toLowerCase().includes(q) &&
      !(acc.quotaText ?? "").toLowerCase().includes(q)
    ) {
      continue;
    }
    const directChat = directChatMap.get(`${acc.providerId}:${acc.uuid}`);
    const lastMsg = directChat?.messages[directChat.messages.length - 1];
    const active = viewMode === "provider" && isSameKey(state.activeAccount, acc);
    const switching = isSameKey(effectiveSwitchingKey(state), acc);
    const lightweight = usesNativeDirectStage(acc);
    const presence = resolveAccountPresence(state, acc);
    const quotaState = resolveQuotaState(acc);
    const pageError = findAccountPageError(state, acc);
    const isAlertSub = presence.state === "offline" || presence.state === "limited";
    const sidebarQuota = buildSidebarQuotaSummary(acc, presence, quotaState);
    let preview = lightweight ? t("⚡ 轻量原生对话") : t("网页隔离会话");
    if (presence.state === "offline") {
      preview = pageError ? tBackend(pageError) : t("登录态失效，请重登");
    } else if (presence.state === "limited" && !lastMsg) {
      preview = t("已限额{0}", presence.resetText ? ` · ${presence.resetText}` : "");
    } else if (lastMsg) {
      preview =
        lastMsg.role === "user"
          ? t("我: {0}", lastMsg.content)
          : lastMsg.content.trim() ||
            (lastMsg.media && lastMsg.media.length > 0
              ? t("[附件 {0}]", lastMsg.media.length)
              : lastMsg.status === "error"
                ? t("[失败] {0}", lastMsg.error ? tBackend(lastMsg.error) : t("发送失败"))
                : t("正在回复…"));
    } else if (!sidebarQuota && acc.quotaText) {
      preview = tBackend(acc.quotaText);
    } else if (sidebarQuota) {
      preview = lightweight ? t("点击开始对话") : t("点击打开会话");
    }

    const timeText = lastMsg ? formatShortTime(lastMsg.createdAtMs) : "";
    const unread = getUnreadCount(unreadKeyForAccount(acc.providerId, acc.uuid));
    const id = `acc:${acc.providerId}:${acc.uuid}`;
    const pinned = desktopPinnedIds.has(id);
    const activityMs = lastMsg?.createdAtMs ?? 0;

    entries.push({
      id,
      pinned,
      orderRank: 1,
      timeMs: lastMsg?.createdAtMs ?? acc.createdAtMs,
      activityMs,
      html: `
        <div class="wx-chat-row wx-mob-chat-row ${active ? "active" : ""} ${pinned ? "pinned" : ""} ${switching ? "switching" : ""} ${presence.state === "limited" ? "is-limited" : ""}" data-provider-id="${escapeHtml(acc.providerId)}" data-switch-uuid="${escapeHtml(acc.uuid)}" data-chat-entry-id="${escapeHtml(id)}" data-chat-pinned="${pinned ? "1" : "0"}">
          <div class="wx-chat-avatar ${isAlertSub ? "warn" : ""}">
            ${(() => {
              const av = resolveAccountAvatarUrl(acc);
              return av ? `<img src="${escapeHtml(av)}" alt="" class="wx-avatar-img" draggable="false" />` : `<span>${escapeHtml(computeAvatarText(acc))}</span>`;
            })()}
            <span class="wx-micro-badge">${renderProviderLogo(prov, "wx-micro-logo")}</span>
            ${unread > 0 ? renderUnreadBadgeHtml(unread) : renderPresencePip(presence)}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(localizeAccountAlias(acc.alias))}</span>
              <span class="wx-brand-tag ${lightweight ? "proto" : "web"}">${escapeHtml(localizeProviderShortName(prov))}${lightweight ? t(" ⚡协议") : t(" · 网页")}</span>
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview ${presence.state === "limited" ? "limited" : isAlertSub ? "warn" : ""}">${escapeHtml(preview)}</span>
              <span class="wx-chat-sub-ops">
                <button class="wx-pin-btn ${pinned ? "pinned" : ""}" data-desktop-pin-id="${escapeHtml(id)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${pinned ? t("已置顶") : t("置顶")}</button>
                ${
                  presence.state === "offline"
                    ? `<button class="wx-mob-del-btn" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" title="${tHtml("移除该账号")}" type="button">${ICON_TRASH}</button>`
                    : ""
                }
              </span>
            </div>
            ${renderSidebarQuotaStrip(acc, sidebarQuota)}
          </div>
          ${canDragMobChatRow(pinned) ? `<button class="mob-drag-handle" data-mob-chat-drag-id="${escapeHtml(id)}" data-mob-chat-pinned="${pinned ? "1" : "0"}" title="${tHtml("长按拖动排序")}" aria-label="${tHtml("长按拖动排序")}" type="button">${ICON_GRIP_SIX}</button>` : ""}
        </div>
      `,
    });
    }
  }

  for (const ext of state.externalAgents ?? []) {
    if (effectiveFilter !== "all" && effectiveFilter !== "external") continue;
    const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
    if (
      q &&
      !ext.name.toLowerCase().includes(q) &&
      !(ext.model ?? "").toLowerCase().includes(q) &&
      !(ext.command ?? "").toLowerCase().includes(q)
    ) {
      continue;
    }
    const directChat = directChatMap.get(`${pid}:${ext.id}`);
    const lastMsg = directChat?.messages[directChat.messages.length - 1];
    const unread = getUnreadCount(unreadKeyForAccount(pid, ext.id));
    const preview = lastMsg
      ? lastMsg.role === "user"
        ? t("我: {0}", lastMsg.content)
        : lastMsg.content.trim() ||
          (lastMsg.status === "error" ? t("[失败] {0}", lastMsg.error ?? t("发送失败")) : t("正在回复…"))
      : ext.kind === "openai_api"
        ? ext.model || ext.baseUrl || "OpenAI API"
        : `${ext.command} ${ext.args.join(" ")}`.trim() || t("本地 CLI");
    const timeText = lastMsg ? formatShortTime(lastMsg.createdAtMs) : "";
    const id = `ext:${pid}:${ext.id}`;
    const pinned = desktopPinnedIds.has(id);
    const activityMs = lastMsg?.createdAtMs ?? 0;

    entries.push({
      id,
      pinned,
      orderRank: 2,
      timeMs: lastMsg?.createdAtMs ?? ext.createdAtMs,
      activityMs,
      html: `
        <div class="wx-chat-row wx-mob-chat-row ${pinned ? "pinned" : ""}" data-mobile-ext-chat-id="${escapeHtml(ext.id)}" data-chat-entry-id="${escapeHtml(id)}" data-chat-pinned="${pinned ? "1" : "0"}">
          <div class="wx-chat-avatar wx-ext-avatar">
            <span>${escapeHtml(Array.from(ext.name.trim())[0] || "A")}</span>
            ${renderUnreadBadgeHtml(unread)}
          </div>
          <div class="wx-chat-body">
            <div class="wx-chat-top">
              <span class="wx-chat-name">${escapeHtml(ext.name)}</span>
              <span class="wx-brand-tag ext">${ext.kind === "openai_api" ? "API" : "CLI"}</span>
              ${renderExternalAgentLocationBadges(state, ext)}
              ${timeText ? `<span class="wx-chat-time">${escapeHtml(timeText)}</span>` : ""}
            </div>
            <div class="wx-chat-sub">
              <span class="wx-chat-preview">${escapeHtml(preview)}</span>
              <button class="wx-pin-btn ${pinned ? "pinned" : ""}" data-desktop-pin-id="${escapeHtml(id)}" title="${pinned ? t("取消置顶") : t("置顶会话")}" type="button">${pinned ? t("已置顶") : t("置顶")}</button>
            </div>
          </div>
          ${canDragMobChatRow(pinned) ? `<button class="mob-drag-handle" data-mob-chat-drag-id="${escapeHtml(id)}" data-mob-chat-pinned="${pinned ? "1" : "0"}" title="${tHtml("长按拖动排序")}" aria-label="${tHtml("长按拖动排序")}" type="button">${ICON_GRIP_SIX}</button>` : ""}
        </div>
      `,
    });
  }

  sortChatEntries(entries);

  const mobSearchHits = q
    ? searchAllMessages(state, mobileMessagesQuery).filter((h) =>
        matchesChatFilterForHit(h, effectiveFilter)
      )
    : [];
  const mobHitsHtml =
    mobSearchHits.length > 0
      ? `
        <div class="wx-search-hits-section">
          <div class="wx-search-hits-title">${tHtml("聊天记录 ({0})", mobSearchHits.length)}</div>
          ${mobSearchHits
            .map((h) => {
              const attrs =
                h.kind === "group"
                  ? `data-jump-hit-group="${escapeHtml(h.groupId!)}" data-jump-msg-id="${escapeHtml(h.msgId)}"`
                  : `data-jump-hit-provider="${escapeHtml(h.providerId!)}" data-jump-hit-uuid="${escapeHtml(h.accountUuid!)}" data-jump-hit-topic="${escapeHtml(h.topicId ?? "")}" data-jump-msg-id="${escapeHtml(h.msgId)}"`;
              return `
                <button class="wx-search-hit-row" ${attrs} type="button">
                  <div class="wx-search-hit-top">
                    <span class="wx-search-hit-name">${escapeHtml(h.title)}</span>
                    <span class="wx-brand-tag">${escapeHtml(h.badge)}</span>
                    <span class="wx-chat-time">${escapeHtml(formatShortTime(h.createdAtMs))}</span>
                  </div>
                  <div class="wx-search-hit-snippet">${escapeHtml(h.snippet)}</div>
                </button>
              `;
            })
            .join("")}
        </div>
      `
      : "";

  const bodyHtml =
    entries.length === 0 && mobSearchHits.length === 0
      ? effectiveFilter !== "all"
        ? (() => {
            const filterProv = providerMap.get(effectiveFilter);
            return `
        <div class="empty-list">
          <div class="empty-icon-circle">${ICON_GROUP}</div>
          <div>${tHtml("当前分类下暂无匹配会话")}</div>
          <div>${q ? t("尝试切换为全部或更换关键词") : t("点击下方按钮切回全部会话")}</div>
          <div class="im-empty-actions">
            ${filterProv && filterProv.enabled && !isUnsupportedProvider(filterProv) ? `<button class="btn primary" data-quick-add-provider="${escapeHtml(filterProv.id)}" type="button">${tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(filterProv)))}</button>` : ""}
            <button class="btn ${filterProv && filterProv.enabled && !isUnsupportedProvider(filterProv) ? "" : "primary"}" data-chat-filter="all" type="button">${tHtml("查看全部会话")}</button>
          </div>
        </div>
      `;
          })()
        : `
        <div class="empty-list">
          <div class="empty-icon-circle">${ICON_GROUP}</div>
          <div>${q ? t("未找到匹配的对话或聊天记录") : t("暂无对话与账号")}</div>
          <div>${q ? t("换个关键词试试") : t("点击右上角 + 新增 AI 账号或发起多账号群聊")}</div>
          <div class="im-empty-actions">
            <button id="mobile-goto-contacts-btn" class="btn" type="button">${tHtml("前往联系人")}</button>
            <button id="create-group-btn" class="btn primary" type="button">${tHtml("+ 发起群聊")}</button>
          </div>
        </div>
      `
      : `<div class="im-chat-list wx-mob-chat-list">${entries.map((e) => e.html).join("")}${mobHitsHtml}</div>`;

  return `
    <div class="mobile-im-header wx-mob-header">
      <div class="mobile-im-title">${tHtml("叠号")}</div>
      <div class="mobile-im-header-actions">
        <button id="mobile-chat-sort-toggle-btn" class="ghost-icon-btn mobile-sort-btn ${desktopChatSortMode === "recent" ? "active" : ""}" data-chat-sort-toggle="1" type="button" title="${desktopChatSortMode === "recent" ? tHtml("当前：新消息置前（点击切回固定顺序）") : tHtml("当前：固定顺序，可拖动排序（点击切为新消息置前）")}" aria-label="${tHtml("消息列表排序")}">${ICON_SORT}<span>${desktopChatSortMode === "recent" ? tHtml("最近") : tHtml("固定")}</span></button>
        <button id="mobile-quick-menu-btn" class="ghost-icon-btn mobile-plus-btn" type="button" title="${tHtml("快捷菜单")}" aria-label="${tHtml("快捷菜单")}">${ICON_PLUS}</button>
      </div>
      ${renderMobileQuickMenu(state)}
    </div>
    <div class="mobile-search-bar wx-mob-search-bar">
      <span class="mobile-search-icon">${ICON_SEARCH}</span>
      <input id="mobile-messages-search" class="mobile-search-input" type="search" placeholder="${tHtml("搜索对话、账号或群聊")}" value="${escapeHtml(mobileMessagesQuery)}" />
      ${mobileMessagesQuery ? `<button id="mobile-messages-search-clear" class="mini-link-btn" type="button">${tHtml("清空")}</button>` : ""}
    </div>
    ${renderChatPlatformFilterBar(state, "mobile")}
    ${conflictsHtml}
    <div class="mobile-im-scroll">${bodyHtml}</div>
  `;
}

function renderMobileContactsTab(state: ManagerSnapshot): string {
  const conflictsHtml = renderConflictsHtml(state);
  const query = mobileContactQuery.trim().toLowerCase();
  const forceExpand = query.length > 0;
  const enabledProviders = state.providers.filter((p) => p.enabled);

  const filteredGroups = query
    ? state.groupChats.filter((g) => g.name.toLowerCase().includes(query))
    : state.groupChats;
  const groupsCollapsed = !forceExpand && mobileCollapsedGroups.has("groups");
  const groupsHtml = `
    <div class="qq-section">
      <div class="qq-section-head" data-toggle-qq-group="groups">
        <span class="qq-chevron ${groupsCollapsed ? "collapsed" : ""}">▾</span>
        <span class="qq-section-icon">${ICON_GROUP}</span>
        <span class="qq-section-title">${tHtml("我的群聊")}</span>
        <span class="qq-section-count">${filteredGroups.length}</span>
        <button id="create-group-btn" class="qq-head-add-btn" type="button" title="${tHtml("创建群聊")}" aria-label="${tHtml("创建群聊")}">${ICON_PLUS}</button>
      </div>
      ${
        groupsCollapsed
          ? ""
          : `<div class="qq-section-body">
              ${
                filteredGroups.length === 0
                  ? `<div class="qq-empty-hint">${query ? t("无匹配群聊") : t("暂无群聊，点击右侧 + 创建")}</div>`
                  : filteredGroups
                      .map((g, gIdx) => {
                        const active = state.activeGroupId === g.id;
                        const hasNeedsAuth = groupHasNeedsAuth(g);
                        const canReorderMobGroups = !query && filteredGroups.length > 1;
                        const avatarStack = g.members
                          .slice(0, 3)
                          .map((m) => {
                            const meta = resolveMemberMeta(state, m);
                            return renderMemberAvatarNode(
                              state,
                              meta.acc,
                              meta.alias || t("成员"),
                              "group-mini-avatar",
                              meta.ext?.kind
                            );
                          })
                          .join("");
                        return `
                          <div class="group-row qq-group-item ${active ? "active" : ""}" data-select-group-id="${escapeHtml(g.id)}">
                            <div class="group-avatar-stack">
                              ${avatarStack || `<div class="avatar custom group-mini-avatar">${tHtml("群")}</div>`}
                            </div>
                            <div class="group-row-meta">
                              <div class="group-row-top">
                                <span class="account-alias">${escapeHtml(g.name)}</span>
                                <span class="group-count-pill">${tHtml("{0}人", g.members.length)}</span>
                                ${hasNeedsAuth ? `<span class="quota-warning-badge low">${tHtml("待授权")}</span>` : ""}
                              </div>
                            </div>
                            <div class="row-ops">
                              ${canReorderMobGroups ? `
                                <div class="reorder-stack">
                                  <button class="reorder-btn" data-move-group-id="${escapeHtml(g.id)}" data-move-dir="up" title="${tHtml("上移")}" aria-label="${tHtml("上移")}" type="button" ${gIdx === 0 ? "disabled" : ""}>▲</button>
                                  <button class="reorder-btn" data-move-group-id="${escapeHtml(g.id)}" data-move-dir="down" title="${tHtml("下移")}" aria-label="${tHtml("下移")}" type="button" ${gIdx === filteredGroups.length - 1 ? "disabled" : ""}>▼</button>
                                </div>
                              ` : ""}
                              <button class="action-icon-btn" data-edit-group-id="${escapeHtml(g.id)}" title="${tHtml("编辑群成员与名称")}" type="button">${ICON_EDIT}</button>
                              <button class="action-icon-btn danger" data-delete-group-id="${escapeHtml(g.id)}" title="${tHtml("删除群聊")}" type="button">${ICON_TRASH}</button>
                            </div>
                          </div>
                        `;
                      })
                      .join("")
              }
            </div>`
      }
    </div>
  `;

  const providerSectionsHtml = enabledProviders
    .map((p, pIdx) => {
      const groupKey = `provider:${p.id}`;
      const allProviderAccs = state.accounts.filter((a) => a.providerId === p.id);
      const filteredAccs = query
        ? allProviderAccs.filter(
            (a) =>
              a.alias.toLowerCase().includes(query) ||
              (a.quotaText ?? "").toLowerCase().includes(query)
          )
        : allProviderAccs;
      if (query && filteredAccs.length === 0) return "";
      const collapsed = !forceExpand && mobileCollapsedGroups.has(groupKey);
      const authedCount = allProviderAccs.filter((a) => a.authState === "authenticated").length;
      const countText =
        allProviderAccs.length > 0 ? `${authedCount}/${allProviderAccs.length}` : "0";
      const canReorderMobProv = !query && enabledProviders.length > 1;
      const canReorderMobAccs = !query && state.conflicts.length === 0 && filteredAccs.length > 1;
      return `
        <div class="qq-section">
          <div class="qq-section-head" data-toggle-qq-group="${escapeHtml(groupKey)}">
            <span class="qq-chevron ${collapsed ? "collapsed" : ""}">▾</span>
            <span class="qq-section-logo">${renderProviderLogo(p, "qq-logo-img")}</span>
            <span class="qq-section-title">${escapeHtml(localizeProviderName(p))}</span>
            <span class="qq-section-count">${countText}</span>
            ${canReorderMobProv ? `
              <div class="reorder-stack section-reorder-stack">
                <button class="reorder-btn" data-move-provider-id="${escapeHtml(p.id)}" data-move-dir="up" title="${tHtml("上移")}" aria-label="${tHtml("上移")}" type="button" ${pIdx === 0 ? "disabled" : ""}>▲</button>
                <button class="reorder-btn" data-move-provider-id="${escapeHtml(p.id)}" data-move-dir="down" title="${tHtml("下移")}" aria-label="${tHtml("下移")}" type="button" ${pIdx === enabledProviders.length - 1 ? "disabled" : ""}>▼</button>
              </div>
            ` : ""}
            ${p.isCustom ? `<button class="qq-head-add-btn danger" data-delete-custom-provider="${escapeHtml(p.id)}" type="button" title="${tHtml("删除自定义站点")}">${ICON_TRASH}</button>` : ""}
            <button class="qq-head-add-btn ${isUnsupportedProvider(p) ? "is-unsupported" : ""}" data-quick-add-provider="${escapeHtml(p.id)}" type="button" title="${isUnsupportedProvider(p) ? tHtml("暂未支持") : tHtml("新增 {0} 账号", escapeHtml(localizeProviderShortName(p)))}" aria-label="${tHtml("新增账号")}" ${isUnsupportedProvider(p) ? `disabled aria-disabled="true"` : ""}>${ICON_PLUS}</button>
          </div>
          ${
            collapsed
              ? ""
              : `<div class="qq-section-body">
                  ${
                    filteredAccs.length === 0
                      ? `<div class="qq-empty-hint">${tHtml("暂无账号，点击右侧 + 新增")}</div>`
                      : filteredAccs
                          .map((acc, idx) =>
                            renderAccountRowHtml(
                              state,
                              acc,
                              idx,
                              filteredAccs.length,
                              true,
                              canReorderMobAccs,
                              supportsAccountProxy(state.platform),
                              false
                            )
                          )
                          .join("")
                  }
                </div>`
          }
        </div>
      `;
    })
    .join("");

  const extAgents = state.externalAgents ?? [];
  const filteredExts = query
    ? extAgents.filter(
        (e) =>
          e.name.toLowerCase().includes(query) ||
          (e.model ?? "").toLowerCase().includes(query)
      )
    : extAgents;
  const extCollapsed = !forceExpand && mobileCollapsedGroups.has("external");
  const extSectionHtml =
    query && filteredExts.length === 0
      ? ""
      : `
        <div class="qq-section">
          <div class="qq-section-head" data-toggle-qq-group="external">
            <span class="qq-chevron ${extCollapsed ? "collapsed" : ""}">▾</span>
            <span class="qq-section-icon">${ICON_USER_PLUS}</span>
            <span class="qq-section-title">${tHtml("API / CLI 成员")}</span>
            <span class="qq-section-count">${filteredExts.length}</span>
            <button id="manage-external-agents-btn" class="qq-head-manage-btn" type="button">${tHtml("管理")}</button>
          </div>
          ${
            extCollapsed
              ? ""
              : `<div class="qq-section-body">
                  ${
                    filteredExts.length === 0
                      ? `<div class="qq-empty-hint">${tHtml("暂无外部成员，点击「管理」添加 OpenAI API")}</div>`
                      : filteredExts
                          .map(
                            (ext) => `
                            <div class="im-chat-row qq-ext-item" data-mobile-ext-chat-id="${escapeHtml(ext.id)}">
                              <div class="avatar-wrap">${renderMemberAvatarNode(state, undefined, ext.name, "", ext.kind)}</div>
                              <div class="im-chat-main">
                                <div class="im-chat-top">
                                  <span class="im-chat-name">${escapeHtml(ext.name)}</span>
                                  <span class="group-count-pill">${ext.kind === "openai_api" ? "API" : "CLI"}</span>
                                  ${renderExternalAgentLocationBadges(state, ext)}
                                </div>
                                <div class="im-chat-preview">${escapeHtml(ext.kind === "openai_api" ? `${ext.model} · ${ext.baseUrl}` : `${ext.command} ${ext.args.join(" ")}`.trim())}</div>
                              </div>
                            </div>
                          `
                          )
                          .join("")
                  }
                </div>`
          }
        </div>
      `;

  return `
    <div class="mobile-im-header wx-mob-header">
      <div class="mobile-im-title">${tHtml("联系人")}</div>
      <div class="mobile-im-header-actions">
        <button id="mobile-quick-menu-btn" class="ghost-icon-btn mobile-plus-btn" type="button" title="${tHtml("快捷菜单")}" aria-label="${tHtml("快捷菜单")}">${ICON_PLUS}</button>
      </div>
      ${renderMobileQuickMenu(state)}
    </div>
    <div class="mobile-search-bar wx-mob-search-bar">
      <span class="mobile-search-icon">${ICON_SEARCH}</span>
      <input id="mobile-contact-search" class="mobile-search-input" type="search" placeholder="${tHtml("搜索账号或群聊")}" value="${escapeHtml(mobileContactQuery)}" />
      ${mobileContactQuery ? `<button id="mobile-contact-search-clear" class="mini-link-btn" type="button">${tHtml("清空")}</button>` : ""}
    </div>
    ${conflictsHtml}
    <div class="mobile-im-scroll">
      <div class="qq-group-list">
        ${groupsHtml}
        ${providerSectionsHtml}
        ${extSectionHtml}
      </div>
    </div>
  `;
}

function renderMobileMeTab(state: ManagerSnapshot): string {
  const hasUpdate = Boolean(updateState.result?.hasUpdate);
  const supportsPool = supportsAccountProxy(state.platform);
  const poolCount = (state.proxyPools ?? []).length;
  const extCount = (state.externalAgents ?? []).length;

  return `
    <div class="mobile-im-header wx-mob-header">
      <div class="mobile-im-title">${tHtml("我")}</div>
    </div>
    <div class="mobile-im-scroll">
      <div class="me-scroll-content">
        <div class="me-profile-card">
          ${renderAppLogoSvg("me-profile-logo")}
          <div class="me-profile-meta">
            <div class="me-profile-name">${tHtml("叠号")}</div>
            <div class="me-profile-sub">${tHtml("{0} 个账号 · {1} 个群聊 · {2} 个 API/CLI", state.accounts.length, state.groupChats.length, extCount)}</div>
          </div>
        </div>

        <div class="me-section-title">${tHtml("账号与协作")}</div>
        <div class="me-section">
          <button id="open-dashboard-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_DASHBOARD}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("额度与登录态看板")}</span>
              <span class="me-cell-sub">${tHtml("剩余额度、Cookie 有效期总览与一键切换")}</span>
            </span>
            ${collectDashboardAlertItems(state).length > 0 ? `<span class="me-update-badge">${tHtml("{0} 提醒", collectDashboardAlertItems(state).length)}</span>` : ""}
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="open-custom-provider-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_PLUS}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("自定义隔离网页站点")}</span>
              <span class="me-cell-sub">${tHtml("添加 ChatGPT / Claude / Gemini 或任意 AI 网站")}</span>
            </span>
            <span class="me-cell-val">${(state.customProviders ?? []).length}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="open-notes-mobile-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_NOTEBOOK_SM}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("全局笔记本")}</span>
              <span class="me-cell-sub">${tHtml("Markdown 备忘、AI 回复摘录与云同步")}</span>
            </span>
            <span class="me-cell-val">${(state.notes ?? []).length}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="open-prompt-templates-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_TEMPLATE}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("Prompt 快捷指令模板")}</span>
              <span class="me-cell-sub">${tHtml("在对话输入 / 快速调用常用提示词")}</span>
            </span>
            <span class="me-cell-val">${(state.promptTemplates ?? []).length}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="sync-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_SYNC}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("多端加密同步")}</span>
              <span class="me-cell-sub">${(() => {
                const syncInd = getCloudSyncIndicator(state);
                return syncInd
                  ? escapeHtml(syncInd.subtitle)
                  : tHtml("自建实时同步 / WebDAV / 局域网");
              })()}</span>
            </span>
            ${(() => {
              const syncInd = getCloudSyncIndicator(state);
              return syncInd
                ? `<span class="self-hosted-badge ${syncInd.badgeClass}">${escapeHtml(syncInd.badgeText)}</span>`
                : "";
            })()}
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="open-brain-mobile-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_BRAIN}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("本机内置大脑")}</span>
              <span class="me-cell-sub">${(() => {
                const lb = getConfiguredLocalBrainAgent(state);
                return lb
                  ? escapeHtml(`${lb.name} · ${lb.model || t("已配置")}`)
                  : tHtml("仅当前手机生效，不覆盖电脑端大脑");
              })()}</span>
            </span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="manage-external-agents-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_USER_PLUS}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("API / CLI 外部成员")}</span>
              <span class="me-cell-sub">${tHtml("OpenAI 兼容接口成员管理")}</span>
            </span>
            <span class="me-cell-val">${extCount}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="create-group-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_GROUP}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("发起多账号群聊")}</span>
              <span class="me-cell-sub">${tHtml("多模型并行 / 评审 / A2A 接力")}</span>
            </span>
            <span class="me-cell-arrow">›</span>
          </button>
          ${
            supportsPool
              ? `
                <button id="proxy-pool-btn" class="me-cell" type="button">
                  <span class="me-cell-icon">${ICON_PROXY_STATUS}</span>
                  <span class="me-cell-main">
                    <span class="me-cell-label">${tHtml("代理池管理")}</span>
                    <span class="me-cell-sub">${tHtml("为协议请求与账号分配代理池")}</span>
                  </span>
                  <span class="me-cell-val">${poolCount}</span>
                  <span class="me-cell-arrow">›</span>
                </button>
              `
              : ""
          }
        </div>

        <div class="me-section-title">${tHtml("偏好与系统")}</div>
        <div class="me-section">
          <button id="settings-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_SETTINGS}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("应用设置")}</span>
              <span class="me-cell-sub">${supportsPool ? t("自动审批 · 协议直连 · 代理池") : t("自动审批 · 协议直连")}</span>
            </span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="theme-toggle-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${themeIcon(themeMode)}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("外观主题")}</span>
            </span>
            <span class="me-cell-val">${themeLabel(themeMode)}</span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="check-update-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_UPDATE}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("检查更新")}</span>
            </span>
            ${hasUpdate ? `<span class="me-update-badge">v${escapeHtml(updateState.result!.latestVersion)}</span>` : ""}
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="community-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_COMMUNITY}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("AI 交流群")}</span>
              <span class="me-cell-sub">${tHtml("QQ 群 1134249277 · 微信群 · Telegram 群")}</span>
            </span>
            <span class="me-cell-arrow">›</span>
          </button>
          <button id="sponsor-btn" class="me-cell" type="button">
            <span class="me-cell-icon">${ICON_SPONSOR}</span>
            <span class="me-cell-main">
              <span class="me-cell-label">${tHtml("Token 赞助")}</span>
              <span class="me-cell-sub">${tHtml("微信支付 · 支付宝 · 币安支付")}</span>
            </span>
            <span class="me-cell-arrow">›</span>
          </button>
        </div>
      </div>
    </div>
  `;
}

function renderDownloadToast(): string {
  if (!downloadToast) return "";
  const isStarted = downloadToast.status === "started";
  const isDone = downloadToast.status === "completed";
  const isFail = downloadToast.status === "failed";
  const label = isStarted
    ? t("正在下载：{0}", downloadToast.filename)
    : isDone
      ? t("下载完成：{0}", downloadToast.filename)
      : t("下载失败：{0}{1}", downloadToast.filename, downloadToast.error ? `（${downloadToast.error}）` : "");
  return `
    <div id="download-toast" class="download-toast ${isFail ? "error" : isDone ? "success" : ""}" role="status" aria-live="polite">
      <span class="download-toast-text" title="${escapeHtml(label)}">${escapeHtml(label)}</span>
      ${isDone ? `<button id="download-reveal-btn" class="download-toast-action" data-download-id="${downloadToast.id}" type="button">${tHtml("在文件夹中显示")}</button>` : ""}
      <button id="download-close-btn" class="download-toast-close" type="button" aria-label="${tHtml("关闭下载提示")}">✕</button>
    </div>
  `;
}

function formatDesktopControlLabel(p: DesktopControlProgressPayload): string {
  const name = p.targetName || t("助手");
  const action = p.action || t("执行中");
  return p.maxSteps > 0
    ? t("正在控制电脑（{0} · 第 {1}/{2} 步）：{3}", name, p.step, p.maxSteps, action)
    : t("正在控制电脑（{0} · 第 {1} 步）：{2}", name, p.step, action);
}

function renderDesktopControlFloatingBar(): string {
  const p = desktopControlProgress;
  if (!p || !p.active) return "";
  const label = formatDesktopControlLabel(p);
  return `
    <div id="desktop-control-bar" class="desktop-control-bar" role="status" aria-live="polite">
      <span class="desktop-control-dot" aria-hidden="true"></span>
      <span class="desktop-control-text" title="${escapeHtml(label)}">${escapeHtml(label)}</span>
      <button id="desktop-control-stop-btn" class="desktop-control-stop-btn" type="button">${tHtml("停止控制 (Cmd/Ctrl+Shift+Esc)")}</button>
    </div>
  `;
}

function usesNativeDirectStage(acc: AccountRecord | undefined): boolean {
  if (!acc) return false;
  if (acc.providerId === "cue" || acc.providerId === "xiaodou") return true;
  if (acc.providerId === "dot") return Boolean(acc.lightweightChat) || isMobilePlatform(snapshot?.platform);
  if (acc.authState !== "authenticated") return false;
  return (acc.providerId === "hark" || acc.providerId === "muse") && Boolean(acc.lightweightChat);
}

type DirectShellConfig = {
  providerId: ProviderId;
  uuid: string;
  displayName: string;
  avatarHtml: string;
  badgeHtml: string;
  subHtml: string;
  presenceDotHtml?: string;
  modeSegHtml?: string;
  quotaPillHtml?: string;
  limitBannerHtml?: string;
  cueAgentBarHtml?: string;
  extraHeaderActionsHtml: string;
  drawerHtml?: string;
  emptyTitle: string;
  emptyDesc: string;
  isModal: boolean;
  canSwitchWebView: boolean;
  logoutBtnHtml?: string;
};

async function copyTextWithFlash(text: string, btn: HTMLElement | null, doneLabel = t("已复制")): Promise<void> {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    if (btn) {
      const prev = btn.textContent;
      btn.textContent = doneLabel;
      setTimeout(() => {
        if (btn.isConnected && prev !== null) {
          btn.textContent = prev;
        }
      }, 1200);
    }
  } catch {
    // ignore clipboard failures in restricted views
  }
}

function formatConversationMarkdown(title: string, messages: GroupChatMessage[]): string {
  const exportedAt = new Date().toLocaleString(getLanguage());
  const lines: string[] = [`# ${title}`, "", t("> 导出时间：{0}", exportedAt), ""];
  for (const m of messages) {
    const timeStr = new Date(m.createdAtMs).toLocaleString(getLanguage());
    const who = m.role === "user" ? t("我") : m.senderName || t("助手");
    lines.push(`### ${who}（${timeStr}）`, "");
    if (m.content.trim()) {
      lines.push(m.content.trim(), "");
    }
    if ((m.media ?? []).length > 0) {
      for (const att of m.media ?? []) {
        lines.push(t("- 附件：{0} ({1})", att.name || att.kind, att.url));
      }
      lines.push("");
    }
    if (m.error) {
      lines.push(t("> 状态说明：{0}", tBackend(m.error)), "");
    }
    lines.push("---", "");
  }
  return lines.join("\n");
}

async function exportConversationMarkdown(
  filename: string,
  title: string,
  messages: GroupChatMessage[],
  owner: string,
  onStatus?: (msg: string) => void
): Promise<void> {
  if (messages.length === 0) return;
  try {
    let before = snapshot?.historyStarts?.[owner] ?? 0;
    const pages = [messages];
    while (before > 0) {
      const page = await invoke<GroupChatMessage[]>("load_chat_history", { owner, before });
      if (!page.length) throw new Error(t("历史消息读取不完整"));
      pages.push(page);
      before -= page.length;
    }
    const content = formatConversationMarkdown(title, pages.reverse().flat());
    const res = await invoke<{
      filename: string;
      savedPath: string | null;
      downloadId: number | null;
    }>("export_chat_markdown", { filename, content });
    if (res.savedPath) {
      if (snapshot) {
        snapshot.notice = t("已导出至：{0}", res.savedPath);
        rerenderPreservingScroll();
      }
      return;
    }
    const blob = new Blob([content], { type: "text/markdown;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = res.filename || filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    URL.revokeObjectURL(url);
    await navigator.clipboard.writeText(content).catch(() => {});
    if (snapshot) {
      snapshot.notice = t("已导出 Markdown（并复制到剪贴板）");
      rerenderPreservingScroll();
    }
  } catch (err) {
    (onStatus ?? showInlineNotice)(String(err));
  }
}

let cueRoleComposerOpen = false;
let cueRoleNameDraft = "";
let cueRoleSessionDraft = "";
let cueRolePromptDraft = "";

function stripNoteActionBlocksForDisplay(text: string): string {
  return text
    .replace(/```\s*(?:note_action|note-action|noteaction)\b[^\n]*\r?\n[\s\S]*?```/gi, "")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

function renderAiNoteActionsHtml(
  state: ManagerSnapshot,
  scope: "direct" | "group",
  targetId: string,
  msg: GroupChatMessage
): string {
  const actions = msg.noteActions ?? [];
  if (actions.length === 0) return "";
  const noteIds = new Set((state.notes ?? []).map((n) => n.id));
  const kindLabel = (k: string): string => {
    switch (k) {
      case "create":
        return t("新建笔记");
      case "append":
        return t("追加笔记");
      case "replace":
        return t("改写笔记");
      case "delete":
        return t("删除笔记");
      case "read":
        return t("读取笔记");
      default:
        return k;
    }
  };
  const statusLabel = (s: string): { text: string; cls: string } => {
    switch (s) {
      case "executed":
        return { text: t("已执行"), cls: "is-executed" };
      case "pending_approval":
        return { text: t("待确认"), cls: "is-pending" };
      case "rejected":
        return { text: t("已忽略"), cls: "is-rejected" };
      case "undone":
        return { text: t("已撤销"), cls: "is-undone" };
      default:
        return { text: t("失败"), cls: "is-error" };
    }
  };

  return `<div class="ai-note-actions-list">
    ${actions
      .map((act) => {
        const st = statusLabel(act.status);
        const canOpen = Boolean(act.noteId && noteIds.has(act.noteId) && !(act.kind === "delete" && act.status === "executed"));
        const canApprove = act.status === "pending_approval";
        const canUndo = act.status === "executed" && act.kind !== "read";
        const detail = act.error
          ? tBackend(act.error)
          : act.summary
            ? tBackend(act.summary)
            : "";
        return `
          <div class="ai-note-action-card ${st.cls}">
            <div class="ai-note-action-head">
              <span class="ai-note-kind-badge">${escapeHtml(kindLabel(act.kind))}</span>
              <span class="ai-note-action-title">${escapeHtml(act.title || t("未命名笔记"))}</span>
              <span class="ai-note-status-badge ${st.cls}">${escapeHtml(st.text)}</span>
            </div>
            ${detail ? `<div class="ai-note-action-sub">${escapeHtml(detail)}</div>` : ""}
            ${
              canApprove && act.kind === "replace" && act.content
                ? `<div class="ai-note-action-preview">${escapeHtml(act.content.slice(0, 200))}${act.content.length > 200 ? "…" : ""}</div>`
                : ""
            }
            ${
              canOpen || canApprove || canUndo
                ? `<div class="ai-note-action-ops">
                    ${canApprove ? `<button class="mini-btn primary-text" data-ai-note-approve="${escapeHtml(act.id)}" data-ai-note-scope="${escapeHtml(scope)}" data-ai-note-target="${escapeHtml(targetId)}" data-ai-note-msg="${escapeHtml(msg.id)}" type="button">${tHtml("确认执行")}</button><button class="mini-btn" data-ai-note-reject="${escapeHtml(act.id)}" data-ai-note-scope="${escapeHtml(scope)}" data-ai-note-target="${escapeHtml(targetId)}" data-ai-note-msg="${escapeHtml(msg.id)}" type="button">${tHtml("忽略")}</button>` : ""}
                    ${canOpen ? `<button class="mini-btn" data-ai-note-open="${escapeHtml(act.noteId!)}" type="button">${canApprove ? tHtml("查看原笔记") : tHtml("打开笔记")}</button>` : ""}
                    ${canUndo ? `<button class="mini-btn warn-text" data-ai-note-undo="${escapeHtml(act.id)}" data-ai-note-scope="${escapeHtml(scope)}" data-ai-note-target="${escapeHtml(targetId)}" data-ai-note-msg="${escapeHtml(msg.id)}" type="button">${tHtml("撤销")}</button>` : ""}
                  </div>`
                : ""
            }
          </div>
        `;
      })
      .join("")}
  </div>`;
}

let earlierMessages: {
  owner: string;
  from: number;
  to: number;
  messages: GroupChatMessage[];
  lastRecent: GroupChatMessage[];
} | null = null;

function getRecentMessagesForOwner(state: ManagerSnapshot, owner: string): GroupChatMessage[] {
  if (owner.startsWith("group:")) {
    const gid = owner.slice("group:".length);
    return state.groupChats.find((g) => g.id === gid)?.messages ?? [];
  }
  if (owner.startsWith("direct:")) {
    const rest = owner.slice("direct:".length);
    const firstColon = rest.indexOf(":");
    const secondColon = firstColon >= 0 ? rest.indexOf(":", firstColon + 1) : -1;
    if (firstColon > 0 && secondColon > firstColon) {
      const pid = rest.slice(0, firstColon);
      const uuid = rest.slice(firstColon + 1, secondColon);
      const topicId = rest.slice(secondColon + 1);
      const chat = (state.cueDirectChats ?? []).find(
        (c) => (c.providerId ?? "cue") === pid && c.accountUuid === uuid
      );
      if (!chat) return [];
      if ((chat.activeTopicId ?? "") === topicId) return chat.messages;
      return chat.archivedTopics?.find((t) => t.id === topicId)?.messages ?? [];
    }
  }
  return [];
}

function chatPage(state: ManagerSnapshot, owner: string, recent: GroupChatMessage[], query: string) {
  const start = state.historyStarts?.[owner] ?? 0;
  if (earlierMessages && earlierMessages.owner !== owner) {
    earlierMessages = null;
  }
  if (earlierMessages) {
    if (start < earlierMessages.from || start < earlierMessages.to) {
      earlierMessages = null;
    } else if (start > earlierMessages.to) {
      const delta = start - earlierMessages.to;
      if (delta <= earlierMessages.lastRecent.length) {
        const existingIds = new Set(earlierMessages.messages.map((m) => m.id));
        const recentIds = new Set(recent.map((m) => m.id));
        const slid = earlierMessages.lastRecent
          .slice(0, delta)
          .filter((m) => !existingIds.has(m.id) && !recentIds.has(m.id));
        earlierMessages = {
          owner,
          from: earlierMessages.from,
          to: start,
          messages: slid.length ? [...earlierMessages.messages, ...slid] : earlierMessages.messages,
          lastRecent: recent.slice(),
        };
      } else {
        earlierMessages = null;
      }
    } else {
      earlierMessages.lastRecent = recent.slice();
    }
  }
  const loaded = earlierMessages?.messages ?? [];
  const before = earlierMessages ? earlierMessages.from : start;
  const matches = (m: GroupChatMessage) =>
    m.content.toLowerCase().includes(query) || (m.senderName ?? "").toLowerCase().includes(query);
  const messages = query ? recent.filter(matches) : recent;
  const history = query ? loaded.filter(matches) : loaded;
  return {
    owner, messages, history, before,
    visible: messages.length + history.length, total: recent.length + loaded.length,
  };
}

function renderHistory({ owner, before, history }: ReturnType<typeof chatPage>): string {
  const button = before > 0
    ? `<button class="mini-link-btn" type="button" data-history-owner="${escapeHtml(owner)}" data-history-before="${before}">${tHtml("加载更早的消息")}</button>`
    : "";
  return button + history.map((message) => {
    const name = message.role === "user" ? t("我") : message.senderName;
    const role = message.role === "user" ? "user" : "assistant";
    const content = message.noteActions?.length ? stripNoteActionBlocksForDisplay(message.content) : message.content;
    return `<div class="group-msg ${role}" data-msg-id="${escapeHtml(message.id)}">
      <div class="group-msg-col">
        <div class="group-msg-head">${escapeHtml(name)} · ${escapeHtml(formatChatDividerTime(message.createdAtMs))}</div>
        <div class="group-bubble ${role}">
          <div class="group-msg-text md-rendered">${renderMessageTextWithMentions(content || message.error || "", [])}</div>
          ${renderMessageMediaHtml(message.media ?? [])}
        </div>
      </div>
    </div>`;
  }).join("");
}

async function loadHistory(button: HTMLButtonElement): Promise<void> {
  const owner = button.dataset.historyOwner;
  const before = Number(button.dataset.historyBefore);
  const container = button.closest<HTMLElement>("[data-chat-scroll-key]");
  const start = owner && snapshot?.historyStarts?.[owner];
  if (!owner || !start || !container || button.disabled) return;
  const prevRecent = snapshot ? getRecentMessagesForOwner(snapshot, owner).slice() : [];
  button.disabled = true;
  try {
    const page = await invoke<GroupChatMessage[]>("load_chat_history", { owner, before });
    if (!button.isConnected || !page.length) return;
    const curStart = snapshot?.historyStarts?.[owner] ?? 0;
    const curRecent = snapshot ? getRecentMessagesForOwner(snapshot, owner) : [];
    const height = container.scrollHeight;
    const top = container.scrollTop;
    const key = container.dataset.chatScrollKey!;
    if (earlierMessages?.owner === owner && earlierMessages.from === before) {
      earlierMessages = {
        ...earlierMessages,
        from: Math.max(0, before - page.length),
        messages: [...page, ...earlierMessages.messages],
      };
    } else if (!earlierMessages && curStart >= before) {
      const delta = curStart - before;
      if (delta > prevRecent.length) return;
      const curRecentIds = new Set(curRecent.map((m) => m.id));
      const pageIds = new Set(page.map((m) => m.id));
      const slid = prevRecent
        .slice(0, delta)
        .filter((m) => !curRecentIds.has(m.id) && !pageIds.has(m.id));
      earlierMessages = {
        owner,
        from: Math.max(0, before - page.length),
        to: curStart,
        messages: slid.length ? [...page, ...slid] : page,
        lastRecent: curRecent.slice(),
      };
    } else {
      return;
    }
    rerenderPreservingScroll();
    const updated = document.querySelector<HTMLElement>(`[data-chat-scroll-key="${CSS.escape(key)}"]`);
    if (updated) setChatScrollTopProgrammatically(updated, top + updated.scrollHeight - height, false);
  } catch (error) {
    showInlineNotice(String(error));
  } finally {
    button.disabled = false;
  }
}

function renderDirectChatShell(state: ManagerSnapshot, cfg: DirectShellConfig): string {
  const directChat: CueDirectChatRecord | undefined = (state.cueDirectChats ?? []).find(
    (c) => (c.providerId ?? "cue") === cfg.providerId && c.accountUuid === cfg.uuid
  );
  const allMessages = directChat?.messages ?? [];
  const q = directSearchQuery.trim().toLowerCase();
  const draftKey = `${cfg.providerId}:${cfg.uuid}`;
  const owner = `direct:${draftKey}:${directChat?.activeTopicId ?? ""}`;
  const page = chatPage(state, owner, allMessages, q);
  const draftVal = cueDirectDrafts[draftKey] ?? "";
  const attached = directAttachedFiles[draftKey] ?? [];
  const hasBusyMsg = allMessages.some(
    (m) => m.status === "sending" || m.status === "streaming" || m.status === "queued"
  );

  const isMobile = isMobilePlatform(state.platform);
  let prevDirectMsgMs: number | null = null;
  const msgsHtml =
    allMessages.length === 0
      ? `
        <div class="group-empty-chat">
          <div class="group-empty-title">${escapeHtml(cfg.emptyTitle)}</div>
          <div class="group-empty-desc">${escapeHtml(cfg.emptyDesc)}</div>
        </div>
      `
      : page.visible === 0
        ? `
          <div class="group-empty-chat">
            <div class="group-empty-title">${tHtml("未找到匹配消息")}</div>
            <div class="group-empty-desc">${tHtml("关键词「{0}」无命中结果。", escapeHtml(directSearchQuery))}</div>
          </div>
        `
        : page.messages
            .map((msg) => {
              const showTimeDivider = shouldShowChatTimeDivider(prevDirectMsgMs, msg.createdAtMs);
              prevDirectMsgMs = msg.createdAtMs;
              const timeDividerHtml = showTimeDivider
                ? `<div class="chat-time-divider"><span>${escapeHtml(formatChatDividerTime(msg.createdAtMs))}</span></div>`
                : "";
              if (msg.role === "user") {
                const userMedia = msg.media ?? [];
                const userMediaHtml = userMedia.length > 0 ? renderMessageMediaHtml(userMedia) : "";
                return `
                  ${timeDividerHtml}
                  <div class="group-msg user" data-msg-id="${escapeHtml(msg.id)}">
                    <div class="group-msg-user-col">
                      <div class="group-bubble user">
                        ${userMediaHtml}
                        ${msg.content.trim() ? `<div class="group-msg-text md-rendered">${renderMessageTextWithMentions(msg.content, [])}</div>` : ""}
                      </div>
                      ${msg.content.trim() || userMedia.length > 0 ? `<div class="chat-msg-actions user">${msg.content.trim() ? `<button class="mini-link-btn" data-copy-direct-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("复制")}</button><button class="mini-link-btn" data-save-note-direct-id="${escapeHtml(msg.id)}" type="button">${tHtml("存笔记")}</button>` : ""}<button class="mini-link-btn" data-resend-direct-msg-id="${escapeHtml(msg.id)}" type="button" ${cueDirectSending ? "disabled" : ""}>${tHtml("重发")}</button></div>` : ""}
                    </div>
                    ${renderUserAvatarHtml()}
                  </div>
                `;
              }
              const statusPill =
                msg.status === "sending"
                  ? `<span class="group-status-pill sending">${tHtml("思考中…")}</span>`
                  : msg.status === "streaming"
                    ? `<span class="group-status-pill streaming">${tHtml("输入中…")}</span>`
                    : msg.status === "waiting_approval"
                      ? `<span class="group-status-pill warn">${tHtml("待授权确认")}</span>`
                      : msg.status === "needs_auth"
                        ? `<span class="group-status-pill warn">${tHtml("需重新授权")}</span>`
                        : msg.status === "error"
                          ? `<span class="group-status-pill err">${tHtml("发送失败")}</span>`
                          : "";
              const mediaItems = msg.media ?? [];
              const mediaHtml = renderMessageMediaHtml(mediaItems);
              const hasNoteActions = (msg.noteActions?.length ?? 0) > 0;
              const displayDirectContent = hasNoteActions
                ? stripNoteActionBlocksForDisplay(msg.content)
                : msg.content;
              const noteActionsHtml = renderAiNoteActionsHtml(
                state,
                "direct",
                `${cfg.providerId}:${cfg.uuid}`,
                msg
              );
              const bodyContent =
                displayDirectContent.trim() || mediaHtml
                  ? `${displayDirectContent.trim() ? `<div class="group-msg-text md-rendered">${renderMessageTextWithMentions(displayDirectContent, [])}</div>` : ""}${mediaHtml}`
                  : hasNoteActions
                    ? ""
                    : msg.status === "sending"
                      ? `<div class="group-msg-pending">${tHtml("已建立连接，正在思考…")}</div>`
                      : msg.status === "streaming"
                        ? `<div class="group-msg-pending">${tHtml("正在输入回复内容…")}</div>`
                        : "";
              const approvalHtml =
                msg.status === "waiting_approval" && msg.pendingApproval
                  ? `<div class="direct-approval-card">
                      <div class="direct-approval-title">${tHtml("需要授权确认")}</div>
                      <div class="direct-approval-summary">${escapeHtml(msg.pendingApproval.summary)}</div>
                      <div class="direct-approval-actions">
                        ${msg.pendingApproval.options
                          .map(
                            (opt) =>
                              `<button class="btn mini-test-btn direct-approve-action-btn ${opt.destructive ? "danger-outline" : "primary"}" data-approve-msg-id="${escapeHtml(msg.id)}" data-approve-decision="${escapeHtml(opt.decision)}" type="button" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(opt.label)}</button>`
                          )
                          .join("")}
                        ${cfg.canSwitchWebView ? `<button class="btn mini-test-btn direct-switch-webview-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("切回网页端处理")}</button>` : ""}
                      </div>
                    </div>`
                  : "";
              const errHtml =
                msg.status === "error" || msg.status === "needs_auth"
                  ? `<div class="group-error-box">
                      ${msg.error ? `<span>${escapeHtml(tBackend(msg.error))}</span>` : ""}
                      <div class="direct-error-inline-actions">
                        <button class="btn mini-test-btn" data-direct-retry-msg-id="${escapeHtml(msg.id)}" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重试")}</button>
                        ${cfg.canSwitchWebView ? `<button class="btn mini-test-btn direct-switch-webview-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("切回网页端处理")}</button>` : ""}
                      </div>
                    </div>`
                  : "";
              const cancelBtnHtml =
                msg.status === "sending" || msg.status === "streaming" || msg.status === "queued"
                  ? `<button class="mini-link-btn" data-direct-cancel-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("停止")}</button>`
                  : "";
              const copyBtnHtml = msg.content.trim()
                ? `<button class="mini-link-btn" data-copy-direct-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("复制")}</button><button class="mini-link-btn" data-save-note-direct-id="${escapeHtml(msg.id)}" type="button">${tHtml("存笔记")}</button>`
                : "";
              const metaParts = [
                !isMobile ? `<span class="group-msg-name">${escapeHtml(cfg.displayName)}</span>` : "",
                statusPill,
                cancelBtnHtml,
              ]
                .filter(Boolean)
                .join("");
              return `
                ${timeDividerHtml}
                <div class="group-msg assistant" data-msg-id="${escapeHtml(msg.id)}">
                  <div class="group-msg-avatar">${cfg.avatarHtml}</div>
                  <div class="group-msg-main">
                    ${metaParts ? `<div class="group-msg-meta">${metaParts}</div>` : ""}
                    <div class="group-bubble assistant ${msg.status === "needs_auth" || msg.status === "waiting_approval" ? "needs-auth" : msg.status === "error" ? "has-error" : ""}">
                      ${bodyContent}
                      ${approvalHtml}
                      ${noteActionsHtml}
                      ${errHtml}
                    </div>
                    ${copyBtnHtml ? `<div class="chat-msg-actions assistant">${copyBtnHtml}</div>` : ""}
                  </div>
                </div>
              `;
            })
            .join("");

  const canNewTopic = allMessages.length > 0 || Boolean(directChat?.threadUrl);
  const wrapTag = cfg.isModal ? "div" : "main";
  const wrapClass = cfg.isModal
    ? "modal-card cue-stage-modal cue-direct-modal"
    : "group-chat-stage cue-direct-stage";
  const attachTrayHtml = renderComposerAttachTray(attached, "data-remove-attach-idx");
  const attachTitle = isMobile
    ? t("附加图片或文件（单次最多 6 个，单文件 ≤ 50MB）")
    : t("附加图片或文件（≤ 50MB 直接上传，> 50MB 自动按本地路径引用；最多 6 个）");
  const inputPlaceholder = isMobile
    ? t("给 {0} 发消息…", cfg.displayName)
    : t("给 {0} 发消息（支持图片/文件拖入或粘贴，Enter 发送，Shift+Enter 换行）", cfg.displayName);

  const archivedTopics: DirectChatTopic[] = directChat?.archivedTopics ?? [];
  const hasTopics = archivedTopics.length > 0;
  const activeTopicTitle = directChat?.activeTopicTitle?.trim() || t("当前对话");
  const topicsPopoverHtml =
    directTopicsOpen && (hasTopics || allMessages.length > 0)
      ? `
        <div class="direct-topics-popover" role="menu">
          <div class="direct-topics-head">
            <span>${tHtml("历史话题 ({0})", archivedTopics.length)}</span>
            <button id="direct-topics-close-btn" class="mini-link-btn" type="button">${tHtml("关闭")}</button>
          </div>
          <div class="direct-topic-item active">
            <div class="direct-topic-main">
              <div class="direct-topic-title">${escapeHtml(activeTopicTitle)}</div>
              <div class="direct-topic-meta">${tHtml("进行中 · {0} 条消息", allMessages.length + (state.historyStarts?.[owner] ?? 0))}</div>
            </div>
            ${allMessages.length > 0 ? `<button class="mini-link-btn danger" data-delete-topic-id="__current__" type="button" title="${tHtml("清空当前对话记录")}">${tHtml("清空")}</button>` : ""}
          </div>
          ${archivedTopics
            .map(
              (t) => `
              <div class="direct-topic-item">
                <button class="direct-topic-pick" data-switch-topic-id="${escapeHtml(t.id)}" type="button">
                  <div class="direct-topic-title">${escapeHtml(t.title)}</div>
                  <div class="direct-topic-meta">${tHtml("{0} · {1} 条消息", formatShortTime(t.updatedAtMs), t.messages.length + (state.historyStarts?.[`direct:${draftKey}:${t.id}`] ?? 0))}</div>
                </button>
                <button class="mini-link-btn danger" data-delete-topic-id="${escapeHtml(t.id)}" type="button" title="${tHtml("删除话题")}">×</button>
              </div>
            `
            )
            .join("")}
        </div>
      `
      : "";

  const headerHtml =
    !isMobile && !cfg.isModal
      ? `
      <div class="group-chat-header cue-direct-header wx-direct-header" data-wx-drag="1">
        <div class="cue-direct-identity wx-direct-ident" data-wx-drag="1">
          ${renderDesktopPaneToggleGroup()}
          ${cfg.presenceDotHtml ?? ""}
          <span class="cue-direct-name">${escapeHtml(cfg.displayName)}</span>
          ${cfg.modeSegHtml ?? cfg.badgeHtml}
          ${cfg.quotaPillHtml ?? ""}
        </div>
        <div class="group-header-actions cue-direct-actions">
          <button id="direct-search-toggle-btn" class="btn ${directSearchOpen ? "primary" : ""}" type="button" title="${tHtml("搜索当前对话")}">${ICON_SEARCH}</button>
          <button id="direct-export-md-btn" class="btn" type="button" title="${tHtml("导出为 Markdown")}" ${allMessages.length === 0 ? "disabled" : ""}>${ICON_EXPORT}</button>
          ${hasTopics ? `<div class="direct-topics-wrap"><button id="direct-topics-toggle-btn" class="btn ${directTopicsOpen ? "primary" : ""}" type="button" title="${tHtml("切换历史话题")}">${ICON_HISTORY}<span>${tHtml("话题({0})", archivedTopics.length)}</span></button>${topicsPopoverHtml}</div>` : ""}
          <button id="cue-direct-new-topic-btn" class="btn" type="button" ${!canNewTopic || cueStageBusy ? "disabled" : ""}>${tHtml("新对话")}</button>
          ${cfg.extraHeaderActionsHtml}
          ${cfg.logoutBtnHtml ?? ""}
        </div>
      </div>
      ${cfg.limitBannerHtml ?? ""}
      `
      : `
      <div class="group-chat-header cue-direct-header wx-mob-chat-header">
        <div class="cue-direct-identity wx-mob-direct-ident">
          ${isMobile && cfg.isModal ? `<button id="modal-cancel-btn" class="ghost-icon-btn mobile-chat-back-btn" type="button" aria-label="${tHtml("返回")}">←</button>` : ""}
          ${cfg.presenceDotHtml ?? ""}
          <div class="cue-direct-title-col">
            <div class="cue-direct-title-row">
              <span class="cue-direct-name">${escapeHtml(cfg.displayName)}</span>
              ${cfg.modeSegHtml ?? cfg.badgeHtml}
            </div>
            ${cfg.quotaPillHtml ? `<div class="cue-direct-sub">${cfg.quotaPillHtml}</div>` : cfg.subHtml ? `<div class="cue-direct-sub">${cfg.subHtml}</div>` : ""}
          </div>
        </div>
        <div class="group-header-actions cue-direct-actions wx-mob-hdr-ops">
          <button id="direct-search-toggle-btn" class="wx-hdr-btn icon-only ${directSearchOpen ? "active" : ""}" type="button" title="${tHtml("搜索当前对话")}">${ICON_SEARCH}</button>
          ${hasTopics ? `<div class="direct-topics-wrap"><button id="direct-topics-toggle-btn" class="wx-hdr-btn ${directTopicsOpen ? "active" : ""}" type="button" title="${tHtml("历史话题")}">${tHtml("话题({0})", archivedTopics.length)}</button>${topicsPopoverHtml}</div>` : ""}
          <button id="cue-direct-new-topic-btn" class="wx-hdr-btn" type="button" ${!canNewTopic || cueStageBusy ? "disabled" : ""}>${tHtml("新对话")}</button>
          ${cfg.extraHeaderActionsHtml}
          ${cfg.logoutBtnHtml ?? ""}
          ${cfg.isModal && !isMobile ? `<button id="modal-cancel-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">✕</button>` : ""}
        </div>
      </div>
      ${cfg.limitBannerHtml ?? ""}
      `;

  return `
    <${wrapTag} class="${wrapClass}" data-direct-provider="${escapeHtml(cfg.providerId)}" data-cue-uuid="${escapeHtml(cfg.uuid)}">
      ${headerHtml}
      ${cfg.cueAgentBarHtml ?? ""}
      ${
        directSearchOpen
          ? `<div class="chat-search-bar">
              <input id="direct-search-input" class="chat-search-input" placeholder="${tHtml("搜索当前对话消息内容…")}" value="${escapeHtml(directSearchQuery)}" />
              ${q ? `<span class="chat-search-count">${tHtml("匹配 {0} / {1}", page.visible, page.total)}</span>` : ""}
              <button id="direct-search-clear-btn" class="mini-link-btn" type="button">${tHtml("关闭")}</button>
            </div>`
          : ""
      }
      ${cfg.drawerHtml ?? ""}
      ${cueStageError ? `<div class="update-error-box cue-direct-err" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
      <div class="group-messages" data-chat-scroll-key="direct:${escapeHtml(cfg.providerId)}:${escapeHtml(cfg.uuid)}">${renderHistory(page)}${msgsHtml}</div>
      <div class="group-composer cue-direct-composer">
        <input id="direct-file-input" type="file" multiple hidden />
        <div id="direct-slash-menu" class="group-mention-menu slash-menu" hidden></div>
        <div class="group-input-row">
          <button id="direct-attach-btn" class="btn direct-attach-btn" type="button" title="${escapeHtml(attachTitle)}" ${cueDirectSending ? "disabled" : ""}>+</button>
          <button id="direct-template-btn" class="btn direct-attach-btn" type="button" title="${tHtml("管理 / 插入 Prompt 模板（输入 / 也可呼出）")}">${ICON_TEMPLATE}</button>
          <button id="direct-note-btn" class="btn direct-attach-btn" type="button" title="${tHtml("从笔记本引用内容")}">${ICON_NOTEBOOK_SM}</button>
          <div class="composer-input-box">
            ${attachTrayHtml}
            <textarea
              id="cue-direct-input"
              class="group-chat-input"
              rows="1"
              placeholder="${escapeHtml(inputPlaceholder)}"
            >${escapeHtml(draftVal)}</textarea>
          </div>
          ${
            hasBusyMsg
              ? `<button id="cue-direct-stop-btn" class="btn danger-outline group-send-btn" type="button" data-stop-msg-id="${escapeHtml(allMessages.slice().reverse().find((m) => m.status === "sending" || m.status === "streaming" || m.status === "queued")?.id ?? "")}">${tHtml("停止")}</button>`
              : `<button id="cue-direct-send-btn" class="btn primary group-send-btn" type="button" ${cueDirectSending ? "disabled" : ""}>${cueDirectSending ? t("发送中…") : t("发送")}</button>`
          }
        </div>
      </div>
    </${wrapTag}>
  `;
}

function renderExternalDirectStageCard(
  state: ManagerSnapshot,
  ext: ExternalAgentRecord,
  isModal: boolean
): string {
  const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
  const remoteSt = getRemoteHostStatus(state, ext);
  const badgeHtml = remoteSt.isRemote
    ? `<span class="cue-proto-pill ${remoteSt.online ? (remoteSt.remoteControlEnabled ? "ok" : "warn") : "offline"}">💻 ${escapeHtml(remoteSt.hostName)} · ${
        remoteSt.online
          ? remoteSt.remoteControlEnabled
            ? tHtml("远程控制 · 端到端加密")
            : tHtml("未开远程权限")
          : tHtml("目标电脑离线")
      }</span>`
    : `<span class="cue-proto-pill ok">${ext.kind === "openai_api" ? t("OpenAI API 直连") : t("本地 CLI 直连")}</span>`;
  const subLabel = remoteSt.isRemote
    ? t("通过自建端到端加密通道远程控制 {0}", remoteSt.hostName)
    : ext.kind === "openai_api"
      ? `${ext.model} · ${ext.baseUrl}`
      : `${ext.command} ${ext.args.join(" ")}`.trim();
  const limitBannerHtml = remoteSt.isRemote
    ? !remoteSt.online
      ? `<div class="wx-limit-banner warn">${tHtml("目标电脑「{0}」当前离线，请保持电脑端叠号运行并连接自建实时同步。", escapeHtml(remoteSt.hostName))}</div>`
      : !remoteSt.remoteControlEnabled
        ? `<div class="wx-limit-banner warn">${tHtml("目标电脑「{0}」未开启「允许远程控制」，请在电脑端 内置大脑 → 电脑控制 中勾选。", escapeHtml(remoteSt.hostName))}</div>`
        : ""
    : "";
  const avatarHtml = renderMemberAvatarNode(state, undefined, ext.name, "mini", ext.kind);
  return renderDirectChatShell(state, {
    providerId: pid,
    uuid: ext.id,
    displayName: ext.name,
    avatarHtml,
    badgeHtml,
    subHtml: `<span>${escapeHtml(subLabel)}</span>`,
    limitBannerHtml,
    extraHeaderActionsHtml: remoteSt.isRemote
      ? ""
      : `<button id="ext-direct-edit-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("配置")}</button>`,
    emptyTitle: t("{0} 单聊已就绪", ext.name),
    emptyDesc: remoteSt.isRemote
      ? t("通过自建端到端加密通道远程控制 {0}", remoteSt.hostName)
      : ext.kind === "openai_api"
        ? t("直接与该 OpenAI 兼容接口流式对话，支持多轮上下文、Markdown 渲染与文件附件。")
        : t("直接调用本地 CLI 成员对话（桌面端支持实时输出与停止中断）。"),
    isModal,
    canSwitchWebView: false,
  });
}

function renderNativeDirectStageCard(
  state: ManagerSnapshot,
  provider: ProviderInfo,
  acc: AccountRecord,
  isModal: boolean
): string {
  const isCue = acc.providerId === "cue";
  const isXiaodou = acc.providerId === "xiaodou";
  const isDot = acc.providerId === "dot";
  const isPureNative = isCue || isXiaodou || isDot;
  const canSwitchWebView = !isPureNative || (isDot && !isMobilePlatform(state.platform));
  const supportsNativeSheet =
    state.platform === "macos" ||
    state.platform === "windows" ||
    state.platform === "ios" ||
    state.platform === "android";
  const isAuthed = acc.authState === "authenticated";
  const cookieInfo = formatCookieExpiry(acc);
  const boundPool = acc.proxyPoolId
    ? (state.proxyPools ?? []).find((p) => p.id === acc.proxyPoolId)
    : undefined;
  const effectiveProxy = boundPool
    ? t("代理池：{0}", boundPool.name)
    : acc.proxyUrl ?? "";
  const stageAvatarUrl = resolveAccountAvatarUrl(acc);
  const avatarHtml = stageAvatarUrl
    ? `<img src="${escapeHtml(stageAvatarUrl)}" alt="" class="cue-stage-avatar-img" />`
    : `<div class="stage-logo-tile">${renderProviderLogo(provider)}</div>`;

  const authBadge = isAuthed
    ? `<span class="cue-proto-pill ok">${isPureNative ? t("协议通道已连接") : t("轻量协议模式")}</span>`
    : `<span class="cue-proto-pill warn">${isXiaodou ? (xiaodouLoginTab === "qr" ? t("待扫码登录") : xiaodouLoginTab === "cookie" ? t("待导入 Cookie") : t("待验证登录")) : t("待授权登录")}</span>`;

  const pasteSection =
    isCue && (!isAuthed || cueShowTokenPaste)
      ? `
        <div class="cue-token-box">
          <div class="cue-token-head">
            <span>${tHtml("粘贴 Cue Token / 回调 URL / Cookie")}</span>
            ${isAuthed ? `<button id="cue-toggle-paste-btn" class="mini-link-btn" type="button">${tHtml("收起")}</button>` : ""}
          </div>
          <textarea id="cue-token-input" class="modal-textarea compact-cookie-textarea" rows="2" placeholder="${tHtml("粘贴 cue://...token=...、cue_session_id 或 Cookie JSON")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(cueTokenDraft)}</textarea>
          <div class="cue-token-actions">
            <button id="cue-import-token-btn" class="btn mini-test-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("验证中...") : t("验证并写入")}</button>
          </div>
        </div>
      `
      : "";

  const dotPasteSection =
    isDot && dotShowManualPaste
      ? `
        <div class="cue-token-box">
          <div class="cue-token-head">
            <span>${tHtml("粘贴回调 URL / OpenAI Token")}</span>
            <button id="dot-toggle-paste-btn" class="mini-link-btn" type="button">${tHtml("收起")}</button>
          </div>
          <textarea id="dot-callback-input" class="modal-textarea compact-cookie-textarea" rows="2" placeholder="${tHtml("粘贴 http://localhost:1455/auth/callback?code=... 或 Access Token")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(dotCallbackDraft)}</textarea>
          <div class="cue-token-actions">
            <button id="dot-complete-callback-btn" class="btn mini-test-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("验证中...") : t("验证并写入")}</button>
          </div>
        </div>
      `
      : "";

  if (isAuthed) {
    const headerAvatarUrl = resolveAccountAvatarUrl(acc);
    const headerAvatar = headerAvatarUrl
      ? `<img src="${escapeHtml(headerAvatarUrl)}" alt="" class="cue-direct-avatar" />`
      : `<div class="cue-direct-logo">${renderProviderLogo(provider)}</div>`;
    const cueQuotaLabel = acc.quotaDetail
      ? [
          tBackend(acc.quotaDetail.planLabel),
          tBackend(acc.quotaDetail.planSubtext || acc.quotaDetail.planValue),
          acc.quotaDetail.extraValue ? t("额外 {0}", tBackend(acc.quotaDetail.extraValue)) : "",
        ]
          .filter(Boolean)
          .join(" · ")
      : acc.quotaText && acc.quotaText !== "协议已连接"
        ? tBackend(acc.quotaText)
        : "";
    const cueQuotaTitle = acc.quotaDetail?.extraSubtext
      ? tBackend(acc.quotaDetail.extraSubtext)
      : cueQuotaLabel;
    const subHtml = [
      cookieInfo
        ? `<span class="cue-sub-pill ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.detailText)}">${escapeHtml(cookieInfo.shortText)}</span>`
        : "",
      cueQuotaLabel
        ? `<span class="cue-sub-pill" title="${escapeHtml(cueQuotaTitle)}">${escapeHtml(cueQuotaLabel)}</span>`
        : "",
      effectiveProxy ? `<span>${tHtml("代理：{0}", escapeHtml(effectiveProxy))}</span>` : "",
    ]
      .filter(Boolean)
      .join("");
    const isDesktopBar = !isMobilePlatform(state.platform) && !isModal;
    const desktopDesktopExtraActions = `
      <button id="cue-refresh-status-btn" class="btn" type="button" title="${cueStageBusy ? t("校验中...") : t("刷新额度与连接状态")}" ${cueStageBusy ? "disabled" : ""}>${ICON_REFRESH}</button>
    `;
    const extraActions = isDesktopBar
      ? desktopDesktopExtraActions
      : `
      <button id="cue-refresh-status-btn" class="wx-hdr-btn icon-only" type="button" title="${cueStageBusy ? t("校验中...") : t("刷新额度与连接状态")}" ${cueStageBusy ? "disabled" : ""}>${ICON_REFRESH}</button>
      ${
        isCue
          ? `
            <button id="cue-browser-login-btn" class="wx-hdr-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重授")}</button>
            <button id="cue-toggle-paste-btn" class="wx-hdr-btn" type="button">Token</button>
          `
          : ""
      }
    `;
    const presence = resolveAccountPresence(state, acc);
    const presenceDotHtml = `<span class="wx-hdr-presence ${presence.state}" title="${escapeHtml(presence.label)}"></span>`;
    const modeSegHtml = !canSwitchWebView
      ? `<span class="wx-stage-mode-pill proto" title="${tHtml("{0} 原生协议通道", isCue ? "Cue" : isDot ? "Dot" : t("小豆"))}">${tHtml("⚡ 原生协议")}</span>`
      : `
        <div class="wx-mode-seg" role="group" aria-label="${tHtml("对话模式切换")}">
          <span class="wx-mode-opt active">${tHtml("⚡ 协议")}</span>
          <button id="direct-switch-webview-btn" class="wx-mode-opt" type="button" title="${tHtml("切换为网页隔离模式")}" ${cueStageBusy ? "disabled" : ""}>${tHtml("网页")}</button>
        </div>
      `;
    const quotaPillHtml =
      presence.state === "limited"
        ? `<span class="wx-stage-quota-pill critical">${tHtml("已限额{0}", presence.resetText ? ` · ${escapeHtml(presence.resetText)}` : "")}</span>`
        : cueQuotaLabel
          ? `<span class="wx-stage-quota-pill ${presence.state === "low" ? "low" : ""}" title="${escapeHtml(cueQuotaTitle)}">${escapeHtml(cueQuotaLabel)}</span>`
          : "";
    const limitBannerHtml =
      presence.state === "limited"
        ? `
          <div class="wx-limit-banner">
            <span>${tHtml("当前账号额度已耗尽{0}，建议切换同平台有余量账号。", presence.resetText ? `（${escapeHtml(presence.resetText)}）` : "")}</span>
            <button class="wx-limit-switch-btn" data-smart-switch-provider="${escapeHtml(acc.providerId)}" type="button">${tHtml("一键智能切号")}</button>
          </div>
        `
        : "";

    const cueAgents = isCue ? (acc.cueAgents ?? []) : [];
    const activeCueUid =
      acc.activeCueAgentUid && cueAgents.some((p) => p.agentUid === acc.activeCueAgentUid)
        ? acc.activeCueAgentUid
        : cueAgents[0]?.agentUid ?? "";
    const cueAgentBarHtml = isCue
      ? `
        <div class="cue-agent-bar">
          <div class="cue-agent-pills">
            <span class="cue-agent-bar-label">${tHtml("角色")}</span>
            ${
              cueAgents.length === 0
                ? `<span class="cue-agent-empty">${tHtml("未拉取 Agent，点右侧同步或直接发送自动创建")}</span>`
                : cueAgents
                    .map((ag) => {
                      const active = ag.agentUid === activeCueUid;
                      const kindTag = ag.isCustom ? t("自定义") : ag.isManus ? "Manus" : "Agent";
                      return `
                        <div class="cue-agent-pill-wrap ${active ? "active" : ""}">
                          <button class="cue-agent-pill-btn ${active ? "active" : ""}" data-select-cue-agent="${escapeHtml(ag.agentUid)}" type="button" title="${escapeHtml(ag.rolePrompt || ag.description || ag.name)}" ${cueStageBusy ? "disabled" : ""}>
                            <span class="cue-agent-tag">${escapeHtml(kindTag)}</span>
                            <span>${escapeHtml(ag.name)}</span>
                          </button>
                          ${
                            ag.isCustom
                              ? `<button class="cue-agent-del-btn" data-delete-cue-role="${escapeHtml(ag.agentUid)}" type="button" title="${tHtml("删除自定义角色")}" ${cueStageBusy ? "disabled" : ""}>×</button>`
                              : ""
                          }
                        </div>
                      `;
                    })
                    .join("")
            }
          </div>
          <div class="cue-agent-bar-ops">
            <button id="cue-sync-agents-btn" class="mini-link-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("同步 Agent")}</button>
            <button id="cue-toggle-role-form-btn" class="mini-link-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${cueRoleComposerOpen ? t("收起") : t("+ 角色")}</button>
          </div>
        </div>
        ${
          cueRoleComposerOpen
            ? `
              <div class="cue-role-composer">
                <div class="cue-role-composer-row">
                  <input id="cue-role-name-input" class="modal-input" maxlength="48" placeholder="${tHtml("角色名称（如：产品经理 / 审计员）")}" value="${escapeHtml(cueRoleNameDraft)}" ${cueStageBusy ? "disabled" : ""} />
                  ${
                    cueAgents.filter((a) => !a.isCustom).length > 0
                      ? `
                        <select id="cue-role-session-select" class="modal-input modal-select" ${cueStageBusy ? "disabled" : ""}>
                          <option value="">${tHtml("复用当前 Agent 会话")}</option>
                          ${cueAgents
                            .filter((a) => !a.isCustom)
                            .map(
                              (a) =>
                                `<option value="${escapeHtml(a.sessionUid)}" ${cueRoleSessionDraft === a.sessionUid ? "selected" : ""}>${tHtml("绑定 Agent：{0}", escapeHtml(a.name))}</option>`
                            )
                            .join("")}
                        </select>
                      `
                      : ""
                  }
                </div>
                <textarea id="cue-role-prompt-input" class="modal-textarea" rows="2" maxlength="2000" placeholder="${tHtml("角色设定指令（选填，例如：请始终站在严谨代码审计角度指出边界隐患与性能瓶颈）")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(cueRolePromptDraft)}</textarea>
                <div class="cue-role-composer-actions">
                  <button id="cue-role-cancel-btn" class="mini-btn" type="button">${tHtml("取消")}</button>
                  <button id="cue-role-save-btn" class="btn mini-test-btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("创建并切换")}</button>
                </div>
              </div>
            `
            : ""
        }
      `
      : "";

    return renderDirectChatShell(state, {
      providerId: acc.providerId,
      uuid: acc.uuid,
      displayName: localizeAccountAlias(acc.alias),
      avatarHtml: headerAvatar,
      badgeHtml: authBadge,
      subHtml,
      presenceDotHtml,
      modeSegHtml,
      quotaPillHtml,
      limitBannerHtml,
      cueAgentBarHtml,
      extraHeaderActionsHtml: extraActions,
      drawerHtml:
        isCue && cueShowTokenPaste
          ? `<div class="cue-direct-drawer">${pasteSection}</div>`
          : isDot && dotShowManualPaste
            ? `<div class="cue-direct-drawer">${dotPasteSection}</div>`
            : "",
      emptyTitle: isPureNative
        ? t("{0} 原生单聊已就绪", localizeProviderShortName(provider))
        : t("{0} 原生轻量单聊已就绪", localizeProviderShortName(provider)),
      emptyDesc: isCue
        ? t("直接发送消息即可与当前账号一对一对话，支持流式协议回复；也可切到左侧「群聊」多模型协同。")
        : isXiaodou
          ? t("已直连小豆 App 原生协议，支持实时流式单聊与多 Agent 群聊协作；无需打开任何网页。")
          : isDot
            ? t("已通过 OpenAI 官方 OAuth 授权直连 ChatGPT Dot，支持实时流式单聊与多 AI 群聊协同；无需打开网页。")
            : t("当前已关闭右侧网页视图以节省内存并避免跳转遮挡；涉及授权确认或复杂网页操作时，可随时点击右上角「切回网页端」。"),
      isModal,
      canSwitchWebView,
      logoutBtnHtml: isDesktopBar
        ? ""
        : isCue
          ? `<button id="cue-logout-btn" class="btn danger-outline" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出")}</button>`
          : isXiaodou
            ? `<button id="xiaodou-logout-btn" class="btn danger-outline" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出")}</button>`
            : isDot
              ? `<button id="dot-logout-btn" class="btn danger-outline" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("退出")}</button>`
              : "",
    });
  }

  if (isDot) {
    const isWaiting = state.dotBrowserWaitingUuid === acc.uuid;
    return `
      <div class="${isModal ? "modal-card cue-stage-modal" : "stage-card cue-stage-card"}" data-dot-uuid="${escapeHtml(acc.uuid)}">
        ${isModal ? `<div class="cue-modal-top"><span class="cue-modal-title">${tHtml("ChatGPT · Dot 协议账号")}</span><button id="modal-cancel-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">✕</button></div>` : ""}
        ${
          isWaiting
            ? `<div class="stage-logo-orbit"><span class="stage-orbit-ring"></span>${avatarHtml}</div>`
            : avatarHtml
        }
        <div class="cue-stage-heading">
          <div class="placeholder-title">${escapeHtml(localizeAccountAlias(acc.alias))}</div>
          ${authBadge}
        </div>
        <div class="placeholder-desc">
          ${
            isWaiting
              ? t("请在打开的系统浏览器中完成 OpenAI / ChatGPT 登录授权；完成后将自动回调 localhost:1455 并接入 Dot 原生协议。")
              : t("OpenAI 已禁止内嵌 WebView 登录；点击下方按钮将在系统浏览器完成官方 OAuth 授权并自动回传凭据（支持多号无痕登录与代理线路）。")
          }
        </div>
        ${isWaiting ? `<div class="progress-track"><div class="progress-bar"></div></div>` : ""}
        <div class="cue-meta-rows">
          ${effectiveProxy ? `<div class="modal-hint">${tHtml("协议代理：")}<code>${escapeHtml(effectiveProxy)}</code></div>` : ""}
        </div>
        ${cueStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
        <div class="cue-stage-actions">
          ${
            isWaiting
              ? `<button id="dot-browser-login-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("重新打开浏览器")}</button>
                 ${state.dotOauthAuthorizeUrl ? `<button id="dot-copy-oauth-url-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("复制授权链接（无痕多号）")}</button>` : ""}
                 <button id="dot-cancel-waiting-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("取消等待")}</button>`
              : `<button id="dot-browser-login-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("正在发起授权...") : t("打开系统浏览器授权登录")}</button>
                 <button id="dot-toggle-paste-btn" class="btn" type="button">${tHtml("手动粘贴回调 / Token")}</button>`
          }
          ${canSwitchWebView ? `<button class="btn" data-provider-id="${escapeHtml(acc.providerId)}" data-toggle-lightweight-uuid="${escapeHtml(acc.uuid)}" data-lightweight-enabled="1" type="button">${tHtml("切换网页隔离模式")}</button>` : ""}
        </div>
        ${isWaiting && !dotShowManualPaste ? `<div class="cue-stage-actions"><button id="dot-toggle-paste-btn" class="mini-link-btn" type="button">${tHtml("浏览器未自动跳回？手动粘贴回调链接 / Token")}</button></div>` : ""}
        ${dotPasteSection}
        <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
      </div>
    `;
  }

  if (isXiaodou) {
    const qr = xiaodouQrState?.uuid === acc.uuid ? xiaodouQrState : null;
    const qrStatus = qr?.status ?? "loading";
    const qrFailed = qrStatus === "expired" || qrStatus === "refused" || qrStatus === "error";
    const qrStatusLabel =
      qrStatus === "scanned"
        ? t("已扫码，请在手机端确认登录")
        : qrStatus === "confirmed"
          ? t("正在同步小豆账号信息…")
          : qr?.message
            ? tBackend(qr.message)
            : qrStatus === "loading"
              ? t("正在获取小豆登录二维码…")
              : t("请使用手机抖音 / 豆包 / 小豆 App 扫码");
    const smsTabHtml = `
      <div class="xiaodou-sms-form">
        <div class="cue-stage-desc" style="margin:0;">${tHtml("点击下方按钮打开小豆官方安全认证窗口，使用手机号 + 验证码登录；成功后自动关闭窗口并切入纯原生小豆对话。")}</div>
        ${xiaodouSmsHint ? `<div id="xiaodou-sms-hint" class="xiaodou-sms-hint">${escapeHtml(tBackend(xiaodouSmsHint))}</div>` : ""}
        <div class="cue-stage-actions">
          <button id="xiaodou-sso-login-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("手机号 + 验证码登录")}</button>
          <button id="xiaodou-check-login-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("已完成登录，立即同步")}</button>
        </div>
      </div>
    `;
    const qrTabHtml = `
      <div class="xiaodou-qr-wrap">
        <div class="xiaodou-qr-box">
          ${
            qr?.qrDataUrl
              ? `<img src="${escapeHtml(qr.qrDataUrl)}" alt="${tHtml("小豆登录二维码")}" class="xiaodou-qr-img" draggable="false" />`
              : `<div class="xiaodou-qr-loading"><span class="avatar-spinner"></span><span>${tHtml("加载中…")}</span></div>`
          }
          ${
            qrStatus === "scanned"
              ? `<div class="xiaodou-qr-mask"><span>${tHtml("✓ 已扫码")}</span><span>${tHtml("请在手机确认")}</span></div>`
              : qrFailed
                ? `<div class="xiaodou-qr-mask"><span>${qrStatus === "expired" ? t("二维码已过期") : qrStatus === "refused" ? t("已取消登录") : t("获取失败")}</span></div>`
                : ""
          }
        </div>
        <div class="xiaodou-qr-status ${qrFailed ? "err" : ""}">${escapeHtml(qrStatusLabel)}</div>
      </div>
      <div class="cue-stage-actions">
        <button id="xiaodou-qr-refresh-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("刷新二维码")}</button>
      </div>
    `;
    const cookieTabHtml = `
      <div class="cue-token-box">
        <div class="cue-token-head">
          <span>${tHtml("导入 Cookie（支持 Netscape / JSON / Cookie Header）")}</span>
        </div>
        <textarea id="xiaodou-cookie-input" class="modal-textarea compact-cookie-textarea" rows="3" placeholder="${tHtml("粘贴包含 sessionid / sid_tt 的 Cookie...")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(xiaodouCookieDraft)}</textarea>
        <div class="cue-stage-actions">
          <button id="xiaodou-import-cookie-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("验证中...") : t("验证并登录")}</button>
        </div>
      </div>
    `;
    const tabBodyHtml =
      xiaodouLoginTab === "qr"
        ? qrTabHtml
        : xiaodouLoginTab === "cookie"
          ? cookieTabHtml
          : smsTabHtml;
    return `
      <div class="${isModal ? "modal-card cue-stage-modal" : "stage-card cue-stage-card"}" data-xiaodou-uuid="${escapeHtml(acc.uuid)}">
        ${isModal ? `<div class="cue-modal-top"><span class="cue-modal-title">${tHtml("小豆协议账号")}</span><button id="modal-cancel-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">✕</button></div>` : ""}
        ${avatarHtml}
        <div class="cue-stage-heading">
          <div class="placeholder-title">${escapeHtml(localizeAccountAlias(acc.alias))}</div>
          ${authBadge}
        </div>
        <div class="placeholder-desc">
          ${tHtml("小豆为纯原生协议通道（无需打开豆包网页端）。请选择手机号验证码、手机扫码或导入 Cookie 完成登录。")}
        </div>
        <div class="xiaodou-login-tabs" role="tablist" aria-label="${tHtml("小豆登录方式")}">
          <button class="xiaodou-login-tab ${xiaodouLoginTab === "sms" ? "active" : ""}" data-xiaodou-tab="sms" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("手机验证码")}</button>
          <button class="xiaodou-login-tab ${xiaodouLoginTab === "qr" ? "active" : ""}" data-xiaodou-tab="qr" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("扫码登录")}</button>
          <button class="xiaodou-login-tab ${xiaodouLoginTab === "cookie" ? "active" : ""}" data-xiaodou-tab="cookie" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("Cookie 导入")}</button>
        </div>
        ${tabBodyHtml}
        <div class="cue-meta-rows">
          ${effectiveProxy ? `<div class="modal-hint">${tHtml("协议代理：")}<code>${escapeHtml(effectiveProxy)}</code></div>` : ""}
        </div>
        ${cueStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
        <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
      </div>
    `;
  }

  const primaryActions = supportsNativeSheet
    ? `
        <div class="cue-stage-actions">
          <button id="cue-browser-login-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("正在等待默认浏览器授权...") : t("打开默认浏览器登录")}</button>
          <button id="cue-open-ext-btn" class="btn" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("手动打开登录页")}</button>
        </div>
      `
    : `
        <div class="cue-stage-actions">
          <button id="cue-open-ext-btn" class="btn primary" type="button" ${cueStageBusy ? "disabled" : ""}>${tHtml("打开系统浏览器登录")}</button>
        </div>
      `;

  return `
    <div class="${isModal ? "modal-card cue-stage-modal" : "stage-card cue-stage-card"}" data-cue-uuid="${escapeHtml(acc.uuid)}">
      ${isModal ? `<div class="cue-modal-top"><span class="cue-modal-title">${tHtml("Cue 协议账号")}</span><button id="modal-cancel-btn" class="ghost-icon-btn" type="button" aria-label="${tHtml("关闭")}">✕</button></div>` : ""}
      ${avatarHtml}
      <div class="cue-stage-heading">
        <div class="placeholder-title">${escapeHtml(localizeAccountAlias(acc.alias))}</div>
        ${authBadge}
      </div>
      <div class="placeholder-desc">
        ${
          supportsNativeSheet
            ? state.platform === "ios"
              ? t("Cue 无网页端应用；点击下方按钮将拉起系统授权弹窗，完成后自动回传凭据。")
              : t("Cue 无网页端应用；点击下方按钮将在系统默认浏览器新建标签页授权（可复用 Chrome 已登录的 Google 账号），完成后自动回传凭据。")
            : t("Cue 无网页端应用；请先点击打开系统浏览器完成登录，再粘贴 cue_session_id 或回调链接接入协议通道。")
        }
      </div>
      <div class="cue-meta-rows">
        ${cookieInfo ? `<div class="cookie-detail-box ${cookieInfo.tone}" title="${escapeHtml(cookieInfo.tooltip)}"><span class="cookie-expiry-dot"></span><span>${escapeHtml(cookieInfo.detailText)}</span></div>` : ""}
        ${effectiveProxy ? `<div class="modal-hint">${tHtml("协议代理：")}<code>${escapeHtml(effectiveProxy)}</code></div>` : ""}
      </div>
      ${cueStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
      ${primaryActions}
      ${pasteSection}
      <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(acc.providerId)}" data-remove-uuid="${escapeHtml(acc.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
    </div>
  `;
}

function renderRightStage(state: ManagerSnapshot, provider: ProviderInfo): string {
  const switchingKey = effectiveSwitchingKey(state);
  const switchingAcc = switchingKey
    ? state.accounts.find(
        (a) => a.providerId === switchingKey.providerId && a.uuid === switchingKey.uuid
      )
    : undefined;

  if (switchingKey) {
    const targetName = switchingAcc
      ? localizeAccountAlias(switchingAcc.alias)
      : localizeProviderShortName(provider);
    return `
      <main class="right-placeholder">
        <div class="stage-card">
          <div class="stage-logo-orbit">
            <span class="stage-orbit-ring"></span>
            <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
          </div>
          <div class="placeholder-title">${tHtml("正在加载「{0}」", escapeHtml(targetName))}</div>
          <div class="placeholder-desc">${tHtml("首次打开正在渲染 {0} 页面，加载完成后再次切换将瞬间直达…", escapeHtml(localizeProviderShortName(provider)))}</div>
          <div class="progress-track"><div class="progress-bar"></div></div>
        </div>
      </main>
    `;
  }

  if (state.activeAccount?.providerId === "api" || state.activeAccount?.providerId === "cli") {
    const activeExt = (state.externalAgents ?? []).find(
      (e) => e.id === state.activeAccount?.uuid
    );
    if (activeExt) {
      return renderExternalDirectStageCard(state, activeExt, false);
    }
  }

  if (provider.id === "cue" && state.activeAccount?.providerId === "cue") {
    const activeCue = state.accounts.find(
      (a) => a.providerId === "cue" && a.uuid === state.activeAccount?.uuid
    );
    if (activeCue) {
      if (activeCue.authState === "authenticated") {
        return renderNativeDirectStageCard(state, provider, activeCue, false);
      }
      if (state.cueBrowserWaitingUuid === activeCue.uuid) {
        return `
          <main class="right-placeholder">
            <div class="stage-card cue-stage-card" data-cue-uuid="${escapeHtml(activeCue.uuid)}">
              <div class="stage-logo-orbit">
                <span class="stage-orbit-ring"></span>
                <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
              </div>
              <div class="placeholder-title">${tHtml("正在等待系统浏览器完成 Google 授权…")}</div>
              <div class="placeholder-desc">${tHtml("请在默认浏览器中选择 Google 账号并确认返回「叠号」，授权完成后将自动接入原生协议单聊。")}</div>
              <div class="progress-track"><div class="progress-bar"></div></div>
              ${cueStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(cueStageError))}</div>` : ""}
              <div class="cue-stage-actions">
                <button id="cue-cancel-waiting-btn" class="btn primary" type="button">${tHtml("返回登录页")}</button>
                <button id="cue-toggle-paste-btn" class="btn" type="button">${tHtml("粘贴 Token")}</button>
              </div>
              ${
                cueShowTokenPaste
                  ? `
                    <div class="cue-token-box">
                      <div class="cue-token-head">
                        <span>${tHtml("粘贴 Cue Token / 回调 URL / Cookie")}</span>
                        <button id="cue-toggle-paste-btn-close" class="mini-link-btn" type="button">${tHtml("收起")}</button>
                      </div>
                      <textarea id="cue-token-input" class="modal-textarea compact-cookie-textarea" rows="2" placeholder="${tHtml("粘贴 cue://...token=...、cue_session_id 或 Cookie JSON")}" ${cueStageBusy ? "disabled" : ""}>${escapeHtml(cueTokenDraft)}</textarea>
                      <div class="cue-token-actions">
                        <button id="cue-import-token-btn" class="btn mini-test-btn" type="button" ${cueStageBusy ? "disabled" : ""}>${cueStageBusy ? t("验证中...") : t("验证并写入")}</button>
                      </div>
                    </div>
                  `
                  : ""
              }
              <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(activeCue.providerId)}" data-remove-uuid="${escapeHtml(activeCue.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
            </div>
          </main>
        `;
      }
      return `<main class="right-placeholder">${renderNativeDirectStageCard(state, provider, activeCue, false)}</main>`;
    }
  }

  if (state.selectedProviderId === "hark") {
    const activeHark = state.accounts.find(
      (a) => a.providerId === "hark" && a.uuid === state.activeAccount?.uuid
    );
    if (activeHark && state.harkBrowserWaitingUuid === activeHark.uuid) {
      return `
        <main class="right-placeholder">
          <div class="stage-card cue-stage-card" data-hark-uuid="${escapeHtml(activeHark.uuid)}">
            <div class="cue-stage-spinner">
              <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
            </div>
            <div class="placeholder-title">${tHtml("正在等待系统浏览器完成授权…")}</div>
            <div class="placeholder-desc">${tHtml("请在默认浏览器中选择登录账号，授权完成后将自动同步会话并返回「叠号」。")}</div>
            <div class="progress-track"><div class="progress-bar"></div></div>
            ${harkStageError ? `<div class="update-error-box" role="alert">${escapeHtml(tBackend(harkStageError))}</div>` : ""}
            <div class="cue-stage-actions">
              <button id="hark-cancel-waiting-btn" class="btn primary" type="button" ${harkStageBusy ? "disabled" : ""}>${tHtml("返回登录页")}</button>
              <button id="hark-reopen-browser-btn" class="btn" type="button" ${harkStageBusy ? "disabled" : ""}>${tHtml("重新打开默认浏览器")}</button>
            </div>
            <div class="cue-stage-danger-row"><button class="mini-link-btn danger" data-provider-id="${escapeHtml(activeHark.providerId)}" data-remove-uuid="${escapeHtml(activeHark.uuid)}" type="button">${tHtml("移除该账号")}</button></div>
          </div>
        </main>
      `;
    }
  }

  if (provider.id === "xiaodou" && state.activeAccount?.providerId === "xiaodou") {
    const activeXd = state.accounts.find(
      (a) => a.providerId === "xiaodou" && a.uuid === state.activeAccount?.uuid
    );
    if (activeXd) {
      if (activeXd.authState === "authenticated") {
        return renderNativeDirectStageCard(state, provider, activeXd, false);
      }
      return `
        <main class="right-placeholder">
          ${renderNativeDirectStageCard(state, provider, activeXd, false)}
        </main>
      `;
    }
  }

  if (provider.id === "dot" && state.activeAccount?.providerId === "dot") {
    const activeDot = state.accounts.find(
      (a) => a.providerId === "dot" && a.uuid === state.activeAccount?.uuid
    );
    if (activeDot && usesNativeDirectStage(activeDot)) {
      if (activeDot.authState === "authenticated") {
        return renderNativeDirectStageCard(state, provider, activeDot, false);
      }
      return `
        <main class="right-placeholder">
          ${renderNativeDirectStageCard(state, provider, activeDot, false)}
        </main>
      `;
    }
  }

  if (
    (provider.id === "hark" || provider.id === "muse") &&
    state.activeAccount?.providerId === provider.id
  ) {
    const activeAcc = state.accounts.find(
      (a) => a.providerId === provider.id && a.uuid === state.activeAccount?.uuid
    );
    if (usesNativeDirectStage(activeAcc)) {
      return renderNativeDirectStageCard(state, provider, activeAcc!, false);
    }
  }

  if (!provider.enabled) {
    return `
      <main class="right-placeholder">
        <div class="stage-card">
          <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
          <div class="placeholder-title">${tHtml("{0} · 待接入", escapeHtml(localizeProviderName(provider)))}</div>
          <div class="placeholder-desc">${tHtml("首版暂未启用应用内嵌会话。访问官网不会覆盖上次已打开的账号记录。")}</div>
          <button id="stage-open-site-btn" class="btn primary" type="button">${tHtml("打开 {0} 官网", escapeHtml(localizeProviderShortName(provider)))}</button>
        </div>
      </main>
    `;
  }

  return `
    <main class="right-placeholder">
      <div class="stage-card">
        <div class="stage-logo-tile">${renderProviderLogo(provider)}</div>
        <div class="placeholder-title">${escapeHtml(localizeProviderName(provider))}</div>
        <div class="placeholder-desc">${tHtml("从左侧选择一个账号进入对话，或新建账号开启独立隔离登录。")}</div>
        <button id="stage-add-btn" class="btn primary" type="button">${tHtml("+ 新增 {0} 账号", escapeHtml(localizeProviderShortName(provider)))}</button>
      </div>
    </main>
  `;
}

async function openCreateGroupModal(state: ManagerSnapshot): Promise<void> {
  await setModal({
    kind: "group",
    nameDraft: t("群聊 {0}", state.groupChats.length + 1),
    selectedMembers: [],
  });
}

async function openEditGroupModal(group: GroupChatRecord): Promise<void> {
  await setModal({
    kind: "group",
    group,
    nameDraft: group.name,
    selectedMembers: group.members.map((m) => ({ providerId: m.providerId, uuid: m.uuid })),
  });
}

async function openGroupKnowledgeModal(
  group: GroupChatRecord,
  tab: "context" | "skills" | "roles" | "adapters" = "context"
): Promise<void> {
  await setModal({
    kind: "group-knowledge",
    group,
    tab,
    contextDraft: group.sharedContext ?? "",
    skillsDraft: (group.sharedSkills ?? []).map((s) => ({ ...s })),
    rolesDraft: (group.memberRoles ?? []).map((r) => ({
      member: { ...r.member },
      role: r.role,
      cueAgentUid: r.cueAgentUid ?? null,
    })),
    skillNameDraft: "",
    skillDescDraft: "",
    skillContentDraft: "",
    editingSkillId: null,
    adaptersSnap: null,
    adaptersJsonDraft: "",
    adaptersLoaded: false,
  });
}

async function openBrainModal(initialTab: "model" | "computer" | "mcp" = "model"): Promise<void> {
  const cu = snapshot?.settings.computerUse;
  const lm = snapshot?.settings.localMcp;
  const isDesktop = !isMobilePlatform(snapshot?.platform);
  const brain = snapshot
    ? getConfiguredLocalBrainAgent(snapshot)
    : undefined;
  const defaultBrainId = isDesktop ? BUILTIN_BRAIN_AGENT_ID : MOBILE_BRAIN_AGENT_ID;
  const targetModal: Extract<ModalMode, { kind: "brain" }> = {
    kind: "brain",
    tab: isDesktop ? initialTab : "model",
    nameDraft: brain?.name ?? (isDesktop ? t("内置大脑") : t("本机内置大脑")),
    baseUrlDraft: brain?.baseUrl ?? "",
    apiKeyDraft: brain?.apiKey ?? "",
    modelDraft: brain?.model ?? "",
    providerPresetDraft: brain?.providerPreset ?? "",
    supportsVisionDraft: brain ? Boolean(brain.supportsVision) : true,
    fetchedModels: [],
    cuEnabledDraft: Boolean(cu?.enabled),
    cuApprovalModeDraft: cu?.approvalMode ?? "auto_gui_ask_shell",
    cuMaxStepsDraft: cu?.maxSteps ?? 0,
    cuBlocklistDraft: (cu?.appBlocklist ?? [
      "Keychain Access",
      "1Password",
      "Bitwarden",
      "Passwords",
      "System Settings",
    ]).join("\n"),
    cuAllowRemoteControlDraft: Boolean(cu?.allowRemoteControl),
    localBrainIdDraft: brain?.id ?? defaultBrainId,
    cuPerms: null,
    localMcpEnabledDraft: Boolean(lm?.enabled),
    localMcpPortDraft: lm?.port ?? 19732,
    localMcpStatus: null,
    mcpNameDraft: "",
    mcpTransportDraft: "stdio",
    mcpCommandDraft: "",
    mcpArgsDraft: "",
    mcpUrlDraft: "",
    mcpTokenDraft: "",
    mcpTestResults: {},
  };
  await setModal(targetModal);
  if (!isMobilePlatform(snapshot?.platform)) {
    try {
      const [perms, mcpSt] = await Promise.all([
        invoke<DesktopPermissionStatus>("check_desktop_control_permissions"),
        invoke<LocalMcpStatus>("get_local_mcp_status"),
      ]);
      if (modal === targetModal) {
        targetModal.cuPerms = perms;
        targetModal.localMcpStatus = mcpSt;
        targetModal.localMcpEnabledDraft = mcpSt.enabled;
        targetModal.localMcpPortDraft = mcpSt.port;
        rerenderPreservingScroll();
      }
    } catch {}
  }
}

async function openExternalAgentsModal(editAgent?: ExternalAgentRecord): Promise<void> {
  const targetModal: Extract<ModalMode, { kind: "external-agents" }> = {
    kind: "external-agents",
    editingId: editAgent?.id ?? null,
    formKind: editAgent?.kind ?? "openai_api",
    nameDraft: editAgent?.name ?? "",
    baseUrlDraft: editAgent?.baseUrl ?? "",
    apiKeyDraft: editAgent?.apiKey ?? "",
    modelDraft: editAgent?.model ?? "",
    commandDraft: editAgent?.command ?? "",
    argsDraft: editAgent ? editAgent.args.join(" ") : "",
    workdirDraft: editAgent?.workdir ?? "",
    providerPresetDraft: editAgent?.providerPreset ?? "",
    supportsVisionDraft: Boolean(editAgent?.supportsVision),
    enableComputerUseDraft: Boolean(editAgent?.enableComputerUse),
    fetchedModels: [],
  };
  await setModal(targetModal);
}

function isAsciiWordChar(ch: string | undefined): boolean {
  return Boolean(ch && /^[A-Za-z0-9_]$/.test(ch));
}

const ALL_MENTION_KEYWORDS = ["全体成员", "所有人", "全体", "all"];

function memberProviderTag(providerId: string): string {
  if (providerId === "muse") return "Muse";
  if (providerId === "hark") return "Hark";
  if (providerId === "cue") return "Cue";
  if (providerId === "xiaodou") return t("小豆");
  if (providerId === "dot") return "Dot";
  if (providerId === "api") return "API";
  if (providerId === "cli") return "CLI";
  return providerId;
}

function scanTextMentions<T extends { alias: string; providerShort?: string; key?: AccountKey }>(
  text: string,
  members: T[]
): Array<{ start: number; end: number; isAll: boolean; member?: T }> {
  const tokenEntries: Array<{ token: string; member: T }> = [];
  for (const m of members) {
    const trimmed = m.alias.trim();
    if (!trimmed) continue;
    const tag = m.providerShort ?? (m.key ? memberProviderTag(m.key.providerId) : "");
    if (tag) {
      if (m.key) {
        const shortId = m.key.uuid.slice(0, 6);
        if (shortId) {
          tokenEntries.push({ token: `${trimmed}(${tag}#${shortId})`, member: m });
          tokenEntries.push({ token: `${trimmed}#${shortId}`, member: m });
        }
      }
      tokenEntries.push({ token: `${trimmed}(${tag})`, member: m });
      tokenEntries.push({ token: `${tag}:${trimmed}`, member: m });
    }
    tokenEntries.push({ token: trimmed, member: m });
  }
  tokenEntries.sort((a, b) => b.token.length - a.token.length);
  const hits: Array<{ start: number; end: number; isAll: boolean; member?: T }> = [];
  let i = 0;
  while (i < text.length) {
    if (text[i] !== "@" || (i > 0 && isAsciiWordChar(text[i - 1]))) {
      i += 1;
      continue;
    }
    const rest = text.slice(i + 1);
    const restLower = rest.toLowerCase();
    let matched = false;
    for (const kw of ALL_MENTION_KEYWORDS) {
      if (restLower.startsWith(kw)) {
        const after = rest[kw.length];
        if (!isAsciiWordChar(after)) {
          hits.push({ start: i, end: i + 1 + kw.length, isAll: true });
          i += 1 + kw.length;
          matched = true;
          break;
        }
      }
    }
    if (matched) continue;
    for (const item of tokenEntries) {
      const alias = item.token;
      if (restLower.startsWith(alias.toLowerCase())) {
        const after = rest[alias.length];
        const lastAliasChar = alias[alias.length - 1];
        if (!(isAsciiWordChar(lastAliasChar) && isAsciiWordChar(after))) {
          hits.push({ start: i, end: i + 1 + alias.length, isAll: false, member: item.member });
          i += 1 + alias.length;
          matched = true;
          break;
        }
      }
    }
    if (!matched) {
      i += 1;
    }
  }
  return hits;
}

function formatDisambiguatedMentionLabel(
  alias: string,
  tag: string,
  uuid: string | undefined,
  members: Array<{ alias: string; providerShort?: string; key?: AccountKey }>
): string {
  const cleanAlias = alias.trim();
  const aliasLow = cleanAlias.toLowerCase();
  const sameAliasCount = members.filter((m) => m.alias.trim().toLowerCase() === aliasLow).length;
  if (sameAliasCount <= 1 || !tag) {
    return cleanAlias;
  }
  const sameProviderAliasCount = members.filter((m) => {
    const mTag = m.providerShort ?? (m.key ? memberProviderTag(m.key.providerId) : "");
    return m.alias.trim().toLowerCase() === aliasLow && mTag === tag;
  }).length;
  if (sameProviderAliasCount <= 1 || !uuid) {
    return `${cleanAlias}(${tag})`;
  }
  return `${cleanAlias}(${tag}#${uuid.slice(0, 6)})`;
}

function extractComposerAtMentions(
  text: string,
  members: Array<{ key: AccountKey; alias: string; providerShort?: string }>
): { hasMention: boolean; isAll: boolean; targets: AccountKey[]; labels: string[] } {
  const hits = scanTextMentions(text, members);
  if (hits.length === 0) {
    return { hasMention: false, isAll: false, targets: [], labels: [] };
  }
  if (hits.some((h) => h.isAll)) {
    return { hasMention: true, isAll: true, targets: [], labels: [t("全体成员")] };
  }
  const targets: AccountKey[] = [];
  const labels: string[] = [];
  for (const h of hits) {
    if (h.member && !targets.some((t) => sameAccountKey(t, h.member!.key))) {
      targets.push(h.member.key);
      const tag = h.member.providerShort ?? memberProviderTag(h.member.key.providerId);
      labels.push(
        formatDisambiguatedMentionLabel(h.member.alias, tag, h.member.key.uuid, members)
      );
    }
  }
  return { hasMention: targets.length > 0, isAll: false, targets, labels };
}

function renderPlainTextWithMentions(content: string, memberAliases: string[]): string {
  const hits = scanTextMentions(
    content,
    memberAliases.map((alias) => ({ alias }))
  );
  if (hits.length === 0) {
    return escapeHtml(content);
  }
  let out = "";
  let cursor = 0;
  for (const hit of hits) {
    if (hit.start > cursor) {
      out += escapeHtml(content.slice(cursor, hit.start));
    }
    out += `<span class="group-mention-tag">${escapeHtml(content.slice(hit.start, hit.end))}</span>`;
    cursor = hit.end;
  }
  if (cursor < content.length) {
    out += escapeHtml(content.slice(cursor));
  }
  return out;
}

function renderInlineMarkdown(text: string, memberAliases: string[]): string {
  const codeSegments = text.split(/(`[^`\n]+`)/g);
  return codeSegments
    .map((seg) => {
      if (seg.startsWith("`") && seg.endsWith("`") && seg.length >= 2) {
        return `<code class="md-inline-code">${escapeHtml(seg.slice(1, -1))}</code>`;
      }
      const linkSegments = seg.split(/(\[[^\]\n]+\]\(https?:\/\/[^\s)]+\))/g);
      return linkSegments
        .map((part) => {
          const lm = /^\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)$/.exec(part);
          if (lm) {
            return `<a class="md-link" href="${escapeHtml(lm[2])}" target="_blank" rel="noopener noreferrer">${renderPlainTextWithMentions(lm[1], memberAliases)}</a>`;
          }
          const urlSegments = part.split(/(https?:\/\/[^\s<>\]"']+)/g);
          return urlSegments
            .map((uSeg) => {
              if (/^https?:\/\//i.test(uSeg)) {
                let cleanUrl = uSeg;
                let tail = "";
                const punctMatch = /([.,;:!?。，；：！？】）》」』>]+)$/.exec(cleanUrl);
                if (punctMatch) {
                  cleanUrl = cleanUrl.slice(0, -punctMatch[1].length);
                  tail = punctMatch[1];
                }
                while (cleanUrl.endsWith(")")) {
                  const opens = (cleanUrl.match(/\(/g) ?? []).length;
                  const closes = (cleanUrl.match(/\)/g) ?? []).length;
                  if (closes > opens) {
                    cleanUrl = cleanUrl.slice(0, -1);
                    tail = ")" + tail;
                  } else {
                    break;
                  }
                }
                if (/^https?:\/\/\S+$/i.test(cleanUrl)) {
                  return `<a class="md-link" href="${escapeHtml(cleanUrl)}" target="_blank" rel="noopener noreferrer">${escapeHtml(cleanUrl)}</a>${escapeHtml(tail)}`;
                }
              }
              let html = renderPlainTextWithMentions(uSeg, memberAliases);
              html = html.replace(/\*\*([^*\n]+)\*\*/g, "<strong>$1</strong>");
              html = html.replace(/~~([^~\n]+)~~/g, "<del>$1</del>");
              html = html.replace(/(^|[^*])\*([^*\n]+)\*(?!\*)/g, "$1<em>$2</em>");
              return html;
            })
            .join("");
        })
        .join("");
    })
    .join("");
}

function renderMarkdownBlocks(segment: string, memberAliases: string[]): string {
  const lines = segment.split("\n");
  const out: string[] = [];
  let i = 0;
  const isTableRow = (s: string) => /^\s*\|.+\|\s*$/.test(s);
  const isTableSep = (s: string) => /^\s*\|?[\s:|-]+\|\s*$/.test(s);

  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
      continue;
    }
    if (/^\s*(?:-{3,}|_{3,}|\*{3,})\s*$/.test(line)) {
      out.push(`<hr class="md-hr" />`);
      i++;
      continue;
    }
    const hm = /^\s*(#{1,6})\s+(.+?)\s*$/.exec(line);
    if (hm) {
      const level = hm[1].length;
      out.push(`<h${level} class="md-h md-h${level}">${renderInlineMarkdown(hm[2], memberAliases)}</h${level}>`);
      i++;
      continue;
    }
    if (i + 1 < lines.length && isTableRow(line) && isTableSep(lines[i + 1])) {
      const parseRow = (r: string) =>
        r
          .trim()
          .replace(/^\|/, "")
          .replace(/\|$/, "")
          .split("|")
          .map((c) => c.trim());
      const headers = parseRow(line);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && isTableRow(lines[i])) {
        rows.push(parseRow(lines[i]));
        i++;
      }
      out.push(
        `<div class="md-table-wrap"><table class="md-table"><thead><tr>${headers
          .map((h) => `<th>${renderInlineMarkdown(h, memberAliases)}</th>`)
          .join("")}</tr></thead><tbody>${rows
          .map(
            (r) =>
              `<tr>${headers
                .map((_, idx) => `<td>${renderInlineMarkdown(r[idx] ?? "", memberAliases)}</td>`)
                .join("")}</tr>`
          )
          .join("")}</tbody></table></div>`
      );
      continue;
    }
    if (/^\s*>\s?/.test(line)) {
      const qLines: string[] = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i])) {
        qLines.push(lines[i].replace(/^\s*>\s?/, ""));
        i++;
      }
      out.push(`<blockquote class="md-quote">${renderInlineMarkdown(qLines.join("\n"), memberAliases)}</blockquote>`);
      continue;
    }
    if (/^\s*[-*+]\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*[-*+]\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*[-*+]\s+/, ""));
        i++;
      }
      out.push(
        `<ul class="md-list">${items
          .map((it) => `<li>${renderInlineMarkdown(it, memberAliases)}</li>`)
          .join("")}</ul>`
      );
      continue;
    }
    if (/^\s*\d+\.\s+/.test(line)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(lines[i].replace(/^\s*\d+\.\s+/, ""));
        i++;
      }
      out.push(
        `<ol class="md-list">${items
          .map((it) => `<li>${renderInlineMarkdown(it, memberAliases)}</li>`)
          .join("")}</ol>`
      );
      continue;
    }
    const pLines: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !/^\s*(?:#{1,6}\s+|>\s?|[-*+]\s+|\d+\.\s+|(?:-{3,}|_{3,}|\*{3,})\s*$)/.test(lines[i]) &&
      !(i + 1 < lines.length && isTableRow(lines[i]) && isTableSep(lines[i + 1]))
    ) {
      pLines.push(lines[i]);
      i++;
    }
    out.push(`<p class="md-p">${renderInlineMarkdown(pLines.join("\n"), memberAliases)}</p>`);
  }
  return out.join("");
}

function renderMessageTextWithMentions(content: string, memberAliases: string[]): string {
  const normalized = content.replace(/\r\n/g, "\n");
  const fenceRegex = /```([a-zA-Z0-9_.+-]*)[ \t]*\n([\s\S]*?)```/g;
  let out = "";
  let cursor = 0;
  let match: RegExpExecArray | null;
  while ((match = fenceRegex.exec(normalized)) !== null) {
    if (match.index > cursor) {
      out += renderMarkdownBlocks(normalized.slice(cursor, match.index), memberAliases);
    }
    const lang = match[1]?.trim() || "text";
    const code = match[2].replace(/\n$/, "");
    out += `<div class="md-code-block"><div class="md-code-head"><span class="md-code-lang">${escapeHtml(lang)}</span><button class="md-copy-code-btn" type="button">${tHtml("复制代码")}</button></div><pre class="md-pre"><code>${escapeHtml(code)}</code></pre></div>`;
    cursor = match.index + match[0].length;
  }
  const tail = normalized.slice(cursor);
  const openMatch = /```([a-zA-Z0-9_.+-]*)[ \t]*\n([\s\S]*)$/.exec(tail);
  if (openMatch) {
    const before = tail.slice(0, openMatch.index);
    if (before) {
      out += renderMarkdownBlocks(before, memberAliases);
    }
    const lang = openMatch[1]?.trim() || "text";
    const code = openMatch[2];
    out += `<div class="md-code-block"><div class="md-code-head"><span class="md-code-lang">${escapeHtml(lang)}</span><button class="md-copy-code-btn" type="button">${tHtml("复制代码")}</button></div><pre class="md-pre"><code>${escapeHtml(code)}</code></pre></div>`;
  } else if (tail) {
    out += renderMarkdownBlocks(tail, memberAliases);
  }
  return out || renderPlainTextWithMentions(content, memberAliases);
}

function formatReviewStageChain(labels: string[]): string {
  if (labels.length < 2) return "";
  return labels
    .map((label, idx) => {
      const stage =
        idx === 0
          ? t("初稿")
          : idx === labels.length - 1 && labels.length >= 3
            ? t("综合定稿")
            : t("交叉评审");
      return `${label}（${stage}）`;
    })
    .join(" → ");
}

function formatComposerHintText(
  draft: string,
  selectedTargets: AccountKey[],
  members: Array<{ key: AccountKey; alias: string; categoryId: string }>,
  workflowMode: GroupWorkflowMode = "parallel",
  maxRelayHops = 2,
  selectedAutoChannels: Array<{ id: string; label: string }> = []
): string {
  const inline = extractComposerAtMentions(draft, members);
  const modeSuffix =
    workflowMode === "commander"
      ? t(" · 指挥官派活（最多 {0} 轮）", maxRelayHops)
      : workflowMode === "review"
        ? t(" · 评审流（初稿 → 评审 → 定稿）")
        : workflowMode === "a2a_relay"
          ? t(" · A2A接力（最多 {0} 跳）", maxRelayHops)
          : "";
  if (inline.hasMention) {
    if (inline.isAll) {
      return t("检测到 @全体成员：将按排队限流向全员转发{0}", modeSuffix);
    }
    const inlineCats = new Set(
      inline.targets
        .map((tk) => members.find((m) => sameAccountKey(m.key, tk))?.categoryId)
        .filter((x): x is string => Boolean(x))
    );
    const extraAuto = selectedAutoChannels.filter((c) => !inlineCats.has(c.id));
    if (workflowMode === "review") {
      const reviewLabels = [
        ...inline.labels.map((l) => `@${l}`),
        ...extraAuto.map((c) => t("{0}(自动)", c.label)),
      ];
      if (reviewLabels.length >= 2) {
        return t("检测到正文 @，评审流顺序：{0}", formatReviewStageChain(reviewLabels));
      }
    }
    if (extraAuto.length > 0) {
      return t("检测到正文 @{0}：将同时转发给 {1}{2}", inline.labels.join("、@"), extraAuto
        .map((c) => t("{0}(自动选号)", c.label))
        .join("、"), modeSuffix);
    }
    return t("检测到正文 @{0}：将仅转发给被提及成员{1}", inline.labels.join("、@"), modeSuffix);
  }
  const hasExplicit = selectedTargets.length > 0;
  const hasAuto = selectedAutoChannels.length > 0;
  if (hasExplicit || hasAuto) {
    const parts: string[] = [];
    for (const t of selectedTargets) {
      parts.push(
        `@${members.find((m) => sameAccountKey(m.key, t))?.alias ?? t.uuid.slice(0, 6)}`
      );
    }
    for (const ac of selectedAutoChannels) {
      parts.push(t("{0}(自动按额度选号)", ac.label));
    }
    if (workflowMode === "review" && parts.length >= 2) {
      return t("评审流顺序：{0}", formatReviewStageChain(parts));
    }
    return t("仅向 {0} 发送{1}", parts.join("、"), modeSuffix);
  }
  if (workflowMode === "commander") {
    return t("指挥官模式：默认由指挥官拆解任务并并行派发给其他成员执行，完成后自动汇总验收（最多 {0} 轮）；可用 @ 手动直达指定成员", maxRelayHops);
  }
  if (workflowMode === "review") {
    return t("评审流模式：按成员顺序串行执行（初稿 → 交叉评审 → 综合定稿）；按顺序点选上方成员或在正文按顺序 @ 可自定义先后顺序");
  }
  if (workflowMode === "a2a_relay") {
    return t("A2A 接力模式：成员回复正文包含 @成员 将自动触发下一跳（上限 {0} 跳）", maxRelayHops);
  }
  return t("向全体成员发送（输入 @ 可点名，Enter 发送，Shift+Enter 换行）");
}

function getLatestRoundCompletedReplies(
  state: ManagerSnapshot,
  group: GroupChatRecord
): { userText: string; replies: Array<{ speaker: string; text: string }> } | null {
  let lastUserIdx = -1;
  for (let i = group.messages.length - 1; i >= 0; i -= 1) {
    if (group.messages[i].role === "user") {
      lastUserIdx = i;
      break;
    }
  }
  if (lastUserIdx < 0) return null;
  const replies = group.messages
    .slice(lastUserIdx + 1)
    .filter((m) => m.role === "assistant" && m.status === "done" && m.content.trim().length > 0)
    .map((m) => ({
      speaker: resolveGroupMessageSenderName(state, m),
      text: m.content.trim(),
    }));
  if (replies.length === 0) return null;
  return { userText: group.messages[lastUserIdx].content.trim(), replies };
}

function computeGroupMemberAliasesForRender(
  state: ManagerSnapshot,
  activeGroup: GroupChatRecord
): string[] {
  const memberEntries = activeGroup.members.map((m) => {
    const meta = resolveMemberMeta(state, m);
    return {
      key: m,
      providerShort: meta.providerShort,
      alias: meta.alias,
    };
  });
  return Array.from(
    new Set(
      memberEntries.flatMap((m) => {
        const tag = memberProviderTag(m.key.providerId);
        const shortId = m.key.uuid.slice(0, 6);
        const variants = [
          `${m.alias}(${tag})`,
          `${tag}:${m.alias}`,
          m.alias,
        ];
        if (m.providerShort && m.providerShort !== tag) {
          variants.unshift(`${m.alias}(${m.providerShort})`);
        }
        if (shortId) {
          variants.unshift(`${m.alias}(${tag}#${shortId})`, `${m.alias}#${shortId}`);
        }
        return variants;
      })
    )
  );
}

function renderGroupMessagesHtml(
  state: ManagerSnapshot,
  activeGroup: GroupChatRecord,
  memberAliases: string[],
  page = chatPage(state, `group:${activeGroup.id}`, activeGroup.messages, groupSearchQuery.trim().toLowerCase())
): string {
  const groupAliasCounts = new Map<string, number>();
  for (const m of activeGroup.members) {
    const meta = resolveMemberMeta(state, m);
    const k = meta.alias.trim().toLowerCase();
    groupAliasCounts.set(k, (groupAliasCounts.get(k) ?? 0) + 1);
  }
  let prevGroupMsgMs: number | null = null;
  return renderHistory(page) + (activeGroup.messages.length === 0
    ? `
      <div class="group-empty-chat">
        <div class="group-empty-title">${tHtml("群聊已就绪")}</div>
        <div class="group-empty-desc">${tHtml("可在下方切换「并行」「评审流」或「A2A 接力」协作模式；输入 @ 可模糊点名，网页成员将自动绑定独立专属会话。")}</div>
      </div>
    `
    : page.visible === 0
      ? `
        <div class="group-empty-chat">
          <div class="group-empty-title">${tHtml("未找到匹配消息")}</div>
          <div class="group-empty-desc">${tHtml("关键词「{0}」无命中结果。", escapeHtml(groupSearchQuery))}</div>
        </div>
      `
      : page.messages
          .map((msg: GroupChatMessage) => {
            const showTimeDivider = shouldShowChatTimeDivider(prevGroupMsgMs, msg.createdAtMs);
            prevGroupMsgMs = msg.createdAtMs;
            const timeDividerHtml = showTimeDivider
              ? `<div class="chat-time-divider"><span>${escapeHtml(formatChatDividerTime(msg.createdAtMs))}</span></div>`
              : "";
            if (msg.role === "user") {
              const targetSummary =
                !msg.content.includes("@") &&
                msg.targets.length > 0 &&
                msg.targets.length < activeGroup.members.length
                  ? `<div class="group-msg-targets">@${msg.targets
                      .map((t) => {
                        const meta = resolveMemberMeta(state, t);
                        const isDup =
                          (groupAliasCounts.get(meta.alias.trim().toLowerCase()) ?? 0) > 1;
                        return isDup
                          ? `${meta.alias}(${memberProviderTag(t.providerId)})`
                          : meta.alias;
                      })
                      .map(escapeHtml)
                      .join(" · @")}</div>`
                  : "";
              const quotedRefMsg = msg.replyToId
                ? activeGroup.messages.find((m) => m.id === msg.replyToId)
                : undefined;
              const quotedRefHtml = quotedRefMsg?.content.trim()
                ? (() => {
                    const qSender =
                      quotedRefMsg.role === "user"
                        ? t("我")
                        : resolveGroupMessageSenderName(state, quotedRefMsg);
                    const qSnippet = quotedRefMsg.content.replace(/\s+/g, " ").trim().slice(0, 120);
                    return `<div class="group-msg-quote-ref"><span class="group-msg-quote-sender">${escapeHtml(qSender)}：</span>${escapeHtml(qSnippet)}</div>`;
                  })()
                : "";
              const userMediaHtml = renderMessageMediaHtml(msg.media ?? []);
              const userTextHtml = msg.content.trim()
                ? `<div class="group-msg-text md-rendered">${renderMessageTextWithMentions(msg.content, memberAliases)}</div>`
                : !userMediaHtml
                  ? `<div class="group-msg-text md-rendered"></div>`
                  : "";
              const quoteUserBtnHtml = msg.content.trim()
                ? `<button class="group-pin-icon-btn" data-quote-group-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("引用回复")}" aria-label="${tHtml("引用回复")}" type="button">${ICON_QUOTE}</button>`
                : "";
              return `
                ${timeDividerHtml}
                <div class="group-msg user" data-msg-id="${escapeHtml(msg.id)}">
                  <div class="group-msg-user-col">
                    <div class="group-bubble user">
                      ${targetSummary}
                      ${quotedRefHtml}
                      ${userTextHtml}
                      ${userMediaHtml}
                      <div class="group-save-ctx-wrap">
                        <button class="group-pin-icon-btn" data-resend-group-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("重发消息")}" aria-label="${tHtml("重发消息")}" type="button" ${groupSending ? "disabled" : ""}>${ICON_REFRESH}</button>
                        ${quoteUserBtnHtml}
                        <button class="group-pin-icon-btn" data-copy-group-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("复制消息")}" aria-label="${tHtml("复制消息")}" type="button">${ICON_COPY}</button>
                        <button class="group-pin-icon-btn" data-save-note-group-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("存到笔记本")}" aria-label="${tHtml("存到笔记本")}" type="button">${ICON_NOTEBOOK_SM}</button>
                        <button class="group-pin-icon-btn" data-pin-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("沉淀到共享上下文")}" aria-label="${tHtml("沉淀到共享上下文")}" type="button">${ICON_PIN}</button>
                      </div>
                    </div>
                  </div>
                  ${renderUserAvatarHtml()}
                </div>
              `;
            }

            const senderKey = msg.sender;
            const meta = senderKey ? resolveMemberMeta(state, senderKey) : null;
            const senderDisplayName = resolveGroupMessageSenderName(state, msg);
            const isRunning = (message: GroupChatMessage) =>
              message.status === "queued" || message.status === "sending" || message.status === "streaming";
            const unconfirmed = Boolean(msg.task?.submissionUnconfirmed);
            const isDot = senderKey?.providerId === "dot";
            const waitingDispatch = msg.task?.awaitDispatch && isRunning(msg);
            const isCommanderSummary = msg.task?.kind === "commander_summary";
            const canContinueCommander = msg.status === "done" && msg.task?.hasDispatch &&
              !activeGroup.messages.some((other) =>
                other.task?.userMsgId === msg.task?.userMsgId &&
                (other.hopDepth ?? 0) === (msg.hopDepth ?? 0) + 1 &&
                (other.task?.kind === "commander_summary" || isRunning(other))
              );
            const canSummarizeAgain = msg.status === "done" && isCommanderSummary &&
              !activeGroup.messages.some((other) =>
                other.task?.userMsgId === msg.task?.userMsgId &&
                other.hopDepth === msg.hopDepth && isRunning(other)
              );
            const jumpAttrs = senderKey
              ? meta?.isExternal
                ? `data-open-ext-agent-id="${escapeHtml(senderKey.uuid)}"`
                : `data-jump-provider="${escapeHtml(senderKey.providerId)}" data-jump-uuid="${escapeHtml(senderKey.uuid)}"`
              : "";
            const statusPill =
              msg.status === "queued"
                ? `<span class="group-status-pill queued">${tHtml("候场中")}</span>`
                : msg.status === "sending"
                  ? `<span class="group-status-pill sending">${tHtml("思考中…")}</span>`
                  : msg.status === "streaming"
                    ? `<span class="group-status-pill streaming">${waitingDispatch ? tHtml("等待派单") : tHtml("输入中…")}</span>`
                    : msg.status === "waiting_approval"
                      ? `<span class="group-status-pill warn">${tHtml("待交互确认")}</span>`
                      : msg.status === "needs_auth"
                        ? `<span class="group-status-pill warn">${tHtml("需重新登录")}</span>`
                        : msg.status === "error"
                          ? `<span class="group-status-pill err">${unconfirmed ? tHtml("提交待确认") : tHtml("发送受阻")}</span>`
                          : "";
            const stagePill = msg.stageLabel
              ? `<span class="group-stage-pill">${escapeHtml(msg.stageLabel)}</span>`
              : "";

            const mediaItems = msg.media ?? [];
            const mediaHtml = renderMessageMediaHtml(mediaItems);

            const hasNoteActions = (msg.noteActions?.length ?? 0) > 0;
            const displayGroupContent = hasNoteActions
              ? stripNoteActionBlocksForDisplay(msg.content)
              : msg.content;
            const noteActionsHtml = renderAiNoteActionsHtml(
              state,
              "group",
              activeGroup.id,
              msg
            );
            const bodyContent =
              displayGroupContent.trim() || mediaHtml
                ? `${displayGroupContent.trim() ? `<div class="group-msg-text md-rendered">${renderMessageTextWithMentions(displayGroupContent, memberAliases)}</div>` : ""}${mediaHtml}`
                : hasNoteActions
                  ? ""
                  : msg.status === "queued"
                    ? `<div class="group-msg-pending">${tHtml("正在协调成员次序，稍后接入发言…")}</div>`
                    : msg.status === "sending"
                      ? `<div class="group-msg-pending">${tHtml("已收到问题，正在组织思路…")}</div>`
                      : msg.status === "streaming"
                        ? `<div class="group-msg-pending">${tHtml("正在输入回复内容…")}</div>`
                        : "";

            const canSyncReply = Boolean(
              senderKey &&
                !meta?.isExternal &&
                !isRunning(msg) && msg.status !== "waiting_approval" &&
                (isDot ? msg.task?.dotReceipt && unconfirmed
                  : !isMobilePlatform(state.platform) && senderKey.providerId !== "cue")
            );
            const isSyncing = syncingMsgIds.has(msg.id);
            const syncBtnHtml = canSyncReply
              ? `<button class="group-pin-icon-btn ${isSyncing ? "is-spinning" : ""}" data-sync-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("同步最新回复（不重发）")}" aria-label="${tHtml("同步最新回复")}" type="button" ${isSyncing ? "disabled" : ""}>${ICON_REFRESH}</button>`
              : "";
            const pinBtnHtml = msg.content.trim()
              ? `<button class="group-pin-icon-btn" data-pin-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("沉淀到共享上下文")}" aria-label="${tHtml("沉淀到共享上下文")}" type="button">${ICON_PIN}</button>`
              : "";
            const quoteBtnHtml = msg.content.trim()
              ? `<button class="group-pin-icon-btn" data-quote-group-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("引用回复")}" aria-label="${tHtml("引用回复")}" type="button">${ICON_QUOTE}</button>`
              : "";
            const copyBtnHtml = msg.content.trim()
              ? `${quoteBtnHtml}<button class="group-pin-icon-btn" data-copy-group-msg-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("复制消息")}" aria-label="${tHtml("复制消息")}" type="button">${ICON_COPY}</button><button class="group-pin-icon-btn" data-save-note-group-id="${escapeHtml(msg.id)}" data-tooltip="${tHtml("存到笔记本")}" aria-label="${tHtml("存到笔记本")}" type="button">${ICON_NOTEBOOK_SM}</button>`
              : "";
            const pinHoverAction =
              syncBtnHtml || pinBtnHtml || copyBtnHtml
                ? `<div class="group-save-ctx-wrap ${isSyncing ? "is-active" : ""}">${copyBtnHtml}${syncBtnHtml}${pinBtnHtml}</div>`
                : "";

            const groupApprovalCard =
              msg.status === "waiting_approval" && msg.pendingApproval
                ? (() => {
                    const ap = msg.pendingApproval;
                    const inputMode = ap.inputMode;
                    const draftInputVal = groupApprovalInputDrafts[msg.id] ?? "";
                    const defaultPh =
                      inputMode === "password"
                        ? t("请输入密码或口令（不会保存到记录）")
                        : t("请输入内容后继续");
                    const inputHtml = inputMode
                      ? `<input id="group-approval-input-${escapeHtml(msg.id)}" class="modal-input group-approval-input" type="${inputMode === "password" ? "password" : "text"}" data-group-approval-input="${escapeHtml(msg.id)}" placeholder="${escapeHtml(ap.inputPlaceholder ? tBackend(ap.inputPlaceholder) : defaultPh)}" value="${escapeHtml(draftInputVal)}" autocomplete="off" />`
                      : "";
                    return `
                      <div class="direct-approval-card">
                        <div class="direct-approval-title">${inputMode ? tHtml("需要输入信息继续") : tHtml("需要授权确认")}</div>
                        <div class="direct-approval-summary">${escapeHtml(ap.summary)}</div>
                        ${inputHtml}
                        <div class="direct-approval-actions">
                          ${ap.options
                            .map(
                              (opt) =>
                                `<button class="btn mini-test-btn ${opt.destructive ? "danger-outline" : "primary"}" data-group-approve-msg-id="${escapeHtml(msg.id)}" data-group-approve-decision="${escapeHtml(opt.decision)}" type="button">${escapeHtml(opt.label)}</button>`
                            )
                            .join("")}
                          ${senderKey && !meta?.isExternal ? `<button class="btn mini-test-btn" type="button" ${jumpAttrs}>${tHtml("切回网页端")}</button>` : ""}
                        </div>
                      </div>
                    `;
                  })()
                : "";

            const authCard =
              msg.status === "needs_auth"
                ? `
                  <div class="group-auth-card">
                    <span>${escapeHtml(msg.error ? tBackend(msg.error) : t("检测到安全授权弹窗，请切到该账号确认后重试"))}</span>
                    <div class="group-error-ops">
                      ${!unconfirmed ? `<button class="mini-btn primary-text" data-retry-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("重试")}</button>` : ""}
                      ${canSyncReply ? `<button class="mini-btn" data-sync-msg-id="${escapeHtml(msg.id)}" type="button" ${isSyncing ? "disabled" : ""}>${isSyncing ? t("同步中…") : t("同步回复")}</button>` : ""}
                      ${senderKey ? `<button class="mini-btn warn-btn" type="button" ${jumpAttrs}>${tHtml("前往该账号授权 →")}</button>` : ""}
                    </div>
                  </div>
                `
                : msg.status === "error" && msg.error
                  ? `
                    <div class="group-error-box">
                      <span>${escapeHtml(tBackend(msg.error))}</span>
                      <div class="group-error-ops">
                        ${!unconfirmed ? `<button class="mini-btn primary-text" data-retry-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("重试")}</button>` : ""}
                        ${canSyncReply ? `<button class="mini-btn" data-sync-msg-id="${escapeHtml(msg.id)}" type="button" ${isSyncing ? "disabled" : ""}>${isSyncing ? t("同步中…") : t("同步回复")}</button>` : ""}
                        ${senderKey ? `<button class="mini-btn" type="button" ${jumpAttrs}>${meta?.isExternal ? t("检查配置") : t("前往查看")}</button>` : ""}
                      </div>
                    </div>
                  `
                  : "";

            return `
              ${timeDividerHtml}
              <div class="group-msg assistant" data-msg-id="${escapeHtml(msg.id)}">
                <button class="group-msg-avatar-btn" type="button" title="${meta?.isExternal ? t("点击编辑「{0}」配置", escapeHtml(senderDisplayName)) : t("点击切换到「{0}」原生会话页", escapeHtml(senderDisplayName))}" ${jumpAttrs}>
                  ${renderMemberAvatarNode(state, meta?.acc, senderDisplayName, "", meta?.ext?.kind)}
                </button>
                <div class="group-msg-col">
                  <div class="group-msg-head">
                    <span class="group-msg-name">${escapeHtml(senderDisplayName)}</span>
                    ${meta ? `<span class="group-provider-tag">${escapeHtml(meta.providerShort)}</span>` : ""}
                    ${msg.autoRoutedChannel ? `<span class="group-auto-pill" title="${tHtml("由渠道按剩余额度自动选号")}">${tHtml("自动选号")}</span>` : ""}
                    ${stagePill}
                    ${statusPill}
                  </div>
                  <div class="group-bubble assistant ${msg.status === "needs_auth" || msg.status === "waiting_approval" ? "needs-auth" : msg.status === "error" ? "has-error" : ""}">
                    ${bodyContent}
                    ${noteActionsHtml}
                    ${groupApprovalCard}
                    ${authCard}
                    ${canContinueCommander || canSummarizeAgain ? `<div class="group-error-ops">
                      ${canContinueCommander ? `<button class="mini-btn primary-text" data-retry-msg-id="${escapeHtml(msg.id)}" data-continue-commander type="button">${tHtml("继续指挥")}</button>` : ""}
                      ${canSummarizeAgain ? `<button class="mini-btn" data-retry-msg-id="${escapeHtml(msg.id)}" type="button">${tHtml("重新汇总")}</button>` : ""}
                    </div>` : ""}
                    ${pinHoverAction}
                  </div>
                </div>
              </div>
            `;
          })
          .join(""));
}

function renderGroupRightStage(state: ManagerSnapshot): string {
  const activeGroup = state.activeGroupId
    ? state.groupChats.find((g) => g.id === state.activeGroupId)
    : undefined;

  if (!activeGroup) {
    return `
      <main class="right-placeholder">
        <div class="stage-card">
          <div class="stage-logo-tile group-stage-icon">${ICON_GROUP}</div>
          <div class="placeholder-title">${tHtml("创建你的跨服务 AI 群聊")}</div>
          <div class="placeholder-desc">${tHtml("支持 Muse / Hark / Cue 网页账号与 OpenAI API / 本地 CLI 混编入群，内置并行、评审流、A2A 接力与独立会话绑定。")}</div>
          <div class="stage-card-actions">
            <button id="stage-create-group-btn" class="btn primary" type="button">${tHtml("+ 创建群聊")}</button>
          </div>
        </div>
      </main>
    `;
  }

  const workflowMode: GroupWorkflowMode = activeGroup.workflowMode ?? "parallel";
  const maxRelayHops = activeGroup.maxRelayHops ?? 2;
  const crossMemberContext = activeGroup.crossMemberContext !== false;
  const draftVal = groupDrafts[activeGroup.id] ?? "";
  const activeQuoteId = groupReplyToMsgId[activeGroup.id] ?? null;
  const activeQuoteMsg = activeQuoteId
    ? activeGroup.messages.find((m) => m.id === activeQuoteId && Boolean(m.content.trim()))
    : undefined;
  if (activeQuoteId && !activeQuoteMsg) {
    groupReplyToMsgId[activeGroup.id] = null;
  }
  const selectedTargets = (groupTargets[activeGroup.id] ?? []).filter((t) =>
    activeGroup.members.some((m) => sameAccountKey(m, t))
  );
  const memberEntries = activeGroup.members.map((m) => {
    const meta = resolveMemberMeta(state, m);
    const isNeedsAuth = activeGroup.messages.some(
      (msg) =>
        msg.status === "needs_auth" && msg.sender && sameAccountKey(msg.sender, m)
    );
    const isBusy = activeGroup.messages.some(
      (msg) =>
        (msg.status === "queued" || msg.status === "sending" || msg.status === "streaming") &&
        msg.sender &&
        sameAccountKey(msg.sender, m)
    );
    const hasBinding = !meta.isExternal && Boolean(
      (activeGroup.threadBindings ?? []).some((tb) => sameAccountKey(tb.member, m))
    );
    return {
      key: m,
      isExternal: meta.isExternal,
      acc: meta.acc,
      ext: meta.ext,
      providerShort: meta.providerShort,
      alias: meta.alias,
      loggedOut: meta.loggedOut,
      warm: meta.warm,
      isNeedsAuth,
      isBusy,
      hasBinding,
    };
  });

  const targetCategories = groupByMemberCategory(
    state,
    memberEntries.filter((m) => !m.loggedOut)
  );
  const explicitTargetCats = new Set(
    selectedTargets.map((t) => resolveMemberCategory(state, t).id)
  );
  const selectedAutoIds = (groupAutoChannels[activeGroup.id] ?? []).filter(
    (catId) =>
      !explicitTargetCats.has(catId) &&
      targetCategories.some((c) => c.id === catId && c.items.length >= 2)
  );
  if ((groupAutoChannels[activeGroup.id] ?? []).length !== selectedAutoIds.length) {
    groupAutoChannels[activeGroup.id] = selectedAutoIds;
  }
  const selectedAutoChannels = selectedAutoIds
    .map((id) => {
      const cat = targetCategories.find((c) => c.id === id);
      return cat ? { id: cat.id, label: cat.label } : null;
    })
    .filter((x): x is { id: string; label: string } => Boolean(x));

  const groupAliasCounts = new Map<string, number>();
  for (const m of memberEntries) {
    const k = m.alias.trim().toLowerCase();
    groupAliasCounts.set(k, (groupAliasCounts.get(k) ?? 0) + 1);
  }
  const memberAliases = Array.from(
    new Set(
      memberEntries.flatMap((m) => {
        const tag = memberProviderTag(m.key.providerId);
        const shortId = m.key.uuid.slice(0, 6);
        const variants = [
          `${m.alias}(${tag})`,
          `${tag}:${m.alias}`,
          m.alias,
        ];
        if (m.providerShort && m.providerShort !== tag) {
          variants.unshift(`${m.alias}(${m.providerShort})`);
        }
        if (shortId) {
          variants.unshift(`${m.alias}(${tag}#${shortId})`, `${m.alias}#${shortId}`);
        }
        return variants;
      })
    )
  );
  const composerMembers = memberEntries.map((m) => ({
    key: m.key,
    alias: m.alias,
    providerShort: memberProviderTag(m.key.providerId),
    categoryId: resolveMemberCategory(state, m.key).id,
  }));
  const targetHint = formatComposerHintText(
    draftVal,
    selectedTargets,
    composerMembers,
    workflowMode,
    maxRelayHops,
    selectedAutoChannels
  );
  const knowledgeCount =
    (activeGroup.sharedContext?.trim() ? 1 : 0) +
    (activeGroup.sharedSkills ?? []).filter((s) => s.enabled).length;
  const canPinRound = Boolean(getLatestRoundCompletedReplies(state, activeGroup));

  const groupQ = groupSearchQuery.trim().toLowerCase();
  const page = chatPage(state, `group:${activeGroup.id}`, activeGroup.messages, groupQ);
  const msgsHtml = renderGroupMessagesHtml(state, activeGroup, memberAliases, page);

  const isMobile = isMobilePlatform(state.platform);
  const selectedTargetLabel =
    selectedTargets.length === 0 && selectedAutoChannels.length === 0
      ? t("全体成员")
      : selectedTargets.length + selectedAutoChannels.length === 1
        ? selectedTargets[0]
          ? `@${resolveMemberMeta(state, selectedTargets[0]).alias}`
          : t("{0}(自动)", selectedAutoChannels[0].label)
        : t("已选 {0} 项", selectedTargets.length + selectedAutoChannels.length);
  const desktopTargetChipsHtml = targetCategories
    .map((cat) => {
      const allCatSelected =
        cat.items.length > 0 &&
        cat.items.every((m) => selectedTargets.some((t) => sameAccountKey(t, m.key)));
      const isAutoActive = selectedAutoIds.includes(cat.id);
      const autoBtnHtml =
        cat.items.length >= 2
          ? `<button class="group-target-chip target-auto-chip ${isAutoActive ? "active" : ""}" data-group-target-auto="${escapeHtml(cat.id)}" type="button">${tHtml("自动")}</button>`
          : "";
      return `
        <div class="target-category-group">
          <button class="target-category-badge ${allCatSelected || isAutoActive ? "active" : ""}" data-group-target-cat="${escapeHtml(cat.id)}" title="${escapeHtml(cat.label)}" type="button">${renderCategoryIcon(state, cat)}</button>
          <div class="target-category-items">
            ${autoBtnHtml}
            ${cat.items
              .map((m) => {
                const selectedIdx = selectedTargets.findIndex((t) => sameAccountKey(t, m.key));
                const activeTarget = selectedIdx >= 0;
                const orderPrefix = workflowMode === "review" && activeTarget ? `${selectedIdx + 1}·` : "";
                return `<button class="group-target-chip ${activeTarget ? "active" : ""}" data-group-target-provider="${escapeHtml(m.key.providerId)}" data-group-target-uuid="${escapeHtml(m.key.uuid)}" type="button">${orderPrefix}@${escapeHtml(m.alias)}</button>`;
              })
              .join("")}
          </div>
        </div>
      `;
    })
    .join("");

  const desktopGroupImChannels = (state.settings.imChannels ?? []).filter(
    (c) => c.enabled && c.targetKind === "group" && c.targetGroupId === activeGroup.id
  );
  const desktopImBadgesHtml = desktopGroupImChannels
    .map((ch) => {
      const lbl = ch.kind === "wechat_ilink" ? t("微信 · 已接入") : t("QQ · 已接入");
      return `<button class="im-group-badge-btn" data-open-im-settings="1" type="button" title="${escapeHtml(ch.name)}">${escapeHtml(lbl)}</button>`;
    })
    .join("");
  const desktopHeaderHtml = `
    <div class="group-chat-header wx-group-header" data-wx-drag="1">
      <div class="group-header-main" data-wx-drag="1">
        <div class="group-header-title-row" data-wx-drag="1">
          ${renderDesktopPaneToggleGroup()}
          <h2 class="group-chat-title">${escapeHtml(activeGroup.name)}</h2>
          <span class="wx-group-count-txt">(${activeGroup.members.length})</span>
          ${desktopImBadgesHtml}
        </div>
      </div>
      <div class="group-header-actions wx-group-hdr-ops">
        <button id="group-search-toggle-btn" class="wx-hdr-btn icon-only ${groupSearchOpen ? "active" : ""}" type="button" title="${tHtml("搜索群聊消息")}">${ICON_SEARCH}</button>
        <button id="group-knowledge-btn" class="wx-hdr-btn ${knowledgeCount > 0 ? "active" : ""}" type="button" title="${tHtml("共享上下文与技能")}">${tHtml("知识库{0}", knowledgeCount > 0 ? ` (${knowledgeCount})` : "")}</button>
      </div>
    </div>
  `;

  const commanderMember =
    (activeGroup.commander &&
      activeGroup.members.find((m) => sameAccountKey(m, activeGroup.commander!))) ??
    activeGroup.members[0] ??
    null;
  const commanderMetas = activeGroup.members.map((m) => ({
    member: m,
    meta: resolveMemberMeta(state, m),
  }));
  const commanderLabelCounts = new Map<string, number>();
  for (const { meta } of commanderMetas) {
    const labelKey = `${meta.providerShort}::${meta.alias}`;
    commanderLabelCounts.set(labelKey, (commanderLabelCounts.get(labelKey) ?? 0) + 1);
  }
  const commanderSelectHtml =
    workflowMode === "commander" && activeGroup.members.length > 0
      ? `<select id="group-commander-select" class="workflow-commander-select" title="${tHtml("指定群聊指挥官")}">
          ${commanderMetas
            .map(({ member: m, meta }) => {
              const val = `${m.providerId}::${m.uuid}`;
              const selected = commanderMember ? sameAccountKey(m, commanderMember) : false;
              const labelKey = `${meta.providerShort}::${meta.alias}`;
              const hasDuplicate = (commanderLabelCounts.get(labelKey) ?? 0) > 1;
              const label = hasDuplicate
                ? `[${meta.providerShort}] ${meta.alias} (${m.uuid.slice(0, 6)})`
                : `[${meta.providerShort}] ${meta.alias}`;
              return `<option value="${escapeHtml(val)}" ${selected ? "selected" : ""}>${tHtml("指挥官：{0}", escapeHtml(label))}</option>`;
            })
            .join("")}
        </select>`
      : "";

  const harkWorkflowHint =
    workflowMode === "commander" && commanderMember?.providerId === "hark"
      ? t("提示：Hark 对多角色/指挥指令较敏感，偶发拒答；建议优先选 Muse / Cue / API 做指挥官，如遇拒答可点「新话题」或切换指挥官。")
      : workflowMode === "a2a_relay" && activeGroup.members.some((m) => m.providerId === "hark")
        ? t("提示：当前群含 Hark 成员，接力模式已自动跳过向 Hark 注入接力指令以避免拒答（Hark 仍可作为终点回复）。")
        : "";
  const harkWorkflowHintHtml = harkWorkflowHint
    ? `<div class="workflow-hark-hint">${escapeHtml(harkWorkflowHint)}</div>`
    : "";

  const mobileHeaderHtml = `
    <div class="group-chat-header wx-mob-group-header">
      <div class="wx-mob-group-top-row">
        <div class="wx-mob-group-left">
          <button id="mobile-group-back-btn" class="ghost-icon-btn mobile-chat-back-btn" type="button" title="${tHtml("返回消息列表")}">←</button>
          <h2 class="group-chat-title wx-mob-group-title">${escapeHtml(activeGroup.name)}</h2>
          <span class="wx-group-count-txt">(${activeGroup.members.length})</span>
        </div>
        <div class="wx-mob-group-right">
          <button id="group-search-toggle-btn" class="wx-hdr-btn icon-only ${groupSearchOpen ? "active" : ""}" type="button" title="${tHtml("搜索群聊消息")}">${ICON_SEARCH}</button>
          <button id="mobile-group-tools-toggle-btn" class="wx-hdr-btn icon-only ${mobileGroupToolsOpen ? "active" : ""}" type="button" title="${tHtml("群成员与工具")}">${ICON_MORE_DOTS}</button>
        </div>
      </div>
      ${
        mobileGroupToolsOpen
          ? `
        <div class="wx-mob-group-tools-drawer">
          <div class="group-member-bar">
            ${groupByMemberCategory(state, memberEntries)
              .map(
                (cat) => `
                  <div class="member-category-group">
                    <span class="member-category-badge" title="${escapeHtml(cat.label)}" aria-label="${escapeHtml(cat.label)}">${renderCategoryIcon(state, cat)}</span>
                    ${cat.items
                      .map((m) => {
                        const chipAttrs = m.isExternal
                          ? `data-open-ext-agent-id="${escapeHtml(m.key.uuid)}"`
                          : `data-jump-provider="${escapeHtml(m.key.providerId)}" data-jump-uuid="${escapeHtml(m.key.uuid)}"`;
                        const chipTitle = m.isExternal
                          ? t("点击编辑「{0}」直连配置", escapeHtml(m.alias))
                          : m.hasBinding
                            ? t("已绑定群专属会话 · 点击进入「{0}」({1}) 页面", escapeHtml(m.alias), escapeHtml(cat.label))
                            : t("点击进入「{0}」({1}) 原生会话页", escapeHtml(m.alias), escapeHtml(cat.label));
                        return `
                          <button
                            class="group-member-chip ${m.isNeedsAuth ? "warn" : m.isBusy ? "busy" : m.loggedOut ? "offline" : m.warm ? "warm" : ""}"
                            ${chipAttrs}
                            title="${chipTitle}"
                            type="button"
                          >
                            <span class="group-chip-dot"></span>
                            <span class="group-chip-name">${escapeHtml(m.alias)}</span>
                            ${m.hasBinding ? `<span class="group-chip-provider">${tHtml("会话")}</span>` : ""}
                          </button>
                        `;
                      })
                      .join("")}
                  </div>
                `
              )
              .join("")}
          </div>
          <div class="group-header-actions wx-mob-group-ops">
            ${
              newTopicConfirmGroupId === activeGroup.id
                ? `
                  <div class="new-topic-confirm">
                    <span class="new-topic-confirm-label">${tHtml("开启新话题：")}</span>
                    <button id="group-new-topic-keep-btn" class="btn primary" type="button">${tHtml("保留共享上下文")}</button>
                    <button id="group-new-topic-clean-btn" class="btn" type="button">${tHtml("全部清空")}</button>
                    <button id="group-new-topic-cancel-btn" class="btn" type="button">${tHtml("取消")}</button>
                  </div>
                `
                : `
                  <button id="group-new-topic-btn" class="btn" type="button">${tHtml("新话题")}</button>
                  ${canPinRound ? `<button id="group-pin-round-btn" class="btn knowledge-btn" type="button">${ICON_PIN}<span>${tHtml("沉淀结论")}</span></button>` : ""}
                  <button id="group-knowledge-btn" class="btn knowledge-btn" type="button">${tHtml("知识库{0}", knowledgeCount > 0 ? `<span class="count-badge">${knowledgeCount}</span>` : "")}</button>
                  <button id="group-edit-members-btn" class="btn" type="button">${tHtml("编辑成员")}</button>
                  <button id="group-export-md-btn" class="btn" type="button" ${activeGroup.messages.length === 0 ? "disabled" : ""}>${tHtml("导出")}</button>
                  <button id="group-clear-msgs-btn" class="btn" type="button" ${activeGroup.messages.length === 0 ? "disabled" : ""}>${tHtml("清空")}</button>
                `
            }
          </div>
        </div>
      `
          : ""
      }
    </div>
  `;

  return `
    <main class="group-chat-stage">
      ${isMobile ? mobileHeaderHtml : desktopHeaderHtml}
      ${
        groupSearchOpen
          ? `<div class="chat-search-bar">
              <input id="group-search-input" class="chat-search-input" placeholder="${tHtml("搜索当前群聊消息内容或成员名称…")}" value="${escapeHtml(groupSearchQuery)}" />
              ${groupQ ? `<span class="chat-search-count">${tHtml("匹配 {0} / {1}", page.visible, page.total)}</span>` : ""}
              <button id="group-search-clear-btn" class="mini-link-btn" type="button">${tHtml("关闭")}</button>
            </div>`
          : ""
      }
      <div class="group-messages" data-chat-scroll-key="group:${escapeHtml(activeGroup.id)}">${msgsHtml}</div>
      <div class="group-composer ${!isMobile ? "wx-group-composer" : ""}">
        ${
          !isMobile
            ? `
          <div class="wx-composer-toolbar">
            <div class="wx-toolbar-left">
              <div class="workflow-mode-group compact">
                <button class="workflow-mode-btn ${workflowMode === "parallel" ? "active" : ""}" data-workflow-mode="parallel" type="button">${tHtml("并行")}</button>
                <button class="workflow-mode-btn ${workflowMode === "review" ? "active" : ""}" data-workflow-mode="review" type="button">${tHtml("评审")}</button>
                <button class="workflow-mode-btn ${workflowMode === "a2a_relay" ? "active" : ""}" data-workflow-mode="a2a_relay" type="button">${tHtml("接力")}</button>
                <button class="workflow-mode-btn ${workflowMode === "commander" ? "active" : ""}" data-workflow-mode="commander" type="button">${tHtml("指挥官")}</button>
              </div>
              ${commanderSelectHtml}
              ${
                workflowMode === "a2a_relay" || workflowMode === "commander"
                  ? `<div class="workflow-hops-group compact">
                      <button class="workflow-hop-btn ${maxRelayHops === 1 ? "active" : ""}" data-relay-hops="1" type="button">${workflowMode === "commander" ? tHtml("1轮") : tHtml("1跳")}</button>
                      <button class="workflow-hop-btn ${maxRelayHops === 2 ? "active" : ""}" data-relay-hops="2" type="button">${workflowMode === "commander" ? tHtml("2轮") : tHtml("2跳")}</button>
                      <button class="workflow-hop-btn ${maxRelayHops === 3 ? "active" : ""}" data-relay-hops="3" type="button">${workflowMode === "commander" ? tHtml("3轮") : tHtml("3跳")}</button>
                    </div>`
                  : ""
              }
              <button id="wx-group-target-popover-btn" class="wx-toolbar-chip ${selectedTargets.length > 0 || selectedAutoChannels.length > 0 || groupTargetPopoverOpen ? "active" : ""}" type="button" title="${tHtml("指定接收成员（输入 @ 也可快捷点名）")}">@ ${escapeHtml(selectedTargetLabel)}</button>
              <button class="wx-toolbar-chip ${crossMemberContext ? "active" : ""}" data-toggle-cross-ctx="1" type="button" title="${tHtml("开启后成员可互看未读回复；盲测对比时可关闭")}">${tHtml("成员互看")}</button>
            </div>
            <div class="wx-toolbar-right">
              ${
                newTopicConfirmGroupId === activeGroup.id
                  ? `<div class="new-topic-confirm compact">
                      <button id="group-new-topic-keep-btn" class="btn primary" type="button">${tHtml("保留上下文")}</button>
                      <button id="group-new-topic-clean-btn" class="btn" type="button">${tHtml("全清空")}</button>
                      <button id="group-new-topic-cancel-btn" class="btn" type="button">${tHtml("取消")}</button>
                    </div>`
                  : `<button id="group-new-topic-btn" class="wx-toolbar-chip" type="button" title="${tHtml("清空记录并让网页成员新开对话")}">${tHtml("新话题")}</button>
                     ${canPinRound ? `<button id="group-pin-round-btn" class="wx-toolbar-chip" type="button" title="${tHtml("沉淀最近一轮结论至共享上下文")}">${ICON_PIN}<span>${tHtml("沉淀结论")}</span></button>` : ""}`
              }
            </div>
          </div>
          ${harkWorkflowHintHtml}
          ${
            groupTargetPopoverOpen
              ? `<div class="wx-target-popover">
                  <div class="wx-target-popover-head">
                    <span>${escapeHtml(targetHint)}</span>
                    <button id="wx-target-popover-close" class="wx-drawer-close" type="button">×</button>
                  </div>
                  <div class="group-target-chips grouped">
                    <button class="group-target-chip ${selectedTargets.length === 0 && selectedAutoIds.length === 0 ? "active" : ""}" data-group-target="all" type="button">${tHtml("全体成员")}</button>
                    ${desktopTargetChipsHtml}
                  </div>
                </div>`
              : ""
          }
          `
            : `
        <div class="group-workflow-bar">
          <div class="workflow-mode-group">
            <span class="workflow-label">${tHtml("模式")}</span>
            <button class="workflow-mode-btn ${workflowMode === "parallel" ? "active" : ""}" data-workflow-mode="parallel" type="button">${tHtml("并行")}</button>
            <button class="workflow-mode-btn ${workflowMode === "review" ? "active" : ""}" data-workflow-mode="review" type="button">${tHtml("评审流")}</button>
            <button class="workflow-mode-btn ${workflowMode === "a2a_relay" ? "active" : ""}" data-workflow-mode="a2a_relay" type="button">${tHtml("A2A接力")}</button>
            <button class="workflow-mode-btn ${workflowMode === "commander" ? "active" : ""}" data-workflow-mode="commander" type="button">${tHtml("指挥官")}</button>
          </div>
          ${commanderSelectHtml}
          ${workflowMode === "a2a_relay" || workflowMode === "commander" ? `
            <div class="workflow-hops-group">
              <span class="workflow-label">${workflowMode === "commander" ? tHtml("轮次上限") : tHtml("接力上限")}</span>
              <button class="workflow-hop-btn ${maxRelayHops === 1 ? "active" : ""}" data-relay-hops="1" type="button">${workflowMode === "commander" ? tHtml("1轮") : tHtml("1跳")}</button>
              <button class="workflow-hop-btn ${maxRelayHops === 2 ? "active" : ""}" data-relay-hops="2" type="button">${workflowMode === "commander" ? tHtml("2轮") : tHtml("2跳")}</button>
              <button class="workflow-hop-btn ${maxRelayHops === 3 ? "active" : ""}" data-relay-hops="3" type="button">${workflowMode === "commander" ? tHtml("3轮") : tHtml("3跳")}</button>
            </div>
          ` : ""}
          <button class="workflow-mode-btn ${crossMemberContext ? "active" : ""}" data-toggle-cross-ctx="1" type="button" title="${tHtml("开启后成员可互看未读回复；盲测对比时可关闭")}">${tHtml("成员互看")}</button>
        </div>
        ${harkWorkflowHintHtml}
        <div class="group-target-chips grouped">
          <button class="group-target-chip ${selectedTargets.length === 0 && selectedAutoIds.length === 0 ? "active" : ""}" data-group-target="all" type="button">${tHtml("全体成员")}</button>
          ${targetCategories
            .map((cat) => {
              const allCatSelected =
                cat.items.length > 0 &&
                cat.items.every((m) => selectedTargets.some((t) => sameAccountKey(t, m.key)));
              const isAutoActive = selectedAutoIds.includes(cat.id);
              const autoBtnHtml =
                cat.items.length >= 2
                  ? `<button
                      class="group-target-chip target-auto-chip ${isAutoActive ? "active" : ""}"
                      data-group-target-auto="${escapeHtml(cat.id)}"
                      title="${tHtml("{0} 按剩余额度自动轮换选号（与该类具体 @ 互斥）", escapeHtml(cat.label))}"
                      type="button"
                    >${tHtml("自动")}</button>`
                  : "";
              return `
                <div class="target-category-group">
                  <button
                    class="target-category-badge ${allCatSelected || isAutoActive ? "active" : ""}"
                    data-group-target-cat="${escapeHtml(cat.id)}"
                    title="${tHtml("{0} · 点击全选或取消该类全部成员", escapeHtml(cat.label))}"
                    aria-label="${escapeHtml(cat.label)}"
                    type="button"
                  >${renderCategoryIcon(state, cat)}</button>
                  <div class="target-category-items">
                    ${autoBtnHtml}
                    ${cat.items
                      .map((m) => {
                        const selectedIdx = selectedTargets.findIndex((t) =>
                          sameAccountKey(t, m.key)
                        );
                        const activeTarget = selectedIdx >= 0;
                        const orderPrefix =
                          workflowMode === "review" && activeTarget
                            ? `${selectedIdx + 1}·`
                            : "";
                        return `
                          <button
                            class="group-target-chip ${activeTarget ? "active" : ""}"
                            data-group-target-provider="${escapeHtml(m.key.providerId)}"
                            data-group-target-uuid="${escapeHtml(m.key.uuid)}"
                            type="button"
                          >${orderPrefix}@${escapeHtml(m.alias)}</button>
                        `;
                      })
                      .join("")}
                  </div>
                </div>
              `;
            })
            .join("")}
        </div>
        <div id="group-target-hint" class="group-composer-hint">${escapeHtml(targetHint)}</div>
        `
        }
        <div class="group-input-wrap">
          <div id="group-mention-menu" class="group-mention-menu" hidden></div>
          <div id="group-slash-menu" class="group-mention-menu slash-menu" hidden></div>
          <input id="group-file-input" type="file" multiple hidden />
          <div class="group-input-row">
            <button id="group-attach-btn" class="btn direct-attach-btn" type="button" title="${tHtml(isMobilePlatform(state.platform) ? "附加图片或文件（单次最多 6 个，单文件 ≤ 50MB）" : "附加图片或文件（≤ 50MB 直接上传，> 50MB 自动按本地路径引用；最多 6 个）")}" ${groupSending ? "disabled" : ""}>+</button>
            <button id="group-template-btn" class="btn direct-attach-btn" type="button" title="${tHtml("Prompt 快捷指令模板（输入 / 呼出）")}">${ICON_TEMPLATE}</button>
            <button id="group-note-btn" class="btn direct-attach-btn" type="button" title="${tHtml("从笔记本引用内容")}">${ICON_NOTEBOOK_SM}</button>
            <div class="composer-input-box">
              ${
                activeQuoteMsg
                  ? `<div class="group-quote-bar">
                      <span class="group-quote-bar-text">${tHtml("引用")} <strong>${escapeHtml(activeQuoteMsg.role === "user" ? t("我") : resolveGroupMessageSenderName(state, activeQuoteMsg))}</strong>：${escapeHtml(activeQuoteMsg.content.replace(/\s+/g, " ").trim().slice(0, 120))}</span>
                      <button id="group-quote-clear-btn" class="group-quote-clear" type="button" title="${tHtml("取消引用")}" aria-label="${tHtml("取消引用")}">×</button>
                    </div>`
                  : ""
              }
              ${renderComposerAttachTray(groupAttachedFiles[activeGroup.id] ?? [], "data-remove-group-attach-idx")}
              <textarea
                id="group-chat-input"
                class="group-chat-input"
                rows="1"
                placeholder="${isMobilePlatform(state.platform) ? t("输入消息，@ 点名…") : t("输入消息，输入 @ 可点名成员，输入 / 可调出提示词模板（Enter 发送，Shift+Enter 换行）")}"
              >${escapeHtml(draftVal)}</textarea>
            </div>
            <button id="group-send-btn" class="btn primary group-send-btn" type="button" ${groupSending ? "disabled" : ""}>${groupSending ? t("发送中…") : t("发送")}</button>
          </div>
        </div>
      </div>
    </main>
  `;
}

function render(): void {
  const root = document.querySelector<HTMLElement>("#app");
  if (!root || !snapshot) return;
  const sameModal = modal.kind !== "none" && modal.kind === lastRenderedModalKind;
  saveScrollPosition(sameModal);

  const focusedInput = document.activeElement;
  const preservedInputIds = new Set([
    "modal-alias-input",
    "modal-proxy-input",
    "modal-timezone-input",
    "modal-shortcut-input",
    "modal-max-warm-input",
    "modal-idle-reclaim-input",
    "modal-sync-interval-input",
    "modal-bridge-port-input",
    "modal-bridge-steps-input",
    "modal-im-name-input",
    "modal-im-whitelist-input",
    "modal-im-wx-url-input",
    "modal-im-qq-appid-input",
    "modal-im-qq-secret-input",
    "modal-group-name-input",
    "modal-group-context-input",
    "modal-skill-name-input",
    "modal-skill-desc-input",
    "modal-skill-content-input",
    "modal-adapters-json-input",
    "note-title-input",
    "note-tags-input",
    "note-content-input",
    "note-picker-search-input",
    "notes-mobile-search-input",
    "ext-agent-name-input",
    "ext-agent-url-input",
    "ext-agent-key-input",
    "ext-agent-model-input",
    "ext-agent-cmd-input",
    "ext-agent-args-input",
    "ext-agent-workdir-input",
    "group-chat-input",
    "group-search-input",
    "cue-direct-input",
    "direct-search-input",
    "cue-token-input",
    "mobile-messages-search",
    "mobile-contact-search",
    "desktop-search-input",
    "custom-site-name",
    "custom-site-short",
    "custom-site-url",
    "custom-site-hosts",
    "tpl-shortcut-input",
    "tpl-title-input",
    "tpl-content-input",
    "pool-name-input",
    "pool-proxies-input",
    "pool-timezone-input",
    "pool-sub-url-input",
    "pool-sub-filter-input",
    "cmd-palette-input",
    ...collectExtensionPreservedInputIds(),
  ]);
  const accountInputSelection =
    (focusedInput instanceof HTMLInputElement || focusedInput instanceof HTMLTextAreaElement) &&
    (preservedInputIds.has(focusedInput.id) || focusedInput.id.startsWith("group-approval-input-"))
      ? {
          id: focusedInput.id,
          start: focusedInput.selectionStart,
          end: focusedInput.selectionEnd,
          direction: focusedInput.selectionDirection,
        }
      : null;

  const provider = currentProvider(snapshot);
  const isMobile = isMobilePlatform(snapshot.platform);
  const isGroupsView = viewMode === "groups";
  const anyGroupNeedsAuth = snapshot.groupChats.some(groupHasNeedsAuth);
  const unreadTotal = totalUnreadCount();
  const hasAppUpdate = Boolean(updateState.result?.hasUpdate);
  const showMobileGroupStage =
    isMobile &&
    isGroupsView &&
    !mobileGroupListOpen &&
    Boolean(snapshot.activeGroupId && snapshot.groupChats.some((g) => g.id === snapshot!.activeGroupId));

  if (isMobile) {
    syncDesktopNoticeAutoDismiss(snapshot);
    if (showMobileGroupStage) {
      root.innerHTML = `
        <div class="mobile-shell wx-mobile">
          <div class="lg-blobs lg-blobs-mobile" aria-hidden="true">
            <div class="lg-blob lg-blob-1"></div>
            <div class="lg-blob lg-blob-2"></div>
            <div class="lg-blob lg-blob-3"></div>
          </div>
          ${renderGroupRightStage(snapshot)}
          ${renderDesktopNoticeToast(snapshot)}
          ${renderDownloadToast()}
          ${renderModal(snapshot, provider)}
        </div>
      `;
    } else {
      const mobileBodyHtml =
        mobileTab === "messages"
          ? renderMobileMessagesTab(snapshot)
          : mobileTab === "me"
            ? renderMobileMeTab(snapshot)
            : renderMobileContactsTab(snapshot);
      root.innerHTML = `
        <div class="mobile-shell mobile-im-shell wx-mobile">
          <div class="lg-blobs lg-blobs-mobile" aria-hidden="true">
            <div class="lg-blob lg-blob-1"></div>
            <div class="lg-blob lg-blob-2"></div>
            <div class="lg-blob lg-blob-3"></div>
          </div>
          <div class="mobile-im-body">${mobileBodyHtml}</div>
          <nav class="mobile-bottom-nav" aria-label="${tHtml("主导航")}">
            <button class="mobile-nav-item ${mobileTab === "messages" ? "active" : ""}" data-mobile-tab="messages" type="button">
              <span class="mobile-nav-icon">${ICON_CHAT_BUBBLE}${unreadTotal > 0 ? renderUnreadBadgeHtml(unreadTotal, "wx-unread-badge mobile-nav-badge") : anyGroupNeedsAuth ? `<span class="warn-dot" aria-hidden="true"></span>` : ""}</span>
              <span class="mobile-nav-label">${tHtml("消息")}</span>
            </button>
            <button class="mobile-nav-item ${mobileTab === "contacts" ? "active" : ""}" data-mobile-tab="contacts" type="button">
              <span class="mobile-nav-icon">${ICON_CONTACTS}</span>
              <span class="mobile-nav-label">${tHtml("联系人")}</span>
            </button>
            <button class="mobile-nav-item ${mobileTab === "me" ? "active" : ""}" data-mobile-tab="me" type="button">
              <span class="mobile-nav-icon">${ICON_ME}${hasAppUpdate ? `<span class="update-dot" aria-hidden="true"></span>` : ""}</span>
              <span class="mobile-nav-label">${tHtml("我")}</span>
            </button>
          </nav>
          ${renderDesktopNoticeToast(snapshot)}
          ${renderDownloadToast()}
          ${renderModal(snapshot, provider)}
        </div>
      `;
    }
  } else {
    syncDesktopNoticeAutoDismiss(snapshot);
    root.innerHTML = `
      <div class="desktop-shell wx-desktop ${snapshot.platform === "windows" ? "is-windows" : snapshot.platform === "macos" ? "is-macos" : ""}">
        <div class="lg-blobs" aria-hidden="true">
          <div class="lg-blob lg-blob-1"></div>
          <div class="lg-blob lg-blob-2"></div>
          <div class="lg-blob lg-blob-3"></div>
        </div>
        <div class="wx-top-edge-drag" data-wx-drag="1" aria-hidden="true"></div>
        ${renderDesktopTopCapsuleBar(snapshot)}
        <div class="wx-workspace-body">
          ${renderDesktopLeftRail(snapshot)}
          ${renderDesktopMiddleColumn(snapshot, provider)}
          ${renderDesktopStageArea(snapshot, provider, isGroupsView)}
        </div>
        ${renderDesktopControlFloatingBar()}
        ${renderDesktopNoticeToast(snapshot)}
        ${renderDownloadToast()}
        ${renderModal(snapshot, provider)}
      </div>
    `;
    applyDesktopSidebarDom(false);
    syncDesktopLeftPaneWidthToBackend(false);
  }

  bindEvents(snapshot, provider);
  if (!isMobilePlatform(snapshot.platform)) {
    if (!isLiquidPerfMode()) ensureGooFilter();
    attachLiquidLens(
      document.querySelector<HTMLElement>(".wx-rail-nav"),
      "rail-ai",
      {
        axis: "y",
        goo: true,
        itemSelector: ".wx-rail-btn",
        activeSelector: ".wx-rail-btn.active",
        iconSelector: ".wx-rail-icon",
        onSelect: (el) => el.click(),
      }
    );
    attachLiquidLens(
      document.querySelector<HTMLElement>(".glass-seg-pill[data-lg-lens='theme-seg']"),
      "theme-seg",
      {
        axis: "x",
        goo: false,
        itemSelector: ".glass-seg-btn",
        activeSelector: ".glass-seg-btn.active",
        onSelect: (el) => el.click(),
      }
    );
    attachLiquidLens(document.querySelector<HTMLElement>(".settings-nav-col"), "settings-nav", {
      axis: "y",
      goo: false,
      itemSelector: ".settings-nav-item",
      activeSelector: ".settings-nav-item.active",
      iconSelector: ".settings-nav-dot",
      onSelect: (el) => el.click(),
    });
    if (shouldAnimateModal && modal.kind !== "none") {
      const cardEl = document.querySelector<HTMLElement>(".wx-desktop > .inline-modal .modal-card");
      animateModalMorphOpen(cardEl, lastModalTriggerRect);
    }
  } else {
    attachLiquidLens(
      document.querySelector<HTMLElement>(".mobile-bottom-nav"),
      "mobile-bottom-nav",
      {
        axis: "x",
        goo: false,
        itemSelector: ".mobile-nav-item",
        activeSelector: ".mobile-nav-item.active",
        iconSelector: ".mobile-nav-icon",
        onSelect: (el) => el.click(),
      }
    );
    attachLiquidLens(
      document.querySelector<HTMLElement>(".wx-chat-filter-bar.is-mobile"),
      "mobile-filter-pills",
      {
        axis: "x",
        goo: false,
        itemSelector: ".wx-chat-filter-pill",
        activeSelector: ".wx-chat-filter-pill.active",
        onSelect: (el) => el.click(),
      }
    );
  }
  hydrateCachedMediaElements();
  if (accountInputSelection) {
    const input = document.getElementById(accountInputSelection.id) as
      | HTMLInputElement
      | HTMLTextAreaElement
      | null;
    input?.focus({ preventScroll: true });
    if (
      input &&
      (input instanceof HTMLTextAreaElement ||
        (input instanceof HTMLInputElement && input.type !== "number"))
    ) {
      try {
        input.setSelectionRange(
          accountInputSelection.start,
          accountInputSelection.end,
          accountInputSelection.direction ?? undefined
        );
      } catch {}
    }
  }
  restoreScrollPosition();
  lastRenderedModalKind = modal.kind;
  shouldAnimateModal = false;
  if (
    activeQuotaHoverKey &&
    snapshot &&
    !isMobilePlatform(snapshot.platform) &&
    modal.kind === "none"
  ) {
    const colonIdx = activeQuotaHoverKey.indexOf(":");
    const hoverPid = colonIdx > 0 ? activeQuotaHoverKey.slice(0, colonIdx) : "";
    const hoverUuid = colonIdx > 0 ? activeQuotaHoverKey.slice(colonIdx + 1) : "";
    const hoveredStrip = Array.from(
      document.querySelectorAll<HTMLElement>("[data-quota-hover-provider][data-quota-hover-uuid]")
    ).find(
      (el) => el.dataset.quotaHoverProvider === hoverPid && el.dataset.quotaHoverUuid === hoverUuid
    );
    if (hoveredStrip) {
      showQuotaHoverPopover(hoveredStrip, true);
    } else {
      hideQuotaHoverPopover();
    }
  } else if (activeQuotaHoverKey) {
    hideQuotaHoverPopover();
  }
}

let suppressMobileRowClickUntilMs = 0;

function bindGroupMessageRegionEvents(
  state: ManagerSnapshot,
  scopeRoot: ParentNode
): void {
  scopeRoot.querySelectorAll<HTMLElement>("[data-open-ext-agent-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const eid = btn.dataset.openExtAgentId;
      const ext = (state.externalAgents ?? []).find((a) => a.id === eid);
      if (ext) {
        await openExternalAgentsModal(ext);
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-pin-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const msgId = btn.dataset.pinMsgId;
      const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
      const msg = activeGroup?.messages.find((m) => m.id === msgId);
      if (!msg || !msg.content.trim()) return;
      const prefix =
        msg.role === "user"
          ? t("[用户]")
          : `[${resolveGroupMessageSenderName(state, msg)}]`;
      await callCommand("append_group_shared_context", {
        groupId: state.activeGroupId,
        snippet: `${prefix}: ${msg.content.trim()}`,
      });
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-retry-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const msgId = btn.dataset.retryMsgId;
      if (!msgId) return;
      delete groupApprovalInputDrafts[msgId];
      await callCommand("retry_group_message", {
        groupId: state.activeGroupId,
        msgId,
        resumeCommander: btn.hasAttribute("data-continue-commander"),
      });
    });
  });

  const submitGroupApproval = async (msgId: string, decision: string) => {
    if (!state.activeGroupId || !msgId || !decision) return;
    const inp = scopeRoot.querySelector<HTMLInputElement>(
      `[data-group-approval-input="${CSS.escape(msgId)}"]`
    );
    const inputText = inp ? inp.value : groupApprovalInputDrafts[msgId];
    delete groupApprovalInputDrafts[msgId];
    if (inp) inp.value = "";
    try {
      snapshot = await invoke<ManagerSnapshot>("resolve_group_approval", {
        groupId: state.activeGroupId,
        msgId,
        decision,
        inputText: inputText != null ? inputText : null,
      });
      rerenderPreservingScroll();
    } catch (err) {
      showInlineNotice(String(err));
    }
  };

  scopeRoot.querySelectorAll<HTMLInputElement>("[data-group-approval-input]").forEach((inp) => {
    const msgId = inp.dataset.groupApprovalInput ?? "";
    if (!msgId) return;
    inp.addEventListener("input", () => {
      groupApprovalInputDrafts[msgId] = inp.value;
    });
    inp.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter" && !isImeComposingKeyEvent(ev)) {
        ev.preventDefault();
        void submitGroupApproval(msgId, "submit");
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-group-approve-msg-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const msgId = btn.dataset.groupApproveMsgId ?? "";
      const decision = btn.dataset.groupApproveDecision ?? "";
      if (!msgId || !decision) return;
      void submitGroupApproval(msgId, decision);
    });
  });

  scopeRoot.querySelectorAll<HTMLElement>("[data-media-preview-btn]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const mediaKind = (btn.dataset.mediaKind || "file") as
        | "image"
        | "video"
        | "audio"
        | "document"
        | "file";
      const url = btn.dataset.mediaUrl || "";
      const localPath = btn.dataset.mediaCache || null;
      const mimeType = btn.dataset.mediaMime || null;
      const name = btn.dataset.mediaName || t("附件");
      const textPreview = btn.dataset.mediaPreviewText || null;
      const sizeRaw = btn.dataset.mediaSize ? Number(btn.dataset.mediaSize) : null;
      const isPdf =
        (mimeType || "").toLowerCase().includes("pdf") ||
        name.toLowerCase().endsWith(".pdf");
      const cachedPdf = localPath ? pdfPreviewPagesCache.get(localPath) : url ? pdfPreviewPagesCache.get(url) : undefined;
      const previewModal = {
        kind: "media-preview" as const,
        mediaKind,
        url,
        localPath,
        mimeType,
        name,
        textPreview,
        sizeBytes: Number.isFinite(sizeRaw) ? sizeRaw : null,
        loading: isPdf ? !cachedPdf && Boolean(localPath || url) : Boolean(localPath),
        loadedText: null as string | null,
        loadedBlobUrl: localPath ? mediaObjectUrlCache.get(localPath) ?? null : null,
        pdfPages: cachedPdf?.pages ?? null,
        pdfPageCount: cachedPdf?.pageCount ?? null,
        error: null as string | null,
      };
      await setModal(previewModal);
      if (localPath) {
        try {
          const payload = await fetchCachedMediaPayload(localPath);
          const payloadIsPdf = isPdf || (payload.mimeType || "").toLowerCase().includes("pdf");
          if (payloadIsPdf) {
            const rendered = await renderPdfPagesFromBase64(localPath, payload.dataBase64);
            if ((modal as unknown) === previewModal) {
              previewModal.loading = false;
              previewModal.loadedText = payload.textContent ?? previewModal.textPreview ?? null;
              previewModal.pdfPages = rendered.pages;
              previewModal.pdfPageCount = rendered.pageCount;
              if (!previewModal.mimeType) previewModal.mimeType = payload.mimeType;
              render();
            }
          } else {
            const blobUrl = await getOrCreateMediaBlobUrl(localPath);
            if ((modal as unknown) === previewModal) {
              previewModal.loading = false;
              previewModal.loadedText = payload.textContent ?? previewModal.textPreview ?? null;
              previewModal.loadedBlobUrl = blobUrl;
              if (!previewModal.mimeType) previewModal.mimeType = payload.mimeType;
              render();
            }
          }
        } catch (err) {
          if ((modal as unknown) === previewModal) {
            previewModal.loading = false;
            previewModal.error = String(err);
            render();
          }
        }
      } else if (isPdf && url) {
        try {
          const rendered = await renderPdfPagesFromUrl(url);
          if ((modal as unknown) === previewModal) {
            previewModal.loading = false;
            previewModal.pdfPages = rendered.pages;
            previewModal.pdfPageCount = rendered.pageCount;
            render();
          }
        } catch (err) {
          if ((modal as unknown) === previewModal) {
            previewModal.loading = false;
            previewModal.error = String(err);
            render();
          }
        }
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLElement>("[data-media-save-cache]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cacheFile = btn.dataset.mediaSaveCache;
      const suggestedName = btn.dataset.mediaSaveName || null;
      if (!cacheFile) return;
      try {
        const savedPath = await invoke<string>("save_cached_media_to_downloads", {
          cacheFile,
          suggestedName,
        });
        showInlineNotice(t("已保存：{0}", savedPath));
      } catch (err) {
        showInlineNotice(String(err));
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-sync-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId || busy) return;
      const msgId = btn.dataset.syncMsgId;
      if (!msgId || syncingMsgIds.has(msgId)) return;
      syncingMsgIds.add(msgId);
      rerenderPreservingScroll();
      try {
        await callCommand("sync_group_message_reply", {
          groupId: state.activeGroupId,
          msgId,
        });
      } finally {
        syncingMsgIds.delete(msgId);
        rerenderPreservingScroll();
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-resend-group-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const gid = state.activeGroupId;
      if (!gid || groupSending) return;
      const mid = btn.dataset.resendGroupMsgId;
      const activeGroup = state.groupChats.find((g) => g.id === gid);
      const msg = activeGroup?.messages.find((m) => m.id === mid);
      if (!activeGroup || !msg) return;
      groupSending = true;
      forceChatScrollBottomKeys.add(`group:${gid}`);
      render();
      restoreScrollPosition();
      try {
        const uploadAttachments = await rebuildAttachmentsFromMessageMedia(msg.media);
        if (!msg.content.trim() && uploadAttachments.length === 0) return;
        const validTargets = (msg.targets ?? []).filter((t) =>
          activeGroup.members.some((m) => sameAccountKey(m, t))
        );
        const targetMembers =
          validTargets.length > 0 && validTargets.length < activeGroup.members.length
            ? validTargets
            : null;
        await callCommand("send_group_message", {
          groupId: gid,
          content: msg.content,
          targetMembers,
          autoChannels: null,
          attachments: uploadAttachments.length > 0 ? uploadAttachments : undefined,
          replyToId: msg.replyToId ?? null,
        });
      } catch (err) {
        if (snapshot) snapshot.notice = String(err);
      } finally {
        groupSending = false;
        render();
        restoreScrollPosition();
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-quote-group-msg-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const mid = btn.dataset.quoteGroupMsgId ?? "";
      if (!mid) return;
      groupReplyToMsgId[state.activeGroupId] = mid;
      rerenderPreservingScroll();
      const input = document.querySelector<HTMLTextAreaElement>("#group-chat-input");
      if (input) {
        input.focus();
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-copy-group-msg-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const mid = btn.dataset.copyGroupMsgId;
      const activeGroup = state.activeGroupId
        ? state.groupChats.find((g) => g.id === state.activeGroupId)
        : undefined;
      const msg = activeGroup?.messages.find((m) => m.id === mid);
      if (msg?.content) {
        void copyTextWithFlash(msg.content, null);
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-save-note-group-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const mid = btn.dataset.saveNoteGroupId;
      const activeGroup = state.activeGroupId
        ? state.groupChats.find((g) => g.id === state.activeGroupId)
        : undefined;
      const msg = activeGroup?.messages.find((m) => m.id === mid);
      if (!activeGroup || !msg?.content?.trim()) return;
      const senderName =
        msg.role === "user" ? t("我") : resolveGroupMessageSenderName(state, msg);
      const firstLine = msg.content
        .trim()
        .split(/\r?\n/)[0]
        .replace(/^#+\s*/, "")
        .slice(0, 36);
      const saved = await callCommand("upsert_note", {
        id: null,
        title: firstLine || `${activeGroup.name} · ${senderName}`,
        content: msg.content.trim(),
        tags: [activeGroup.name],
        pinned: false,
        sourceLabel: `${activeGroup.name} · ${senderName}`,
      });
      if (saved && snapshot) {
        snapshot.notice = t("已收藏到笔记本");
        rerenderPreservingScroll();
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>(".md-copy-code-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const codeEl = btn.closest(".md-code-block")?.querySelector("code");
      if (codeEl?.textContent) {
        void copyTextWithFlash(codeEl.textContent, btn);
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLElement>("[data-jump-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const pid = btn.dataset.jumpProvider;
      const rawUuid = btn.dataset.jumpUuid;
      if (!pid || !rawUuid) return;
      const uuid = pid === "cue" ? parseCueRoleUuid(rawUuid).baseUuid : rawUuid;
      viewMode = "provider";
      const alreadyWarm = state.warmAccounts.some(
        (k) => k.providerId === pid && k.uuid === uuid
      );
      const ok = await callCommand(
        "switch_account",
        { providerId: pid, uuid },
        alreadyWarm ? null : { providerId: pid, uuid }
      );
      if (ok && isMobilePlatform(state.platform)) {
        const refreshed = snapshot?.accounts.find(
          (a) => a.providerId === pid && a.uuid === uuid
        );
        if (usesNativeDirectStage(refreshed)) {
          await setModal({ kind: "cue-auth", providerId: pid as ProviderId, uuid });
        }
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-ai-note-open]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const nid = btn.dataset.aiNoteOpen;
      if (!nid) return;
      const note = (state.notes ?? []).find((n) => n.id === nid);
      if (!note) {
        if (snapshot) {
          snapshot.notice = t("该笔记已被移除");
          rerenderPreservingScroll();
        }
        return;
      }
      void setModal({
        kind: "note-editor",
        noteId: note.id,
        titleDraft: note.title,
        contentDraft: note.content,
        tagsDraft: (note.tags ?? []).join(", "),
        pinnedDraft: note.pinned,
        sourceLabelDraft: note.sourceLabel ?? null,
        previewMode: true,
      });
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-ai-note-approve], [data-ai-note-reject]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const approve = Boolean(btn.dataset.aiNoteApprove);
      const actionId = btn.dataset.aiNoteApprove || btn.dataset.aiNoteReject;
      const scope = btn.dataset.aiNoteScope;
      const targetId = btn.dataset.aiNoteTarget;
      const msgId = btn.dataset.aiNoteMsg;
      if (!actionId || !scope || !targetId || !msgId) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("resolve_ai_note_action", {
          scope,
          targetId,
          msgId,
          actionId,
          approve,
        });
        rerenderPreservingScroll();
      } catch (err) {
        if (snapshot) {
          snapshot.notice = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });

  scopeRoot.querySelectorAll<HTMLButtonElement>("[data-ai-note-undo]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const actionId = btn.dataset.aiNoteUndo;
      const scope = btn.dataset.aiNoteScope;
      const targetId = btn.dataset.aiNoteTarget;
      const msgId = btn.dataset.aiNoteMsg;
      if (!actionId || !scope || !targetId || !msgId) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("undo_ai_note_action", {
          scope,
          targetId,
          msgId,
          actionId,
        });
        snapshot.notice = t("已撤销 AI 笔记修改");
        rerenderPreservingScroll();
      } catch (err) {
        if (snapshot) {
          snapshot.notice = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });
}

function bindEvents(state: ManagerSnapshot, provider: ProviderInfo): void {
  const openSyncModal = async () => {
    if (modal.kind !== "none") return;
    let savedRelay = "";
    try {
      savedRelay = localStorage.getItem("maam_sync_relay_url") || "";
    } catch {
    }
    const w = state.settings.webdav;
    const savedIncludeProxy = loadSavedIncludeProxy(Boolean(w?.autoIncludeProxy));
    const preferCloudTab = Boolean(
      (w?.provider === "self_hosted" && (w.url?.trim() || w.authToken?.trim())) ||
        w?.autoSyncEnabled
    );
    await setModal({
      kind: "sync",
      tab: preferCloudTab ? "webdav" : "lan",
      includeProxy: savedIncludeProxy,
      selectedAccountKeys: state.accounts.map((a) => `${a.providerId}:${a.uuid}`),
      accountPickerExpanded: false,
      relayEnabled: false,
      relayUrlDraft: savedRelay || snapshot?.officialRelayUrl || "",
      lanSharePassDraft: "",
      lanShareInfo: null,
      lanPullAddrDraft: "",
      lanPullPassDraft: "",
      cloudProvider: normalizeCloudProviderUi(w?.provider),
      webdavUrlDraft: state.settings.webdav?.url ?? "",
      webdavUserDraft: state.settings.webdav?.username ?? "",
      webdavPassDraft: state.settings.webdav?.password ?? "",
      webdavFilenameDraft: state.settings.webdav?.filename || "maam-sync.maam",
      cloudAuthHeaderDraft: state.settings.webdav?.authHeaderName ?? "",
      cloudAuthTokenDraft: state.settings.webdav?.authToken ?? "",
      cloudGistIdDraft: state.settings.webdav?.gistId ?? "",
      cloudSlotIdDraft: state.settings.webdav?.slotId || "default",
      webdavSyncPassDraft: state.settings.webdav?.syncPassphrase ?? "",
      webdavAutoEnabled: Boolean(state.settings.webdav?.autoSyncEnabled),
      webdavAutoPullStartup: state.settings.webdav?.autoPullOnStartup ?? true,
      cloudAutoPushOnAuth: state.settings.webdav?.autoPushOnAuth ?? true,
      cloudAutoPullOnResume: state.settings.webdav?.autoPullOnResume ?? true,
      webdavAutoIntervalMins: state.settings.webdav?.autoPushIntervalMins ?? 15,
      webdavAutoIncludeProxy: savedIncludeProxy,
      selfHostedAuthMode: "login",
      selfHostedPassDraft: "",
      selfHostedInviteDraft: "",
      selfHostedRealtimeEnabled: state.settings.webdav?.syncRealtimeEnabled ?? true,
      selfHostedDevicesOpen: false,
      selfHostedDevices: null,
      cloudConfigQr: null,
      cloudConfigImportDraft: "",
      webdavHint: undefined,
      fileExportPassDraft: "",
      fileExportResult: null,
      fileImportJsonDraft: "",
      fileImportPassDraft: "",
      importSummary: null,
    });
  };

  const openAddModalForProvider = async (targetPid: ProviderId) => {
    if (isUnsupportedProviderId(targetPid, state)) return;
    await setModal({
      kind: "add",
      providerId: targetPid,
      draft: "",
      proxyDraft: "",
      proxyViaRelayDraft: false,
      proxyPoolIdDraft: "",
      proxyPoolNodeIdDraft: "",
      timezoneDraft: "",
      cookieDraft: "",
    });
  };

  const openAccountSession = async (targetPid: ProviderId, uuid: string) => {
    if (modal.kind !== "none" || state.conflicts.length > 0) return;
    clearUnreadForTarget(unreadKeyForAccount(targetPid, uuid));
    directTopicsOpen = false;
    if (
      viewMode === "provider" &&
      !state.activeGroupId &&
      state.activeAccount?.providerId === targetPid &&
      state.activeAccount?.uuid === uuid &&
      !isMobilePlatform(state.platform)
    ) {
      rerenderPreservingScroll();
      return;
    }
    const targetAccount = state.accounts.find(
      (a) => a.providerId === targetPid && a.uuid === uuid
    );
    const alreadyWarm = state.warmAccounts.some(
      (k) => k.providerId === targetPid && k.uuid === uuid
    );
    if (usesNativeDirectStage(targetAccount)) {
      cueStageError = "";
    }
    const ok = await callCommand(
      "switch_account",
      { providerId: targetPid, uuid },
      alreadyWarm || usesNativeDirectStage(targetAccount)
        ? null
        : { providerId: targetPid, uuid }
    );
    if (ok && isMobilePlatform(state.platform)) {
      const refreshed = snapshot?.accounts.find(
        (a) => a.providerId === targetPid && a.uuid === uuid
      );
      if (usesNativeDirectStage(refreshed)) {
        await setModal({ kind: "cue-auth", providerId: targetPid, uuid });
      }
    }
  };

  const openExternalDirectSession = async (ext: ExternalAgentRecord) => {
    const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
    clearUnreadForTarget(unreadKeyForAccount(pid, ext.id));
    directTopicsOpen = false;
    cueStageError = "";
    viewMode = "provider";
    const ok = await callCommand("switch_account", { providerId: pid, uuid: ext.id }, null);
    if (ok) {
      await setModal({ kind: "cue-auth", providerId: pid, uuid: ext.id });
    }
  };

  document.querySelectorAll<HTMLElement>("[data-mobile-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.mobileTab as MobileTab | undefined;
      if (!next || mobileTab === next) return;
      mobileTab = next;
      mobileQuickMenuOpen = false;
      mobileGroupToolsOpen = false;
      mobileGroupListOpen = true;
      render();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-toggle-qq-group]").forEach((head) => {
    head.addEventListener("click", (ev) => {
      if ((ev.target as HTMLElement | null)?.closest(".reorder-stack")) return;
      const groupKey = head.dataset.toggleQqGroup;
      if (!groupKey) return;
      if (mobileCollapsedGroups.has(groupKey)) {
        mobileCollapsedGroups.delete(groupKey);
      } else {
        mobileCollapsedGroups.add(groupKey);
      }
      saveCollapsedMobileGroups();
      rerenderPreservingScroll();
    });
  });

  document.querySelector("#mobile-quick-menu-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    mobileQuickMenuOpen = !mobileQuickMenuOpen;
    rerenderPreservingScroll();
  });

  document.querySelector("#mobile-quick-backdrop")?.addEventListener("click", () => {
    mobileQuickMenuOpen = false;
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-quick-add-provider]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const targetPid = btn.dataset.quickAddProvider as ProviderId | undefined;
      mobileQuickMenuOpen = false;
      if (!targetPid) return;
      await openAddModalForProvider(targetPid);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-quick-action]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const action = btn.dataset.quickAction;
      mobileQuickMenuOpen = false;
      if (action === "create-group") {
        await openCreateGroupModal(state);
      } else if (action === "external") {
        await openExternalAgentsModal();
      } else if (action === "sync") {
        await openSyncModal();
      }
    });
  });

  const mobileMsgSearchInput = document.querySelector<HTMLInputElement>("#mobile-messages-search");
  mobileMsgSearchInput?.addEventListener("input", () => {
    mobileMessagesQuery = mobileMsgSearchInput.value;
    rerenderPreservingScroll();
  });

  document.querySelector("#mobile-messages-search-clear")?.addEventListener("click", () => {
    mobileMessagesQuery = "";
    rerenderPreservingScroll();
  });

  const mobileSearchInput = document.querySelector<HTMLInputElement>("#mobile-contact-search");
  mobileSearchInput?.addEventListener("input", () => {
    mobileContactQuery = mobileSearchInput.value;
    rerenderPreservingScroll();
  });

  document.querySelector("#mobile-contact-search-clear")?.addEventListener("click", () => {
    mobileContactQuery = "";
    rerenderPreservingScroll();
  });

  document.querySelector("#mobile-goto-contacts-btn")?.addEventListener("click", () => {
    mobileTab = "contacts";
    render();
  });

  document.querySelectorAll<HTMLElement>("[data-mobile-ext-chat-id]").forEach((row) => {
    row.addEventListener("click", async (ev) => {
      if (
        (ev.target as HTMLElement | null)?.closest(".mob-drag-handle, [data-desktop-pin-id]") ||
        Date.now() < suppressMobileRowClickUntilMs
      ) {
        return;
      }
      if (modal.kind !== "none") return;
      const eid = row.dataset.mobileExtChatId;
      const ext = (state.externalAgents ?? []).find((e) => e.id === eid);
      if (ext) {
        await openExternalDirectSession(ext);
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-desktop-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.desktopTab as DesktopTab | undefined;
      if (!next) return;
      desktopTab = next;
      desktopRailAiPage = 0;
      desktopQuickMenuOpen = false;
      const extTab = findDesktopExtensionTab(next);
      if (extTab && snapshot) {
        extTab.onSelect?.(buildDesktopExtensionContext(snapshot));
      }
      syncDesktopOverlayActive();
      rerenderPreservingScroll();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-dock-domain]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const domain = btn.dataset.dockDomain;
      if (!domain) return;
      desktopQuickMenuOpen = false;
      desktopRailAiPage = 0;
      if (domain === "ai") {
        if (findDesktopExtensionTab(desktopTab)) {
          desktopTab = "chats";
        }
      } else {
        desktopTab = domain;
        const extTab = findDesktopExtensionTab(domain);
        if (extTab && snapshot) {
          extTab.onSelect?.(buildDesktopExtensionContext(snapshot));
        }
      }
      syncDesktopOverlayActive();
      rerenderPreservingScroll();
    });
  });

  document.querySelector("#glass-cmd-palette-btn")?.addEventListener("click", () => {
    void setModal({ kind: "command-palette", query: "" }).then(() => {
      document.querySelector<HTMLInputElement>("#cmd-palette-input")?.focus();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-chat-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.dataset.chatFilter;
      if (!next || isUnsupportedProviderId(next, snapshot)) return;
      const isDesktop = Boolean(snapshot && !isMobilePlatform(snapshot.platform));
      if (
        chatPlatformFilter === next &&
        (!isDesktop || desktopTab === "chats")
      ) {
        return;
      }
      saveScrollPosition();
      const bar = btn.closest<HTMLElement>(".wx-chat-filter-bar");
      if (bar) lastChatFilterBarScrollLeft = bar.scrollLeft;
      if (isDesktop) {
        desktopTab = "chats";
        desktopQuickMenuOpen = false;
        syncDesktopOverlayActive();
      }
      setChatPlatformFilter(next);
      scrollOffsets["desktop:chats"] = 0;
      scrollOffsets["mobile:messages"] = 0;
      render();
      restoreScrollPosition();
    });
  });

  document.querySelector("#chat-filter-config-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    const orderDraft = buildAllChatPlatformFilterPills(state)
      .filter((p) => p.id !== "all")
      .map((p) => p.id);
    const hiddenDraft = chatFilterPrefs.hidden.filter((id) => orderDraft.includes(id));
    void setModal({
      kind: "chat-filter-config",
      orderDraft,
      hiddenDraft,
    });
  });

  document.querySelectorAll<HTMLInputElement>("[data-filter-toggle-id]").forEach((cb) => {
    cb.addEventListener("change", () => {
      if (modal.kind !== "chat-filter-config") return;
      const id = cb.dataset.filterToggleId;
      if (!id) return;
      const nextHidden = new Set(modal.hiddenDraft);
      if (cb.checked) nextHidden.delete(id);
      else nextHidden.add(id);
      modal.hiddenDraft = [...nextHidden];
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-filter-move-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "chat-filter-config") return;
      const id = btn.dataset.filterMoveId;
      const dir = btn.dataset.filterMoveDir;
      if (!id || (dir !== "up" && dir !== "down")) return;
      const idx = modal.orderDraft.indexOf(id);
      if (idx === -1) return;
      const targetIdx = dir === "up" ? idx - 1 : idx + 1;
      if (targetIdx < 0 || targetIdx >= modal.orderDraft.length) return;
      const next = [...modal.orderDraft];
      [next[idx], next[targetIdx]] = [next[targetIdx], next[idx]];
      modal.orderDraft = next;
      rerenderPreservingScroll();
    });
  });

  document.querySelector("#chat-filter-reset-btn")?.addEventListener("click", () => {
    if (modal.kind !== "chat-filter-config") return;
    modal.orderDraft = buildDefaultChatPlatformFilterPills(state)
      .filter((p) => p.id !== "all")
      .map((p) => p.id);
    modal.hiddenDraft = [];
    rerenderPreservingScroll();
  });

  document.querySelector("#chat-filter-save-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "chat-filter-config") return;
    saveChatFilterPrefs({
      order: modal.orderDraft,
      hidden: modal.hiddenDraft,
    });
    if (chatPlatformFilter !== "all" && chatFilterPrefs.hidden.includes(chatPlatformFilter)) {
      setChatPlatformFilter("all");
    }
    await setModal({ kind: "none" });
    showInlineNotice(t("已保存筛选栏设置"));
  });

  const desktopSearchInput = document.querySelector<HTMLInputElement>("#desktop-search-input");
  desktopSearchInput?.addEventListener("input", () => {
    desktopSearchQuery = desktopSearchInput.value;
    rerenderPreservingScroll();
  });

  document.querySelector("#desktop-search-clear")?.addEventListener("click", () => {
    desktopSearchQuery = "";
    rerenderPreservingScroll();
  });

  document.querySelector("#desktop-quick-plus-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    const extTab = findDesktopExtensionTab(desktopTab);
    if (extTab) {
      desktopQuickMenuOpen = false;
      extTab.onPlusClick(buildDesktopExtensionContext(state));
      return;
    }
    if (desktopTab === "notes") {
      desktopQuickMenuOpen = false;
      void setModal({
        kind: "note-editor",
        noteId: null,
        titleDraft: "",
        contentDraft: "",
        tagsDraft: "",
        pinnedDraft: false,
        sourceLabelDraft: null,
        previewMode: false,
      });
      return;
    }
    if (desktopTab === "pools") {
      desktopQuickMenuOpen = false;
      void openProxyPoolModal({ createNew: true });
      return;
    }
    if (desktopTab === "chats") {
      const effective = resolveEffectiveChatFilter(buildChatPlatformFilterPills(state));
      if (effective === "group") {
        desktopQuickMenuOpen = false;
        void openCreateGroupModal(state);
        return;
      }
      if (effective === "external") {
        desktopQuickMenuOpen = false;
        void openExternalAgentsModal();
        return;
      }
      if (effective !== "all") {
        desktopQuickMenuOpen = false;
        void openAddModalForProvider(effective as ProviderId);
        return;
      }
    }
    desktopQuickMenuOpen = !desktopQuickMenuOpen;
    rerenderPreservingScroll();
  });

  document.querySelector("#desktop-quick-backdrop")?.addEventListener("click", () => {
    desktopQuickMenuOpen = false;
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-desktop-quick-add]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const targetPid = btn.dataset.desktopQuickAdd as ProviderId | undefined;
      desktopQuickMenuOpen = false;
      if (!targetPid) return;
      await openAddModalForProvider(targetPid);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-desktop-add-provider]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const targetPid = btn.dataset.desktopAddProvider as ProviderId | undefined;
      if (!targetPid) return;
      await openAddModalForProvider(targetPid);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-desktop-quick-action]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const action = btn.dataset.desktopQuickAction;
      desktopQuickMenuOpen = false;
      if (action === "create-group") {
        await openCreateGroupModal(state);
      } else if (action === "new-note") {
        await setModal({
          kind: "note-editor",
          noteId: null,
          titleDraft: "",
          contentDraft: "",
          tagsDraft: "",
          pinnedDraft: false,
          sourceLabelDraft: null,
          previewMode: false,
        });
      } else if (action === "custom-provider") {
        await setModal({
          kind: "custom-provider",
          nameDraft: "",
          shortNameDraft: "",
          entryUrlDraft: "",
          allowedHostsDraft: "",
        });
      } else if (action === "external") {
        await openExternalAgentsModal();
      } else if (action === "proxy-pool-create") {
        await openProxyPoolModal({ createNew: true });
      } else if (action === "proxy-pool") {
        await openProxyPoolModal();
      } else if (action === "sync") {
        await openSyncModal();
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-edit-proxy-pool-id]").forEach((card) => {
    card.addEventListener("click", () => {
      const pid = card.dataset.editProxyPoolId;
      void openProxyPoolModal(pid ? { poolId: pid } : undefined);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-toggle-desktop-group]").forEach((head) => {
    head.addEventListener("click", (ev) => {
      if ((ev.target as HTMLElement | null)?.closest(".reorder-stack")) return;
      const groupKey = head.dataset.toggleDesktopGroup;
      if (!groupKey) return;
      toggleDesktopCollapsedGroup(groupKey);
      rerenderPreservingScroll();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-chat-sort-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next: DesktopChatSortMode = btn.dataset.chatSortMode === "recent" ? "recent" : "manual";
      if (desktopChatSortMode === next) return;
      desktopChatSortMode = next;
      saveDesktopChatSortMode(next);
      rerenderPreservingScroll();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-chat-sort-toggle]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const next: DesktopChatSortMode = desktopChatSortMode === "recent" ? "manual" : "recent";
      desktopChatSortMode = next;
      saveDesktopChatSortMode(next);
      rerenderPreservingScroll();
    });
  });

  document.querySelector("#dock-rail-pager-btn")?.addEventListener("click", (ev) => {
    const btn = ev.currentTarget as HTMLButtonElement;
    const total = Math.max(1, Number(btn.dataset.dockPagerTotal || "1"));
    const delta = (ev as MouseEvent).shiftKey ? -1 : 1;
    desktopRailAiPage = (desktopRailAiPage + delta + total) % total;
    rerenderPreservingScroll();
  });

  document.querySelector<HTMLElement>(".lg-dock-rail .wx-rail-nav")?.addEventListener(
    "wheel",
    (ev) => {
      const pager = document.querySelector<HTMLButtonElement>("#dock-rail-pager-btn");
      if (!pager || Math.abs(ev.deltaY) < 8) return;
      const now = Date.now();
      if (now - lastDockWheelAt < 180) return;
      lastDockWheelAt = now;
      ev.preventDefault();
      const total = Math.max(1, Number(pager.dataset.dockPagerTotal || "1"));
      const delta = ev.deltaY > 0 ? 1 : -1;
      desktopRailAiPage = (desktopRailAiPage + delta + total) % total;
      rerenderPreservingScroll();
    },
    { passive: false }
  );

  document.querySelectorAll<HTMLElement>(".wx-chat-row[data-chat-entry-id]").forEach((row) => {
    row.addEventListener("dragstart", (ev) => {
      if (
        row.getAttribute("draggable") !== "true" ||
        isMobilePlatform(state.platform) ||
        modal.kind !== "none" ||
        busy
      ) {
        ev.preventDefault();
        return;
      }
      const entryId = row.dataset.chatEntryId;
      if (!entryId) {
        ev.preventDefault();
        return;
      }
      draggingChatEntryId = entryId;
      draggingChatEntryPinned = row.dataset.chatPinned === "1";
      if (ev.dataTransfer) {
        ev.dataTransfer.effectAllowed = "move";
        ev.dataTransfer.setData("text/plain", entryId);
      }
      requestAnimationFrame(() => row.classList.add("dragging"));
    });

    row.addEventListener("dragover", (ev) => {
      if (!draggingChatEntryId) return;
      const targetId = row.dataset.chatEntryId;
      const targetPinned = row.dataset.chatPinned === "1";
      if (!targetId || targetId === draggingChatEntryId || targetPinned !== draggingChatEntryPinned) {
        return;
      }
      ev.preventDefault();
      if (ev.dataTransfer) ev.dataTransfer.dropEffect = "move";
      const rect = row.getBoundingClientRect();
      const insertBefore = ev.clientY < rect.top + rect.height / 2;
      row.classList.toggle("drag-over-top", insertBefore);
      row.classList.toggle("drag-over-bottom", !insertBefore);
    });

    row.addEventListener("dragleave", (ev) => {
      if (row.contains(ev.relatedTarget as Node | null)) return;
      row.classList.remove("drag-over-top", "drag-over-bottom");
    });

    row.addEventListener("drop", (ev) => {
      if (!draggingChatEntryId) return;
      ev.preventDefault();
      ev.stopPropagation();
      const srcId = draggingChatEntryId;
      const srcPinned = draggingChatEntryPinned;
      const targetId = row.dataset.chatEntryId;
      const targetPinned = row.dataset.chatPinned === "1";
      const insertBefore = row.classList.contains("drag-over-top");
      row.classList.remove("drag-over-top", "drag-over-bottom");
      draggingChatEntryId = null;
      if (!targetId || targetId === srcId || targetPinned !== srcPinned) return;

      const visibleIds = Array.from(
        document.querySelectorAll<HTMLElement>(".wx-chat-row[data-chat-entry-id]")
      )
        .map((el) => el.dataset.chatEntryId)
        .filter((x): x is string => Boolean(x));

      const reorderedVisible = [...visibleIds];
      const fromVis = reorderedVisible.indexOf(srcId);
      if (fromVis === -1) return;
      reorderedVisible.splice(fromVis, 1);
      const toVis = reorderedVisible.indexOf(targetId);
      if (toVis === -1) return;
      reorderedVisible.splice(insertBefore ? toVis : toVis + 1, 0, srcId);

      applyChatOrderReorder(visibleIds, reorderedVisible);
      rerenderPreservingScroll();
    });

    row.addEventListener("dragend", () => {
      draggingChatEntryId = null;
      document
        .querySelectorAll<HTMLElement>(".wx-chat-row.dragging, .wx-chat-row.drag-over-top, .wx-chat-row.drag-over-bottom")
        .forEach((el) => el.classList.remove("dragging", "drag-over-top", "drag-over-bottom"));
    });
  });

  document.querySelectorAll<HTMLElement>("[data-desktop-pin-id]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const itemId = btn.dataset.desktopPinId;
      if (!itemId) return;
      toggleDesktopPin(itemId);
      rerenderPreservingScroll();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-desktop-ext-id]").forEach((row) => {
    row.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const eid = row.dataset.desktopExtId;
      const ext = (state.externalAgents ?? []).find((e) => e.id === eid);
      if (!ext) return;
      const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
      clearUnreadForTarget(unreadKeyForAccount(pid, ext.id));
      directTopicsOpen = false;
      cueStageError = "";
      viewMode = "provider";
      await callCommand("switch_account", { providerId: pid, uuid: ext.id }, null);
    });
  });

  document.querySelector("#desktop-drawer-toggle-btn")?.addEventListener("click", () => {
    void setDesktopDrawerOpen(!desktopDrawerOpen);
  });

  document.querySelector("#desktop-drawer-close-btn")?.addEventListener("click", () => {
    void setDesktopDrawerOpen(false);
  });

  const syncDrawerIfNeeded = () => {
    if (!desktopDrawerOpen) return;
    const hasDrawerEl = Boolean(document.querySelector(".wx-detail-drawer"));
    if (canShowDesktopDrawer() !== hasDrawerEl) {
      rerenderPreservingScroll();
    }
  };

  document.querySelectorAll<HTMLButtonElement>("[data-toggle-desktop-pane]").forEach((btn) => {
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const pane = btn.dataset.toggleDesktopPane;
      if (pane === "rail") {
        desktopSidebarLayout.railVisible = !desktopSidebarLayout.railVisible;
      } else if (pane === "list") {
        desktopSidebarLayout.listVisible = !desktopSidebarLayout.listVisible;
      } else {
        return;
      }
      saveDesktopSidebarLayout();
      applyDesktopSidebarDom(true);
      syncDesktopLeftPaneWidthToBackend(true);
      syncDrawerIfNeeded();
    });
  });

  const attachColResizer = (
    el: HTMLElement | null,
    onMove: (dx: number, startRail: number, startList: number) => void,
    onReset: () => void
  ) => {
    if (!el) return;
    el.addEventListener("dblclick", (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
      onReset();
      saveDesktopSidebarLayout();
      applyDesktopSidebarDom(true);
      syncDesktopLeftPaneWidthToBackend(true);
      syncDrawerIfNeeded();
    });
    el.addEventListener("pointerdown", (ev) => {
      if (ev.button !== 0 || modal.kind !== "none") return;
      ev.preventDefault();
      ev.stopPropagation();
      el.setPointerCapture(ev.pointerId);
      el.classList.add("dragging");
      document.body.classList.add("wx-col-resizing");
      const startX = ev.clientX;
      const startRail = desktopSidebarLayout.railWidth;
      const startList = desktopSidebarLayout.listWidth;
      const handleMove = (mv: PointerEvent) => {
        onMove(mv.clientX - startX, startRail, startList);
        applyDesktopSidebarDom(false);
        syncDesktopLeftPaneWidthToBackend(false);
      };
      const handleUp = () => {
        el.classList.remove("dragging");
        document.body.classList.remove("wx-col-resizing");
        el.removeEventListener("pointermove", handleMove);
        el.removeEventListener("pointerup", handleUp);
        el.removeEventListener("pointercancel", handleUp);
        saveDesktopSidebarLayout();
        applyDesktopSidebarDom(false);
        syncDesktopLeftPaneWidthToBackend(true);
        syncDrawerIfNeeded();
      };
      el.addEventListener("pointermove", handleMove);
      el.addEventListener("pointerup", handleUp);
      el.addEventListener("pointercancel", handleUp);
    });
  };

  attachColResizer(
    document.querySelector<HTMLElement>("#wx-rail-resizer"),
    (dx, startRail) => {
      const raw = startRail + dx;
      if (raw < DESKTOP_RAIL_COLLAPSE_THRESHOLD) {
        desktopSidebarLayout.railVisible = false;
      } else {
        desktopSidebarLayout.railVisible = true;
        desktopSidebarLayout.railWidth = Math.max(
          DESKTOP_RAIL_MIN_W,
          Math.min(DESKTOP_RAIL_MAX_W, Math.round(raw))
        );
      }
    },
    () => {
      desktopSidebarLayout.railVisible = true;
      desktopSidebarLayout.railWidth = DESKTOP_RAIL_DEFAULT_W;
    }
  );

  attachColResizer(
    document.querySelector<HTMLElement>("#wx-list-resizer"),
    (dx, _startRail, startList) => {
      const raw = startList + dx;
      if (raw < DESKTOP_LIST_COLLAPSE_THRESHOLD) {
        desktopSidebarLayout.listVisible = false;
      } else {
        desktopSidebarLayout.listVisible = true;
        desktopSidebarLayout.listWidth = Math.max(
          DESKTOP_LIST_MIN_W,
          Math.min(DESKTOP_LIST_MAX_W, Math.round(raw))
        );
      }
    },
    () => {
      desktopSidebarLayout.listVisible = true;
      desktopSidebarLayout.listWidth = DESKTOP_LIST_DEFAULT_W;
    }
  );

  document.querySelector("#drawer-group-edit-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await openEditGroupModal(g);
  });

  document.querySelector("#drawer-group-edit-add-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await openEditGroupModal(g);
  });

  document.querySelector("#drawer-group-knowledge-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await openGroupKnowledgeModal(g);
  });

  document.querySelector("#drawer-group-export-btn")?.addEventListener("click", () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g && g.messages.length > 0) {
      void exportConversationMarkdown(`${g.name}.md`, t("群聊：{0}", g.name), g.messages, `group:${g.id}`);
    }
  });

  document.querySelector("#drawer-group-clear-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await callCommand("clear_group_messages", { groupId: g.id });
  });

  document.querySelector("#drawer-group-delete-btn")?.addEventListener("click", async () => {
    const g =
      state.groupChats.find((x) => x.id === state.activeGroupId) ??
      state.groupChats[0];
    if (g) await setModal({ kind: "delete-group", group: g });
  });

  document.querySelector("#drawer-ext-edit-btn")?.addEventListener("click", async () => {
    const ext = findExternalAgent(state, state.activeAccount);
    if (ext) await openExternalAgentsModal(ext);
  });

  document.querySelector("#wx-group-target-popover-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    groupTargetPopoverOpen = !groupTargetPopoverOpen;
    rerenderPreservingScroll();
  });

  document.querySelector("#wx-target-popover-close")?.addEventListener("click", () => {
    groupTargetPopoverOpen = false;
    rerenderPreservingScroll();
  });

  document.querySelector("#community-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none") return;
    void openCommunityModal(false);
  });

  document.querySelector("#sponsor-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none") return;
    void setModal({ kind: "sponsor" });
  });

  document.querySelector("#settings-community-btn")?.addEventListener("click", () => {
    void openCommunityModal(false);
  });

  document.querySelector("#settings-sponsor-btn")?.addEventListener("click", () => {
    void setModal({ kind: "sponsor" });
  });

  document.querySelector("#settings-update-btn")?.addEventListener("click", async () => {
    await setModal({ kind: "update" });
    const stale =
      !updateState.result ||
      (!updateState.result.hasUpdate && Date.now() - updateState.lastCheckedAt > 5 * 60 * 1000);
    if (stale && !updateState.checking && !updateState.installing) {
      await runCheckForUpdates(false);
    }
  });

  document.querySelector("#update-community-btn")?.addEventListener("click", () => {
    void openCommunityModal(false);
  });

  document.querySelector("#community-refresh-btn")?.addEventListener("click", () => {
    if (modal.kind === "community" && !modal.loading) {
      void openCommunityModal(true);
    }
  });

  document.querySelector("#community-copy-wechat-btn")?.addEventListener("click", (ev) => {
    const btn = ev.currentTarget as HTMLButtonElement;
    const wechatId = btn.dataset.copyWechat ?? "";
    void copyTextWithFlash(wechatId, btn, t("已复制群号"));
  });

  document.querySelector("#community-copy-telegram-btn")?.addEventListener("click", (ev) => {
    const btn = ev.currentTarget as HTMLButtonElement;
    const telegramUrl = btn.dataset.copyTelegram ?? "";
    void copyTextWithFlash(telegramUrl, btn, t("已复制链接"));
  });

  document.querySelector("#community-open-telegram-btn")?.addEventListener("click", async (ev) => {
    const url = (ev.currentTarget as HTMLButtonElement).dataset.telegramUrl;
    if (!url) return;
    await invoke("open_external_url", { url }).catch(() => {});
  });

  document.querySelector("#community-open-github-btn")?.addEventListener("click", async (ev) => {
    const url = (ev.currentTarget as HTMLButtonElement).dataset.githubUrl;
    if (!url) return;
    await invoke("open_external_url", { url }).catch(() => {});
  });

  document.querySelectorAll<HTMLElement>("[data-wx-drag]").forEach((el) => {
    el.addEventListener("mousedown", (ev) => {
      if (isMobilePlatform(state.platform) || ev.button !== 0 || modal.kind !== "none") return;
      const target = ev.target as HTMLElement | null;
      if (
        target?.closest(
          "button, a, input, textarea, select, [role='button'], [role='menu'], .wx-search-box, .wx-mode-seg, .wx-pane-toggle-group, .wx-col-resizer"
        )
      ) {
        return;
      }
      if (ev.detail === 2) {
        void invoke("window_control", { action: "toggle_maximize" }).catch(() => {});
      } else {
        void invoke("window_control", { action: "start_dragging" }).catch(() => {});
      }
    });
  });

  document.querySelector("#win-minimize-btn")?.addEventListener("click", () => {
    void invoke("window_control", { action: "minimize" }).catch(() => {});
  });
  document.querySelector("#win-maximize-btn")?.addEventListener("click", () => {
    void invoke("window_control", { action: "toggle_maximize" }).catch(() => {});
  });
  document.querySelector("#win-close-btn")?.addEventListener("click", () => {
    void invoke("window_control", { action: "close" }).catch(() => {});
  });

  document.querySelector("#group-chat-rail-btn")?.addEventListener("click", async () => {
    if (viewMode === "groups") {
      if (isMobilePlatform(state.platform) && !mobileGroupListOpen) {
        mobileGroupListOpen = true;
        render();
      }
      return;
    }
    if (modal.kind !== "none") {
      await setModal({ kind: "none" });
    }
    viewMode = "groups";
    mobileGroupListOpen = isMobilePlatform(state.platform) && !state.activeGroupId;
    const targetId = state.activeGroupId ?? state.groupChats[0]?.id ?? null;
    await callCommand("select_group_chat", { groupId: targetId });
  });

  document.querySelector("#mobile-group-back-btn")?.addEventListener("click", () => {
    mobileGroupToolsOpen = false;
    mobileGroupListOpen = true;
    render();
  });

  document.querySelector("#mobile-group-tools-toggle-btn")?.addEventListener("click", () => {
    mobileGroupToolsOpen = !mobileGroupToolsOpen;
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const nextId = btn.dataset.provider as ProviderId;
      if (!nextId || (viewMode === "provider" && nextId === state.selectedProviderId)) return;
      if (modal.kind !== "none") {
        await setModal({ kind: "none" });
      }
      viewMode = "provider";
      await callCommand("select_provider", { providerId: nextId });
    });
  });

  const handleOpenCreateGroup = async (ev: Event) => {
    ev.stopPropagation();
    await openCreateGroupModal(state);
  };
  document.querySelector("#create-group-btn")?.addEventListener("click", handleOpenCreateGroup);
  document.querySelector("#stage-create-group-btn")?.addEventListener("click", handleOpenCreateGroup);

  const handleOpenExternalAgents = async (ev: Event) => {
    ev.stopPropagation();
    await openExternalAgentsModal();
  };
  document
    .querySelector("#manage-external-agents-btn")
    ?.addEventListener("click", handleOpenExternalAgents);
  document.querySelector("#rail-brain-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    void openBrainModal("model");
  });
  document.querySelector("#open-brain-mobile-btn")?.addEventListener("click", (ev) => {
    ev.stopPropagation();
    void openBrainModal("model");
  });
  document
    .querySelector("#open-external-agents-from-group-btn")
    ?.addEventListener("click", handleOpenExternalAgents);

  document.querySelectorAll<HTMLElement>("[data-open-ext-agent-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const eid = btn.dataset.openExtAgentId;
      const ext = (state.externalAgents ?? []).find((a) => a.id === eid);
      if (ext) {
        await openExternalAgentsModal(ext);
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-edit-group-id]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const gid = btn.dataset.editGroupId;
      const g = state.groupChats.find((x) => x.id === gid);
      if (g) {
        await openEditGroupModal(g);
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-delete-group-id]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const gid = btn.dataset.deleteGroupId;
      const g = state.groupChats.find((x) => x.id === gid);
      if (g) {
        await setModal({ kind: "delete-group", group: g });
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-select-group-id]").forEach((row) => {
    row.addEventListener("click", async (ev) => {
      if (
        (ev.target as HTMLElement | null)?.closest(".reorder-stack, .mob-drag-handle, [data-desktop-pin-id]") ||
        Date.now() < suppressMobileRowClickUntilMs
      ) {
        return;
      }
      if (modal.kind !== "none") return;
      const gid = row.dataset.selectGroupId;
      if (!gid) return;
      clearUnreadForTarget(unreadKeyForGroup(gid));
      if (isMobilePlatform(state.platform)) {
        viewMode = "groups";
        mobileQuickMenuOpen = false;
      }
      mobileGroupListOpen = false;
      if (gid === state.activeGroupId) {
        render();
        return;
      }
      forceChatScrollBottomKeys.add(`group:${gid}`);
      await callCommand("select_group_chat", { groupId: gid });
    });
  });

  document.querySelector("#group-knowledge-btn")?.addEventListener("click", async () => {
    const activeGroup = state.activeGroupId
      ? state.groupChats.find((g) => g.id === state.activeGroupId)
      : undefined;
    if (activeGroup) {
      await openGroupKnowledgeModal(activeGroup);
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-pin-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const msgId = btn.dataset.pinMsgId;
      const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
      const msg = activeGroup?.messages.find((m) => m.id === msgId);
      if (!msg || !msg.content.trim()) return;
      const prefix =
        msg.role === "user"
          ? t("[用户]")
          : `[${resolveGroupMessageSenderName(state, msg)}]`;
      await callCommand("append_group_shared_context", {
        groupId: state.activeGroupId,
        snippet: `${prefix}: ${msg.content.trim()}`,
      });
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-retry-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const msgId = btn.dataset.retryMsgId;
      if (!msgId) return;
      delete groupApprovalInputDrafts[msgId];
      await callCommand("retry_group_message", {
        groupId: state.activeGroupId,
        msgId,
        resumeCommander: btn.hasAttribute("data-continue-commander"),
      });
    });
  });

  const submitGroupApproval = async (msgId: string, decision: string) => {
    if (!state.activeGroupId || !msgId || !decision) return;
    const inp = document.querySelector<HTMLInputElement>(
      `[data-group-approval-input="${CSS.escape(msgId)}"]`
    );
    const inputText = inp ? inp.value : groupApprovalInputDrafts[msgId];
    delete groupApprovalInputDrafts[msgId];
    if (inp) inp.value = "";
    try {
      snapshot = await invoke<ManagerSnapshot>("resolve_group_approval", {
        groupId: state.activeGroupId,
        msgId,
        decision,
        inputText: inputText != null ? inputText : null,
      });
      rerenderPreservingScroll();
    } catch (err) {
      showInlineNotice(String(err));
    }
  };

  document.querySelectorAll<HTMLInputElement>("[data-group-approval-input]").forEach((inp) => {
    const msgId = inp.dataset.groupApprovalInput ?? "";
    if (!msgId) return;
    inp.addEventListener("input", () => {
      groupApprovalInputDrafts[msgId] = inp.value;
    });
    inp.addEventListener("keydown", (ev) => {
      if (ev.key === "Enter" && !isImeComposingKeyEvent(ev)) {
        ev.preventDefault();
        void submitGroupApproval(msgId, "submit");
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-group-approve-msg-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const msgId = btn.dataset.groupApproveMsgId ?? "";
      const decision = btn.dataset.groupApproveDecision ?? "";
      if (!msgId || !decision) return;
      void submitGroupApproval(msgId, decision);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-media-preview-btn]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const mediaKind = (btn.dataset.mediaKind || "file") as
        | "image"
        | "video"
        | "audio"
        | "document"
        | "file";
      const url = btn.dataset.mediaUrl || "";
      const localPath = btn.dataset.mediaCache || null;
      const mimeType = btn.dataset.mediaMime || null;
      const name = btn.dataset.mediaName || t("附件");
      const textPreview = btn.dataset.mediaPreviewText || null;
      const sizeRaw = btn.dataset.mediaSize ? Number(btn.dataset.mediaSize) : null;
      const isPdf =
        (mimeType || "").toLowerCase().includes("pdf") ||
        name.toLowerCase().endsWith(".pdf");
      const cachedPdf = localPath ? pdfPreviewPagesCache.get(localPath) : url ? pdfPreviewPagesCache.get(url) : undefined;
      const previewModal = {
        kind: "media-preview" as const,
        mediaKind,
        url,
        localPath,
        mimeType,
        name,
        textPreview,
        sizeBytes: Number.isFinite(sizeRaw) ? sizeRaw : null,
        loading: isPdf ? !cachedPdf && Boolean(localPath || url) : Boolean(localPath),
        loadedText: null as string | null,
        loadedBlobUrl: localPath ? mediaObjectUrlCache.get(localPath) ?? null : null,
        pdfPages: cachedPdf?.pages ?? null,
        pdfPageCount: cachedPdf?.pageCount ?? null,
        error: null as string | null,
      };
      await setModal(previewModal);
      if (localPath) {
        try {
          const payload = await fetchCachedMediaPayload(localPath);
          const payloadIsPdf = isPdf || (payload.mimeType || "").toLowerCase().includes("pdf");
          if (payloadIsPdf) {
            const rendered = await renderPdfPagesFromBase64(localPath, payload.dataBase64);
            if ((modal as unknown) === previewModal) {
              previewModal.loading = false;
              previewModal.loadedText = payload.textContent ?? previewModal.textPreview ?? null;
              previewModal.pdfPages = rendered.pages;
              previewModal.pdfPageCount = rendered.pageCount;
              if (!previewModal.mimeType) previewModal.mimeType = payload.mimeType;
              render();
            }
          } else {
            const blobUrl = await getOrCreateMediaBlobUrl(localPath);
            if ((modal as unknown) === previewModal) {
              previewModal.loading = false;
              previewModal.loadedText = payload.textContent ?? previewModal.textPreview ?? null;
              previewModal.loadedBlobUrl = blobUrl;
              if (!previewModal.mimeType) previewModal.mimeType = payload.mimeType;
              render();
            }
          }
        } catch (err) {
          if ((modal as unknown) === previewModal) {
            previewModal.loading = false;
            previewModal.error = String(err);
            render();
          }
        }
      } else if (isPdf && url) {
        try {
          const rendered = await renderPdfPagesFromUrl(url);
          if ((modal as unknown) === previewModal) {
            previewModal.loading = false;
            previewModal.pdfPages = rendered.pages;
            previewModal.pdfPageCount = rendered.pageCount;
            render();
          }
        } catch (err) {
          if ((modal as unknown) === previewModal) {
            previewModal.loading = false;
            previewModal.error = String(err);
            render();
          }
        }
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-media-save-cache]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cacheFile = btn.dataset.mediaSaveCache;
      const suggestedName = btn.dataset.mediaSaveName || null;
      if (!cacheFile) return;
      try {
        const savedPath = await invoke<string>("save_cached_media_to_downloads", {
          cacheFile,
          suggestedName,
        });
        showInlineNotice(t("已保存：{0}", savedPath));
      } catch (err) {
        showInlineNotice(String(err));
      }
    });
  });

  document.querySelector("#media-preview-copy-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "media-preview") return;
    const text = modal.loadedText ?? modal.textPreview ?? "";
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      showInlineNotice(t("已复制全文"));
    } catch {
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-sync-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId || busy) return;
      const msgId = btn.dataset.syncMsgId;
      if (!msgId || syncingMsgIds.has(msgId)) return;
      syncingMsgIds.add(msgId);
      rerenderPreservingScroll();
      try {
        await callCommand("sync_group_message_reply", {
          groupId: state.activeGroupId,
          msgId,
        });
      } finally {
        syncingMsgIds.delete(msgId);
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelector("#group-edit-members-btn")?.addEventListener("click", async () => {
    const activeGroup = state.activeGroupId
      ? state.groupChats.find((g) => g.id === state.activeGroupId)
      : undefined;
    if (activeGroup) {
      await openEditGroupModal(activeGroup);
    }
  });

  document.querySelector("#group-clear-msgs-btn")?.addEventListener("click", async () => {
    if (!state.activeGroupId) return;
    await callCommand("clear_group_messages", { groupId: state.activeGroupId });
  });

  document.querySelector("#group-search-toggle-btn")?.addEventListener("click", () => {
    groupSearchOpen = !groupSearchOpen;
    if (!groupSearchOpen) {
      groupSearchQuery = "";
    }
    rerenderPreservingScroll();
    if (groupSearchOpen) {
      document.querySelector<HTMLInputElement>("#group-search-input")?.focus();
    }
  });

  document.querySelector<HTMLInputElement>("#group-search-input")?.addEventListener("input", (ev) => {
    groupSearchQuery = (ev.currentTarget as HTMLInputElement).value;
    rerenderPreservingScroll();
  });

  document.querySelector("#group-search-clear-btn")?.addEventListener("click", () => {
    groupSearchOpen = false;
    groupSearchQuery = "";
    rerenderPreservingScroll();
  });

  document.querySelector("#group-export-md-btn")?.addEventListener("click", () => {
    const activeGroup = state.activeGroupId
      ? state.groupChats.find((g) => g.id === state.activeGroupId)
      : undefined;
    if (!activeGroup) return;
    void exportConversationMarkdown(
      `${activeGroup.name}.md`,
      t("群聊：{0}", activeGroup.name),
      activeGroup.messages,
      `group:${activeGroup.id}`
    );
  });

  document.querySelectorAll<HTMLButtonElement>("[data-resend-group-msg-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const gid = state.activeGroupId;
      if (!gid || groupSending) return;
      const mid = btn.dataset.resendGroupMsgId;
      const activeGroup = state.groupChats.find((g) => g.id === gid);
      const msg = activeGroup?.messages.find((m) => m.id === mid);
      if (!activeGroup || !msg) return;
      groupSending = true;
      forceChatScrollBottomKeys.add(`group:${gid}`);
      render();
      restoreScrollPosition();
      try {
        const uploadAttachments = await rebuildAttachmentsFromMessageMedia(msg.media);
        if (!msg.content.trim() && uploadAttachments.length === 0) return;
        const validTargets = (msg.targets ?? []).filter((t) =>
          activeGroup.members.some((m) => sameAccountKey(m, t))
        );
        const targetMembers =
          validTargets.length > 0 && validTargets.length < activeGroup.members.length
            ? validTargets
            : null;
        await callCommand("send_group_message", {
          groupId: gid,
          content: msg.content,
          targetMembers,
          autoChannels: null,
          attachments: uploadAttachments.length > 0 ? uploadAttachments : undefined,
          replyToId: msg.replyToId ?? null,
        });
      } catch (err) {
        if (snapshot) snapshot.notice = String(err);
      } finally {
        groupSending = false;
        render();
        restoreScrollPosition();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-quote-group-msg-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const mid = btn.dataset.quoteGroupMsgId ?? "";
      if (!mid) return;
      groupReplyToMsgId[state.activeGroupId] = mid;
      rerenderPreservingScroll();
      const input = document.querySelector<HTMLTextAreaElement>("#group-chat-input");
      if (input) {
        input.focus();
      }
    });
  });

  document.querySelector("#group-quote-clear-btn")?.addEventListener("click", () => {
    if (!state.activeGroupId) return;
    groupReplyToMsgId[state.activeGroupId] = null;
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLButtonElement>("[data-copy-group-msg-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const mid = btn.dataset.copyGroupMsgId;
      const activeGroup = state.activeGroupId
        ? state.groupChats.find((g) => g.id === state.activeGroupId)
        : undefined;
      const msg = activeGroup?.messages.find((m) => m.id === mid);
      if (msg?.content) {
        void copyTextWithFlash(msg.content, null);
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-save-note-group-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const mid = btn.dataset.saveNoteGroupId;
      const activeGroup = state.activeGroupId
        ? state.groupChats.find((g) => g.id === state.activeGroupId)
        : undefined;
      const msg = activeGroup?.messages.find((m) => m.id === mid);
      if (!activeGroup || !msg?.content?.trim()) return;
      const senderName =
        msg.role === "user" ? t("我") : resolveGroupMessageSenderName(state, msg);
      const firstLine = msg.content
        .trim()
        .split(/\r?\n/)[0]
        .replace(/^#+\s*/, "")
        .slice(0, 36);
      const saved = await callCommand("upsert_note", {
        id: null,
        title: firstLine || `${activeGroup.name} · ${senderName}`,
        content: msg.content.trim(),
        tags: [activeGroup.name],
        pinned: false,
        sourceLabel: `${activeGroup.name} · ${senderName}`,
      });
      if (saved && snapshot) {
        snapshot.notice = t("已收藏到笔记本");
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>(".md-copy-code-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      const codeEl = btn.closest(".md-code-block")?.querySelector("code");
      if (codeEl?.textContent) {
        void copyTextWithFlash(codeEl.textContent, btn);
      }
    });
  });

  document.querySelector("#group-new-topic-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none" || !state.activeGroupId) return;
    newTopicConfirmGroupId = state.activeGroupId;
    rerenderPreservingScroll();
  });

  document.querySelector("#group-new-topic-cancel-btn")?.addEventListener("click", () => {
    newTopicConfirmGroupId = null;
    rerenderPreservingScroll();
  });

  const startNewTopic = async (keepSharedContext: boolean) => {
    const gid = state.activeGroupId;
    newTopicConfirmGroupId = null;
    if (!gid) return;
    groupDrafts[gid] = "";
    groupTargets[gid] = [];
    groupAutoChannels[gid] = [];
    await callCommand("start_group_new_topic", { groupId: gid, keepSharedContext });
  };

  document.querySelector("#group-new-topic-keep-btn")?.addEventListener("click", () => {
    void startNewTopic(true);
  });

  document.querySelector("#group-new-topic-clean-btn")?.addEventListener("click", () => {
    void startNewTopic(false);
  });

  document.querySelector("#group-pin-round-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "none" || !state.activeGroupId) return;
    const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
    if (!activeGroup) return;
    const round = getLatestRoundCompletedReplies(state, activeGroup);
    if (!round) return;
    const head = round.userText
      ? t("已有结论（议题：{0}）", round.userText.replace(/\s+/g, " ").slice(0, 80))
      : t("已有结论");
    const lines = round.replies.map(
      (r, i) => t("- 观点{0}: {1}", i + 1, r.text.replace(/\s+/g, " ").slice(0, 280))
    );
    const snippet = `${head}\n${lines.join("\n")}`.slice(0, 1800);
    await callCommand("append_group_shared_context", {
      groupId: state.activeGroupId,
      snippet,
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-workflow-mode]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const mode = btn.dataset.workflowMode as GroupWorkflowMode | undefined;
      const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
      if (!mode || !activeGroup || (activeGroup.workflowMode ?? "parallel") === mode) return;
      await callCommand("update_group_workflow", {
        groupId: activeGroup.id,
        workflowMode: mode,
        maxRelayHops: activeGroup.maxRelayHops ?? 2,
        commander: activeGroup.commander ?? null,
      });
    });
  });

  document.querySelector<HTMLSelectElement>("#group-commander-select")?.addEventListener("change", async (ev) => {
    if (modal.kind !== "none" || !state.activeGroupId) return;
    const raw = (ev.currentTarget as HTMLSelectElement).value;
    const sep = raw.indexOf("::");
    if (sep <= 0) return;
    const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
    if (!activeGroup) return;
    await callCommand("update_group_workflow", {
      groupId: activeGroup.id,
      workflowMode: activeGroup.workflowMode ?? "commander",
      maxRelayHops: activeGroup.maxRelayHops ?? 2,
      commander: { providerId: raw.slice(0, sep) as ProviderId, uuid: raw.slice(sep + 2) },
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-relay-hops]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const hops = Number(btn.dataset.relayHops ?? "2");
      const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
      if (!activeGroup || !Number.isFinite(hops) || (activeGroup.maxRelayHops ?? 2) === hops) {
        return;
      }
      await callCommand("update_group_workflow", {
        groupId: activeGroup.id,
        workflowMode: activeGroup.workflowMode ?? "a2a_relay",
        maxRelayHops: hops,
        commander: activeGroup.commander ?? null,
      });
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-toggle-cross-ctx]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none" || !state.activeGroupId) return;
      const activeGroup = state.groupChats.find((g) => g.id === state.activeGroupId);
      if (!activeGroup) return;
      const current = activeGroup.crossMemberContext !== false;
      await callCommand("update_group_workflow", {
        groupId: activeGroup.id,
        workflowMode: activeGroup.workflowMode ?? "parallel",
        maxRelayHops: activeGroup.maxRelayHops ?? 2,
        commander: activeGroup.commander ?? null,
        crossMemberContext: !current,
      });
    });
  });

  document.querySelectorAll<HTMLElement>("[data-jump-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "none") return;
      const pid = btn.dataset.jumpProvider;
      const rawUuid = btn.dataset.jumpUuid;
      if (!pid || !rawUuid) return;
      const uuid = pid === "cue" ? parseCueRoleUuid(rawUuid).baseUuid : rawUuid;
      viewMode = "provider";
      const alreadyWarm = state.warmAccounts.some(
        (k) => k.providerId === pid && k.uuid === uuid
      );
      const ok = await callCommand(
        "switch_account",
        { providerId: pid, uuid },
        alreadyWarm ? null : { providerId: pid, uuid }
      );
      if (ok && isMobilePlatform(state.platform)) {
        const refreshed = snapshot?.accounts.find(
          (a) => a.providerId === pid && a.uuid === uuid
        );
        if (usesNativeDirectStage(refreshed)) {
          await setModal({ kind: "cue-auth", providerId: pid as ProviderId, uuid });
        }
      }
    });
  });

  document.querySelector('[data-group-target="all"]')?.addEventListener("click", () => {
    if (!state.activeGroupId) return;
    groupTargets[state.activeGroupId] = [];
    groupAutoChannels[state.activeGroupId] = [];
    rerenderPreservingScroll();
  });

  document.querySelectorAll<HTMLElement>("[data-group-target-auto]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const gid = state.activeGroupId;
      const catId = btn.dataset.groupTargetAuto;
      if (!gid || !catId) return;
      const currentAuto = [...(groupAutoChannels[gid] ?? [])];
      const idx = currentAuto.indexOf(catId);
      if (idx >= 0) {
        currentAuto.splice(idx, 1);
      } else {
        currentAuto.push(catId);
        // Same-channel mutual exclusion: enabling channel auto clears any @account in that channel
        groupTargets[gid] = (groupTargets[gid] ?? []).filter(
          (t) => resolveMemberCategory(state, t).id !== catId
        );
      }
      groupAutoChannels[gid] = currentAuto;
      rerenderPreservingScroll();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-group-target-cat]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const gid = state.activeGroupId;
      const catId = btn.dataset.groupTargetCat;
      if (!gid || !catId) return;
      const activeGroup = state.groupChats.find((g) => g.id === gid);
      if (!activeGroup) return;
      const catMembers = activeGroup.members.filter((m) => {
        const meta = resolveMemberMeta(state, m);
        return !meta.loggedOut && resolveMemberCategory(state, m).id === catId;
      });
      if (catMembers.length === 0) return;
      const current = [...(groupTargets[gid] ?? [])];
      const allSelected = catMembers.every((cm) =>
        current.some((cur) => sameAccountKey(cur, cm))
      );
      if (allSelected) {
        groupTargets[gid] = current.filter(
          (cur) => !catMembers.some((cm) => sameAccountKey(cur, cm))
        );
      } else {
        for (const cm of catMembers) {
          if (!current.some((cur) => sameAccountKey(cur, cm))) {
            current.push({ providerId: cm.providerId, uuid: cm.uuid });
          }
        }
        groupTargets[gid] = current;
        groupAutoChannels[gid] = (groupAutoChannels[gid] ?? []).filter((c) => c !== catId);
      }
      rerenderPreservingScroll();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-group-target-provider]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const gid = state.activeGroupId;
      const pid = btn.dataset.groupTargetProvider;
      const uuid = btn.dataset.groupTargetUuid;
      if (!gid || !pid || !uuid) return;
      const current = [...(groupTargets[gid] ?? [])];
      const idx = current.findIndex((k) => k.providerId === pid && k.uuid === uuid);
      if (idx >= 0) {
        current.splice(idx, 1);
      } else {
        current.push({ providerId: pid, uuid });
        const catId = resolveMemberCategory(state, { providerId: pid, uuid }).id;
        groupAutoChannels[gid] = (groupAutoChannels[gid] ?? []).filter((c) => c !== catId);
      }
      groupTargets[gid] = current;
      rerenderPreservingScroll();
    });
  });

  const appendComposerFiles = async (
    files: FileList | File[] | null,
    store: Record<string, DirectDraftAttachment[]>,
    key: string,
    onError: (msg: string) => void
  ) => {
    if (!files || files.length === 0) return;
    const maxSize = 50 * 1024 * 1024;
    const current = [...(store[key] ?? [])];
    for (const file of Array.from(files)) {
      if (current.length >= 6) {
        onError(t("单次最多附加 6 个文件"));
        break;
      }
      if (file.size > maxSize) {
        onError(
          isMobilePlatform(state.platform)
            ? t("文件「{0}」超过 {1} 限制", file.name, "50MB")
            : t("文件「{0}」超过 50MB，请点击「+」选择以本地路径附加", file.name)
        );
        continue;
      }
      const rawMime = (file.type || "").trim();
      const inferredImgMime = inferImageMimeFromName(file.name);
      const mime = rawMime || inferredImgMime || "application/octet-stream";
      const lowerMime = mime.toLowerCase();
      const isImg = lowerMime.startsWith("image/") || Boolean(inferredImgMime);
      const isMedia =
        isImg || lowerMime.startsWith("video/") || lowerMime.startsWith("audio/");
      try {
        if (!isMedia && file.size <= 60 * 1024) {
          const text = await file.text();
          if (!text.includes("\u0000")) {
            current.push({
              name: file.name,
              mimeType: mime,
              size: file.size,
              isBinary: false,
              textContent: text,
            });
            continue;
          }
        }
        const { dataUrl, base64 } = await readFileAsBase64(file);
        const fallbackExt = isImg ? "png" : "bin";
        current.push({
          name: file.name || `${isImg ? "image" : "file"}-${Date.now()}.${fallbackExt}`,
          mimeType: isImg && !lowerMime.startsWith("image/") ? inferredImgMime || "image/png" : mime,
          size: file.size,
          isBinary: true,
          dataBase64: base64,
          previewDataUrl: isImg && file.size <= 12 * 1024 * 1024 ? dataUrl : undefined,
        });
      } catch {
        onError(t("读取文件「{0}」失败", file.name));
      }
    }
    store[key] = current;
    rerenderPreservingScroll();
  };

  const appendGroupFiles = async (files: FileList | File[] | null) => {
    const gid = state.activeGroupId;
    if (!gid) return;
    await appendComposerFiles(files, groupAttachedFiles, gid, (msg) => {
      if (snapshot) snapshot.notice = msg;
    });
  };

  const pickDesktopComposerFiles = async (
    store: Record<string, DirectDraftAttachment[]>,
    key: string,
    fallbackInputSel: string,
    onError: (msg: string) => void
  ) => {
    if (isMobilePlatform(state.platform)) {
      document.querySelector<HTMLInputElement>(fallbackInputSel)?.click();
      return;
    }
    const current = [...(store[key] ?? [])];
    const remaining = 6 - current.length;
    if (remaining <= 0) {
      onError(t("单次最多附加 6 个文件"));
      rerenderPreservingScroll();
      return;
    }
    try {
      const picked = await invoke<PickedLocalAttachment[]>("pick_local_attachment_files", {
        maxCount: remaining,
      });
      if (!picked || picked.length === 0) return;
      for (const item of picked) {
        if (current.length >= 6) break;
        current.push({
          name: item.name,
          mimeType: item.mimeType,
          size: item.size,
          isBinary: item.isBinary,
          textContent: item.textContent,
          dataBase64: item.dataBase64,
          previewDataUrl: item.previewDataUrl,
          localPath: item.localPath,
        });
      }
      store[key] = current;
      rerenderPreservingScroll();
    } catch (err) {
      onError(String(err));
      rerenderPreservingScroll();
    }
  };

  document.querySelector("#group-attach-btn")?.addEventListener("click", () => {
    const gid = state.activeGroupId;
    if (!gid) return;
    void pickDesktopComposerFiles(groupAttachedFiles, gid, "#group-file-input", (msg) => {
      if (snapshot) snapshot.notice = msg;
    });
  });
  document.querySelector<HTMLInputElement>("#group-file-input")?.addEventListener("change", (ev) => {
    const input = ev.currentTarget as HTMLInputElement;
    const picked = Array.from(input.files ?? []);
    input.value = "";
    if (picked.length > 0) {
      void appendGroupFiles(picked);
    }
  });
  document.querySelectorAll<HTMLButtonElement>("[data-remove-group-attach-idx]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const gid = state.activeGroupId;
      if (!gid) return;
      const idx = Number(btn.dataset.removeGroupAttachIdx ?? "-1");
      const arr = groupAttachedFiles[gid] ?? [];
      if (idx >= 0 && idx < arr.length) {
        arr.splice(idx, 1);
        groupAttachedFiles[gid] = arr;
        rerenderPreservingScroll();
      }
    });
  });

  const submitGroupMessage = async () => {
    const gid = state.activeGroupId;
    if (!gid || groupSending) return;
    const raw = (groupDrafts[gid] ?? "").trim();
    const files = groupAttachedFiles[gid] ?? [];
    if (!raw && files.length === 0) return;
    const textFiles = files.filter((f) => !f.isBinary && f.textContent != null);
    const binFiles = files.filter((f) => f.isBinary && (f.dataBase64 != null || Boolean(f.localPath)));
    const attachBlock = textFiles
      .map((f) => {
        const ext = f.name.includes(".") ? f.name.split(".").pop()?.toLowerCase() ?? "text" : "text";
        return `${t("[附件: {0}]", f.name)}\n\`\`\`${ext}\n${(f.textContent ?? "").trimEnd()}\n\`\`\``;
      })
      .join("\n\n");
    const combinedContent = [raw, attachBlock].filter(Boolean).join("\n\n");
    const uploadAttachments: DirectUploadAttachment[] = binFiles.map((f) => ({
      name: f.name,
      mimeType: f.mimeType,
      dataBase64: f.dataBase64 ?? "",
      size: f.size,
      localPath: f.localPath,
    }));
    const group = state.groupChats.find((g) => g.id === gid);
    const chosen = (groupTargets[gid] ?? []).filter((t) =>
      group?.members.some((m) => sameAccountKey(m, t))
    );
    const membersForMention = (group?.members ?? []).map((m) => ({
      key: m,
      alias: resolveMemberMeta(state, m).alias,
      providerShort: memberProviderTag(m.providerId),
    }));
    const inline = extractComposerAtMentions(combinedContent, membersForMention);
    let chosenAutoChannels: string[] = [];
    if (!inline.isAll) {
      const explicitForConflict = inline.hasMention ? inline.targets : chosen;
      const conflictCats = new Set(
        explicitForConflict.map((t) => resolveMemberCategory(state, t).id)
      );
      chosenAutoChannels = (groupAutoChannels[gid] ?? []).filter(
        (catId) =>
          !conflictCats.has(catId) &&
          (group?.members ?? []).some((m) => {
            const meta = resolveMemberMeta(state, m);
            return !meta.loggedOut && resolveMemberCategory(state, m).id === catId;
          })
      );
      groupAutoChannels[gid] = chosenAutoChannels;
    }
    const replyToId = groupReplyToMsgId[gid] ?? null;
    groupSending = true;
    forceChatScrollBottomKeys.add(`group:${gid}`);
    groupDrafts[gid] = "";
    groupAttachedFiles[gid] = [];
    groupReplyToMsgId[gid] = null;
    render();
    restoreScrollPosition();
    let ok = false;
    try {
      ok = await callCommand("send_group_message", {
        groupId: gid,
        content: combinedContent,
        targetMembers: chosen.length > 0 ? chosen : null,
        autoChannels: chosenAutoChannels.length > 0 ? chosenAutoChannels : null,
        attachments: uploadAttachments.length > 0 ? uploadAttachments : undefined,
        replyToId,
      });
      if (ok) {
        forceChatScrollBottomKeys.add(`group:${gid}`);
      }
    } finally {
      groupSending = false;
      if (!ok) {
        if (!groupDrafts[gid] && raw) groupDrafts[gid] = raw;
        if ((groupAttachedFiles[gid] ?? []).length === 0 && files.length > 0) {
          groupAttachedFiles[gid] = files;
        }
        if (!groupReplyToMsgId[gid] && replyToId) {
          groupReplyToMsgId[gid] = replyToId;
        }
      }
      render();
      restoreScrollPosition();
    }
  };

  const bindSlashTemplateMenu = (
    inputEl: HTMLTextAreaElement | null,
    menuEl: HTMLElement | null,
    onDraftChange: (nextVal: string) => void
  ): { isOpen: () => boolean; handleKeyDown: (ev: KeyboardEvent) => boolean } => {
    const templates = state.promptTemplates ?? [];
    let activeStart = -1;
    let activeIdx = 0;
    let filtered: PromptTemplate[] = [];

    const hide = () => {
      activeStart = -1;
      activeIdx = 0;
      filtered = [];
      if (menuEl) {
        menuEl.hidden = true;
        menuEl.innerHTML = "";
      }
    };

    const applyCandidate = (idx: number) => {
      const picked = filtered[idx];
      if (!picked || !inputEl || activeStart < 0) return;
      const cursor = inputEl.selectionStart ?? inputEl.value.length;
      const val = inputEl.value;
      const nextVal = val.slice(0, activeStart) + picked.content + val.slice(cursor);
      inputEl.value = nextVal;
      onDraftChange(nextVal);
      const nextCursor = activeStart + picked.content.length;
      inputEl.setSelectionRange(nextCursor, nextCursor);
      hide();
    };

    const renderMenu = () => {
      if (!menuEl || filtered.length === 0) {
        hide();
        return;
      }
      if (activeIdx >= filtered.length) activeIdx = 0;
      if (activeIdx < 0) activeIdx = filtered.length - 1;
      menuEl.innerHTML =
        `<div class="group-mention-group-title">${tHtml("快捷指令模板（↑↓选择 · Enter插入）")}</div>` +
        filtered
          .map(
            (t, i) => `
          <button class="group-mention-item ${i === activeIdx ? "active" : ""}" data-slash-idx="${i}" type="button">
            <span class="group-mention-item-label">/${escapeHtml(t.shortcut)} · ${escapeHtml(t.title)}</span>
            <span class="group-mention-item-sub">${escapeHtml(t.content.slice(0, 48))}</span>
          </button>
        `
          )
          .join("");
      menuEl.hidden = false;
      menuEl.querySelectorAll<HTMLButtonElement>("[data-slash-idx]").forEach((btn) => {
        btn.addEventListener("mousedown", (ev) => {
          ev.preventDefault();
          const idx = Number(btn.dataset.slashIdx ?? "-1");
          if (idx >= 0) applyCandidate(idx);
        });
      });
      menuEl
        .querySelector<HTMLElement>(".group-mention-item.active")
        ?.scrollIntoView({ block: "nearest" });
    };

    const sync = () => {
      if (!inputEl || !menuEl || templates.length === 0) {
        hide();
        return;
      }
      const cursor = inputEl.selectionStart ?? inputEl.value.length;
      const before = inputEl.value.slice(0, cursor);
      const m = /(?:^|\s)\/([^\s]*)$/.exec(before);
      if (!m) {
        hide();
        return;
      }
      const queryLower = m[1].toLowerCase();
      const slashStart = m.index + (m[0].startsWith("/") ? 0 : 1);
      const matched = templates.filter(
        (t) =>
          !queryLower ||
          t.shortcut.toLowerCase().includes(queryLower) ||
          t.title.toLowerCase().includes(queryLower) ||
          t.content.toLowerCase().includes(queryLower)
      );
      if (matched.length === 0) {
        hide();
        return;
      }
      activeStart = slashStart;
      filtered = matched.slice(0, 12);
      activeIdx = 0;
      renderMenu();
    };

    inputEl?.addEventListener("input", sync);
    inputEl?.addEventListener("click", sync);
    inputEl?.addEventListener("blur", () => {
      window.setTimeout(hide, 120);
    });

    return {
      isOpen: () => Boolean(menuEl && !menuEl.hidden && filtered.length > 0),
      handleKeyDown: (ev: KeyboardEvent) => {
        if (!menuEl || menuEl.hidden || filtered.length === 0) return false;
        if (ev.key === "ArrowDown") {
          ev.preventDefault();
          activeIdx = (activeIdx + 1) % filtered.length;
          renderMenu();
          return true;
        }
        if (ev.key === "ArrowUp") {
          ev.preventDefault();
          activeIdx = (activeIdx - 1 + filtered.length) % filtered.length;
          renderMenu();
          return true;
        }
        if ((ev.key === "Enter" && !isImeComposingKeyEvent(ev)) || ev.key === "Tab") {
          ev.preventDefault();
          applyCandidate(activeIdx);
          return true;
        }
        if (ev.key === "Escape") {
          ev.preventDefault();
          ev.stopPropagation();
          hide();
          return true;
        }
        return false;
      },
    };
  };

  const groupInputEl = document.querySelector<HTMLTextAreaElement>("#group-chat-input");
  if (groupInputEl && state.activeGroupId) {
    const activeGid = state.activeGroupId;
    const activeGroup = state.groupChats.find((g) => g.id === activeGid);
    const mentionMenuEl = document.querySelector<HTMLElement>("#group-mention-menu");
    const targetHintEl = document.querySelector<HTMLElement>("#group-target-hint");

    type MentionCandidate = { label: string; sub: string; insert: string; groupLabel?: string };
    const composerMembers = (activeGroup?.members ?? []).map((m) => ({
      key: m,
      alias: resolveMemberMeta(state, m).alias,
      providerShort: memberProviderTag(m.providerId),
      categoryId: resolveMemberCategory(state, m).id,
    }));
    const activeWorkflowMode: GroupWorkflowMode = activeGroup?.workflowMode ?? "parallel";
    const activeRelayHops = activeGroup?.maxRelayHops ?? 2;
    const composerCategories = activeGroup
      ? groupByMemberCategory(
          state,
          activeGroup.members
            .filter((m) => !resolveMemberMeta(state, m).loggedOut)
            .map((m) => ({ key: m }))
        )
      : [];
    const mentionCandidates: MentionCandidate[] = activeGroup
      ? [
          {
            label: t("全体成员"),
            sub: t("向全部有效成员转发"),
            insert: getLanguage() === "en" ? "all" : "全体成员",
          },
          ...groupByMemberCategory(
            state,
            activeGroup.members.map((m) => ({ key: m }))
          ).flatMap((cat) =>
            cat.items.map(({ key: m }) => {
              const meta = resolveMemberMeta(state, m);
              const tag = memberProviderTag(m.providerId);
              const disambig = formatDisambiguatedMentionLabel(
                meta.alias,
                tag,
                m.uuid,
                composerMembers
              );
              const roleText = (activeGroup.memberRoles ?? []).find((r) =>
                sameAccountKey(r.member, m)
              )?.role;
              return {
                label: disambig,
                sub: meta.loggedOut
                  ? t("{0} · 未登录", cat.label)
                  : meta.pageError
                    ? t("{0} · 状态异常", cat.label)
                    : roleText
                      ? `${cat.label} · ${roleText}`
                      : cat.label,
                insert: disambig,
                groupLabel: cat.label,
              };
            })
          ),
        ]
      : [];

    let filteredMentions: MentionCandidate[] = [];
    let activeMentionStart = -1;
    let activeMentionIdx = 0;

    const findActiveAtQuery = (
      val: string,
      cursor: number
    ): { start: number; query: string } | null => {
      const before = val.slice(0, cursor);
      for (let i = before.length - 1; i >= 0; i -= 1) {
        const ch = before[i];
        if (/\s/.test(ch)) return null;
        if (ch === "@") {
          if (i > 0 && isAsciiWordChar(before[i - 1])) return null;
          return { start: i, query: before.slice(i + 1) };
        }
      }
      return null;
    };

    const syncInlineMentionAutoExclusion = () => {
      if (!activeGroup) return;
      const inline = extractComposerAtMentions(groupInputEl.value, composerMembers);
      if (!inline.hasMention) return;
      const prevAuto = groupAutoChannels[activeGid] ?? [];
      if (prevAuto.length === 0) return;

      let nextAuto = prevAuto;
      if (inline.isAll) {
        nextAuto = [];
      } else {
        const conflictCats = new Set(
          inline.targets.map((t) => resolveMemberCategory(state, t).id)
        );
        nextAuto = prevAuto.filter((catId) => !conflictCats.has(catId));
      }

      if (nextAuto.length !== prevAuto.length) {
        groupAutoChannels[activeGid] = nextAuto;
        const removed = prevAuto.filter((c) => !nextAuto.includes(c));
        for (const catId of removed) {
          document
            .querySelector(`[data-group-target-auto="${CSS.escape(catId)}"]`)
            ?.classList.remove("active");
          const catInfo = composerCategories.find((c) => c.id === catId);
          const allSelected = Boolean(
            catInfo &&
              catInfo.items.length > 0 &&
              catInfo.items.every((m) =>
                (groupTargets[activeGid] ?? []).some((t) => sameAccountKey(t, m.key))
              )
          );
          if (!allSelected) {
            document
              .querySelector(`[data-group-target-cat="${CSS.escape(catId)}"]`)
              ?.classList.remove("active");
          }
        }
        const validSelected = (groupTargets[activeGid] ?? []).filter((t) =>
          activeGroup.members.some((m) => sameAccountKey(m, t))
        );
        if (validSelected.length === 0 && nextAuto.length === 0) {
          document.querySelector('[data-group-target="all"]')?.classList.add("active");
        }
      }
    };

    const updateComposerHint = () => {
      if (!targetHintEl || !activeGroup) return;
      const validSelected = (groupTargets[activeGid] ?? []).filter((t) =>
        activeGroup.members.some((m) => sameAccountKey(m, t))
      );
      const validAutoLabels = (groupAutoChannels[activeGid] ?? [])
        .map((id) => {
          const cat = composerCategories.find((c) => c.id === id);
          return cat ? { id: cat.id, label: cat.label } : null;
        })
        .filter((x): x is { id: string; label: string } => Boolean(x));
      targetHintEl.textContent = formatComposerHintText(
        groupInputEl.value,
        validSelected,
        composerMembers,
        activeWorkflowMode,
        activeRelayHops,
        validAutoLabels
      );
    };

    const hideMentionMenu = () => {
      filteredMentions = [];
      activeMentionStart = -1;
      activeMentionIdx = 0;
      if (mentionMenuEl) {
        mentionMenuEl.hidden = true;
        mentionMenuEl.innerHTML = "";
      }
    };

    const applyMentionCandidate = (idx: number) => {
      const picked = filteredMentions[idx];
      if (!picked || activeMentionStart < 0) return;
      const cursor = groupInputEl.selectionStart ?? groupInputEl.value.length;
      const val = groupInputEl.value;
      const inserted = `@${picked.insert} `;
      const nextVal = val.slice(0, activeMentionStart) + inserted + val.slice(cursor);
      groupInputEl.value = nextVal;
      groupDrafts[activeGid] = nextVal;
      const nextCursor = activeMentionStart + inserted.length;
      groupInputEl.setSelectionRange(nextCursor, nextCursor);
      hideMentionMenu();
      syncInlineMentionAutoExclusion();
      updateComposerHint();
    };

    const renderMentionMenu = () => {
      if (!mentionMenuEl || filteredMentions.length === 0) {
        hideMentionMenu();
        return;
      }
      if (activeMentionIdx >= filteredMentions.length) activeMentionIdx = 0;
      if (activeMentionIdx < 0) activeMentionIdx = filteredMentions.length - 1;
      let prevGroup = "";
      mentionMenuEl.innerHTML = filteredMentions
        .map((c, i) => {
          let headerHtml = "";
          if (c.groupLabel && c.groupLabel !== prevGroup) {
            prevGroup = c.groupLabel;
            headerHtml = `<div class="group-mention-group-title">${escapeHtml(c.groupLabel)}</div>`;
          }
          return `
            ${headerHtml}
            <button
              class="group-mention-item ${i === activeMentionIdx ? "active" : ""}"
              data-mention-idx="${i}"
              type="button"
            >
              <span class="group-mention-item-label">@${escapeHtml(c.label)}</span>
              <span class="group-mention-item-sub">${escapeHtml(c.sub)}</span>
            </button>
          `;
        })
        .join("");
      mentionMenuEl.hidden = false;
      mentionMenuEl.querySelectorAll<HTMLButtonElement>("[data-mention-idx]").forEach((btn) => {
        btn.addEventListener("mousedown", (ev) => {
          ev.preventDefault();
          const idx = Number(btn.dataset.mentionIdx ?? "-1");
          if (idx >= 0) applyMentionCandidate(idx);
        });
      });
      mentionMenuEl
        .querySelector<HTMLElement>(".group-mention-item.active")
        ?.scrollIntoView({ block: "nearest" });
    };

    const syncMentionMenu = () => {
      if (!mentionMenuEl || mentionCandidates.length === 0) {
        hideMentionMenu();
        return;
      }
      const cursor = groupInputEl.selectionStart ?? groupInputEl.value.length;
      const activeAt = findActiveAtQuery(groupInputEl.value, cursor);
      if (!activeAt) {
        hideMentionMenu();
        return;
      }
      const q = activeAt.query.trim().toLowerCase();
      const matched = mentionCandidates.filter(
        (c) =>
          !q ||
          c.label.toLowerCase().includes(q) ||
          c.sub.toLowerCase().includes(q)
      );
      if (matched.length === 0) {
        hideMentionMenu();
        return;
      }
      activeMentionStart = activeAt.start;
      filteredMentions = matched;
      activeMentionIdx = 0;
      renderMentionMenu();
    };

    const groupSlashMenuCtrl = bindSlashTemplateMenu(
      groupInputEl,
      document.querySelector<HTMLElement>("#group-slash-menu"),
      (nextVal) => {
        groupDrafts[activeGid] = nextVal;
        autoResizeComposerTextarea(groupInputEl);
      }
    );

    autoResizeComposerTextarea(groupInputEl);
    groupInputEl.addEventListener("input", () => {
      groupDrafts[activeGid] = groupInputEl.value;
      autoResizeComposerTextarea(groupInputEl);
      syncInlineMentionAutoExclusion();
      updateComposerHint();
      syncMentionMenu();
    });
    groupInputEl.addEventListener("click", () => {
      syncMentionMenu();
    });
    groupInputEl.addEventListener("blur", () => {
      window.setTimeout(hideMentionMenu, 120);
    });
    groupInputEl.addEventListener("dragover", (ev) => {
      ev.preventDefault();
    });
    groupInputEl.addEventListener("drop", (ev) => {
      if (ev.dataTransfer?.files?.length) {
        ev.preventDefault();
        void appendGroupFiles(ev.dataTransfer.files);
      }
    });
    groupInputEl.addEventListener("paste", (ev) => {
      const pasted = extractClipboardFiles(ev.clipboardData);
      if (pasted.length > 0) {
        ev.preventDefault();
        void appendGroupFiles(pasted);
      }
    });
    groupInputEl.addEventListener("keydown", (ev) => {
      if (mentionMenuEl && !mentionMenuEl.hidden && filteredMentions.length > 0) {
        if (ev.key === "ArrowDown") {
          ev.preventDefault();
          activeMentionIdx = (activeMentionIdx + 1) % filteredMentions.length;
          renderMentionMenu();
          return;
        }
        if (ev.key === "ArrowUp") {
          ev.preventDefault();
          activeMentionIdx =
            (activeMentionIdx - 1 + filteredMentions.length) % filteredMentions.length;
          renderMentionMenu();
          return;
        }
        if ((ev.key === "Enter" && !isImeComposingKeyEvent(ev)) || ev.key === "Tab") {
          ev.preventDefault();
          applyMentionCandidate(activeMentionIdx);
          return;
        }
        if (ev.key === "Escape") {
          ev.preventDefault();
          ev.stopPropagation();
          hideMentionMenu();
          return;
        }
      }
      if (groupSlashMenuCtrl.handleKeyDown(ev)) {
        return;
      }
      if (ev.key === "Enter" && !isImeComposingKeyEvent(ev) && (!ev.shiftKey || ev.metaKey || ev.ctrlKey)) {
        ev.preventDefault();
        void submitGroupMessage();
      }
    });
  }

  groupInputEl?.addEventListener("blur", () => {
    if (pendingFullRenderAfterBlur) {
      pendingFullRenderAfterBlur = false;
      requestAnimationFrame(() => {
        if (!imeComposing && document.activeElement?.id !== "group-chat-input") {
          render();
        }
      });
    }
  });

  document.querySelector("#group-send-btn")?.addEventListener("click", () => {
    void submitGroupMessage();
  });

  document.querySelector("#theme-toggle-btn")?.addEventListener("click", () => {
    cycleThemeMode();
  });

  const openSettingsModal = async (initialTab: SettingsTab = "general") => {
    if (modal.kind !== "none") return;
    const bridgeCfg = state.settings.browserBridge;
    const openingModal: ModalMode = {
      kind: "settings",
      tab: initialTab,
      minimizeToTray: state.settings.minimizeToTray,
      globalShortcut: state.settings.globalShortcut,
      autoApprove: Boolean(state.settings.autoApprove),
      isolateSameProxyKeepAlive: Boolean(state.settings.isolateSameProxyKeepAlive),
      maxWarmDesktopViews: Math.max(2, Math.min(24, state.settings.maxWarmDesktopViews ?? 10)),
      idleReclaimMins: Math.max(0, Math.min(180, state.settings.idleReclaimMins ?? 30)),
      silentSyncIntervalMins: state.settings.silentSyncIntervalMins ?? 15,
      enableProtocolTransport: state.settings.enableProtocolTransport ?? true,
      uiZoomPercent: clampUiZoomPercent(state.settings.uiZoomPercent),
      downloadDirectory: state.settings.downloadDirectory ?? "",
      replyNotificationEnabled: state.settings.replyNotificationEnabled ?? true,
      replySoundEnabled: state.settings.replySoundEnabled ?? true,
      replySoundPreset: resolveReplySoundPreset(state.settings.replySoundPreset).id,
      replySoundVolume: Math.max(10, Math.min(100, state.settings.replySoundVolume ?? 85)),
      replySoundCustomName: state.settings.replySoundCustomName ?? null,
      replySoundCustomDataUrl: state.settings.replySoundCustomDataUrl ?? null,
      clearReplySoundCustom: false,
      notifyOnlyWhenBackground: Boolean(state.settings.notifyOnlyWhenBackground),
      bridgeEnabled: Boolean(bridgeCfg?.enabled),
      bridgePort: bridgeCfg?.port && bridgeCfg.port >= 1024 ? bridgeCfg.port : 17865,
      bridgeMaxSteps: bridgeCfg?.maxAgentSteps && bridgeCfg.maxAgentSteps >= 1 ? bridgeCfg.maxAgentSteps : 12,
      bridgeRequireApproval: bridgeCfg?.requireApprovalForSensitive ?? true,
      bridgeStatus: null,
      bridgeSaving: false,
      bridgeMessage: null,
      imStatuses: [],
      dispatchStatus: null,
      dispatchDraft: null,
      dispatchSaving: false,
      dispatchMessage: null,
      imEditing: null,
      imSaving: false,
      imMessage: null,
      imWechatQr: null,
      imWechatQrStatus: null,
      imWechatQrPolling: false,
    };
    await setModal(openingModal);
    if (!isMobilePlatform(state.platform)) {
      invoke<BrowserBridgeStatus>("get_browser_bridge_status")
        .then((st) => {
          if (modal === openingModal && modal.kind === "settings") {
            modal.bridgeStatus = st;
            render();
          }
        })
        .catch(() => {});
      invoke<ImChannelRuntimeStatus[]>("get_im_channel_statuses")
        .then((list) => {
          if (modal === openingModal && modal.kind === "settings") {
            modal.imStatuses = list;
            render();
          }
        })
        .catch(() => {});
      invoke<DispatchBridgeStatus>("get_dispatch_status")
        .then((st) => {
          if (modal === openingModal && modal.kind === "settings") {
            modal.dispatchStatus = st;
            render();
          }
        })
        .catch(() => {});
      startImStatusPolling(openingModal);
    }
  };

  document.querySelector("#settings-btn")?.addEventListener("click", () => {
    void openSettingsModal();
  });
  document.querySelectorAll<HTMLElement>("[data-open-im-settings]").forEach((btn) => {
    btn.addEventListener("click", () => {
      void openSettingsModal("integrations");
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-settings-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const nextTab = btn.dataset.settingsTab as SettingsTab | undefined;
      if (!nextTab || modal.tab === nextTab) return;
      modal.tab = nextTab;
      modalInnerScrollTops[".settings-tab-body"] = 0;
      render();
      const bodyEl = document.querySelector<HTMLElement>(".settings-tab-body");
      if (bodyEl) bodyEl.scrollTop = 0;
    });
  });

  document.querySelector<HTMLSelectElement>("#modal-language-select")?.addEventListener("change", (event) => {
    const value = (event.currentTarget as HTMLSelectElement).value;
    if (value !== "zh-CN" && value !== "en") return;
    setLanguage(value);
    void syncNativeLanguage();
    rerenderPreservingScroll();
    document.querySelector<HTMLSelectElement>("#modal-language-select")?.focus({ preventScroll: true });
  });

  document.querySelector("#modal-pick-download-directory")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "settings" || currentModal.saving || currentModal.pickingDownloadDirectory) return;
    currentModal.pickingDownloadDirectory = true;
    currentModal.error = undefined;
    rerenderPreservingScroll();
    try {
      const directory = await invoke<string | null>("pick_download_directory", {
        currentDirectory: currentModal.downloadDirectory || null,
      });
      if (directory) currentModal.downloadDirectory = directory;
    } catch (err) {
      currentModal.error = String(err);
    } finally {
      currentModal.pickingDownloadDirectory = false;
      if (modal === currentModal) rerenderPreservingScroll();
    }
  });
  document.querySelector("#modal-reset-download-directory")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || modal.saving || modal.pickingDownloadDirectory) return;
    modal.downloadDirectory = "";
    modal.error = undefined;
    rerenderPreservingScroll();
  });

  const syncZoomControlsDom = (zoomVal: number) => {
    const slider = document.querySelector<HTMLInputElement>("#modal-ui-zoom-slider");
    if (slider) slider.value = String(zoomVal);
    const pctEl = document.querySelector("#modal-ui-zoom-pct");
    if (pctEl) pctEl.textContent = `${zoomVal}%`;
    document.querySelectorAll<HTMLButtonElement>("[data-ui-zoom-preset]").forEach((btn) => {
      btn.classList.toggle("active", Number(btn.dataset.uiZoomPreset) === zoomVal);
    });
  };
  document.querySelector<HTMLInputElement>("#modal-ui-zoom-slider")?.addEventListener("input", (ev) => {
    if (modal.kind !== "settings") return;
    const val = clampUiZoomPercent(Number((ev.currentTarget as HTMLInputElement).value));
    modal.uiZoomPercent = val;
    syncZoomControlsDom(val);
    void applyFrontendUiZoom(val, false);
  });
  document.querySelectorAll<HTMLButtonElement>("[data-ui-zoom-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const val = clampUiZoomPercent(Number(btn.dataset.uiZoomPreset));
      modal.uiZoomPercent = val;
      syncZoomControlsDom(val);
      void applyFrontendUiZoom(val, false);
    });
  });
  document.querySelector("#modal-ui-zoom-reset-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || modal.saving) return;
    modal.uiZoomPercent = 100;
    syncZoomControlsDom(100);
    void applyFrontendUiZoom(100, false);
  });

  document.querySelector("#sync-btn")?.addEventListener("click", () => {
    void openSyncModal();
  });

  document.querySelector("#sync-account-picker-toggle")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.accountPickerExpanded = !modal.accountPickerExpanded;
    render();
  });

  document.querySelector("#sync-account-select-all")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.selectedAccountKeys = state.accounts.map((a) => `${a.providerId}:${a.uuid}`);
    modal.error = undefined;
    render();
  });

  document.querySelector("#sync-account-select-none")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.selectedAccountKeys = [];
    modal.error = undefined;
    render();
  });

  document.querySelectorAll<HTMLInputElement>(".sync-account-pick-cb").forEach((cb) => {
    cb.addEventListener("change", (ev) => {
      if (modal.kind !== "sync") return;
      const el = ev.currentTarget as HTMLInputElement;
      const key = (el.dataset.accountKey || "").trim();
      if (!key) return;
      const lower = key.toLowerCase();
      const next = modal.selectedAccountKeys.filter((k) => k.toLowerCase() !== lower);
      if (el.checked) {
        next.push(key);
      }
      modal.selectedAccountKeys = next;
      modal.error = undefined;
      const countEl = document.querySelector("#sync-account-picker-count");
      if (countEl) {
        const set = new Set(next.map((k) => k.toLowerCase()));
        const total = state.accounts.length;
        const selected = state.accounts.filter((a) =>
          set.has(`${a.providerId}:${a.uuid}`.toLowerCase())
        ).length;
        countEl.textContent =
          selected === total ? t("同步 / 导出账号：全部 {0} 个", total) : t("同步 / 导出账号：已选 {0} / {1} 个", selected, total);
      }
    });
  });

  document.querySelector<HTMLInputElement>("#sync-include-proxy-toggle")?.addEventListener("change", (ev) => {
    const cur = modal;
    if (cur.kind !== "sync") return;
    const checked = Boolean((ev.currentTarget as HTMLInputElement).checked);
    cur.includeProxy = checked;
    cur.webdavAutoIncludeProxy = checked;
    try {
      localStorage.setItem(SYNC_INCLUDE_PROXY_KEY, checked ? "1" : "0");
    } catch {
    }
    const autoProxyEl = document.querySelector<HTMLInputElement>("#sync-webdav-auto-proxy");
    if (autoProxyEl) autoProxyEl.checked = checked;
    cur.error = undefined;
    cur.copyHint = undefined;
    if (state.settings.webdav?.provider === "self_hosted" && state.settings.webdav?.authToken) {
      void invoke<ManagerSnapshot>("update_cloud_sync_config", {
        config: buildCloudRequestConfig(cur),
        syncPassphrase: cur.webdavSyncPassDraft,
        autoSyncEnabled: cur.selfHostedRealtimeEnabled,
        autoPullOnStartup: true,
        autoPushOnAuth: true,
        autoPullOnResume: true,
        autoPushIntervalMins: cur.webdavAutoIntervalMins,
        autoIncludeProxy: checked,
      })
        .then((nextSnap) => {
          snapshot = nextSnap;
          syncViewModeFromSnapshot(snapshot);
        })
        .catch(() => {});
    }
  });

  document.querySelector<HTMLInputElement>("#sync-relay-toggle")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.relayEnabled = Boolean((ev.currentTarget as HTMLInputElement).checked);
    modal.error = undefined;
    modal.copyHint = undefined;
    render();
  });

  document.querySelector<HTMLInputElement>("#sync-relay-url")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    const val = (ev.currentTarget as HTMLInputElement).value;
    modal.relayUrlDraft = val;
    try {
      const trimmed = val.trim();
      if (trimmed) {
        localStorage.setItem("maam_sync_relay_url", trimmed);
      } else {
        localStorage.removeItem("maam_sync_relay_url");
      }
    } catch {
    }
    modal.error = undefined;
  });

  document.querySelector("#sync-tab-lan")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.tab = "lan";
    modal.error = undefined;
    modal.copyHint = undefined;
    modal.webdavHint = undefined;
    render();
  });

  document.querySelector("#sync-tab-webdav")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.tab = "webdav";
    modal.error = undefined;
    modal.copyHint = undefined;
    modal.webdavHint = undefined;
    render();
  });

  document.querySelector("#sync-tab-file")?.addEventListener("click", () => {
    if (modal.kind !== "sync") return;
    modal.tab = "file";
    modal.error = undefined;
    modal.copyHint = undefined;
    modal.webdavHint = undefined;
    render();
  });

  const buildCloudRequestConfig = (cur: Extract<typeof modal, { kind: "sync" }>) => ({
    provider: cur.cloudProvider,
    url: cur.webdavUrlDraft.trim(),
    username: cur.webdavUserDraft.trim(),
    password: cur.webdavPassDraft,
    filename: cur.webdavFilenameDraft.trim() || null,
    authHeaderName: cur.cloudAuthHeaderDraft.trim(),
    authToken: cur.cloudAuthTokenDraft.trim(),
    gistId: cur.cloudGistIdDraft.trim(),
    slotId: cur.cloudSlotIdDraft.trim() || "default",
    syncRealtimeEnabled: cur.selfHostedRealtimeEnabled,
  });

  const syncCloudModalDrafts = (
    cur: Extract<typeof modal, { kind: "sync" }>,
    snap: ManagerSnapshot
  ) => {
    const w = snap.settings.webdav;
    if (!w) return;
    cur.cloudProvider = normalizeCloudProviderUi(w.provider);
    cur.cloudDraftsByProvider = {};
    cur.webdavUrlDraft = w.url ?? "";
    cur.webdavUserDraft = w.username ?? "";
    cur.webdavPassDraft = w.password ?? "";
    cur.webdavFilenameDraft = w.filename || "maam-sync.maam";
    cur.cloudAuthHeaderDraft = w.authHeaderName ?? "";
    cur.cloudAuthTokenDraft = w.authToken ?? "";
    cur.cloudGistIdDraft = w.gistId ?? "";
    cur.cloudSlotIdDraft = w.slotId || "default";
    cur.webdavSyncPassDraft = w.syncPassphrase ?? "";
    cur.webdavAutoEnabled = Boolean(w.autoSyncEnabled);
    cur.webdavAutoPullStartup = w.autoPullOnStartup ?? true;
    cur.cloudAutoPushOnAuth = w.autoPushOnAuth ?? true;
    cur.cloudAutoPullOnResume = w.autoPullOnResume ?? true;
    cur.webdavAutoIntervalMins = w.autoPushIntervalMins ?? 15;
    const savedProxy = loadSavedIncludeProxy(Boolean(w.autoIncludeProxy));
    cur.webdavAutoIncludeProxy = savedProxy;
    cur.includeProxy = savedProxy;
    cur.selfHostedRealtimeEnabled = w.syncRealtimeEnabled ?? true;
  };

  document.querySelectorAll<HTMLButtonElement>("[data-cloud-provider]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "sync") return;
      const next = (btn.dataset.cloudProvider || "webdav") as CloudSyncProvider;
      if (next === modal.cloudProvider) return;
      modal.cloudDraftsByProvider ??= {};
      modal.cloudDraftsByProvider[modal.cloudProvider] = {
        url: modal.webdavUrlDraft,
        username: modal.webdavUserDraft,
        password: modal.webdavPassDraft,
        filename: modal.webdavFilenameDraft,
        authHeaderName: modal.cloudAuthHeaderDraft,
        authToken: modal.cloudAuthTokenDraft,
        gistId: modal.cloudGistIdDraft,
        slotId: modal.cloudSlotIdDraft,
      };
      const savedProvider = state.settings.webdav?.provider ?? "webdav";
      const restored =
        modal.cloudDraftsByProvider[next] ??
        (next === savedProvider && state.settings.webdav
          ? {
              url: state.settings.webdav.url ?? "",
              username: state.settings.webdav.username ?? "",
              password: state.settings.webdav.password ?? "",
              filename: state.settings.webdav.filename || "maam-sync.maam",
              authHeaderName: state.settings.webdav.authHeaderName ?? "",
              authToken: state.settings.webdav.authToken ?? "",
              gistId: state.settings.webdav.gistId ?? "",
              slotId: state.settings.webdav.slotId || "default",
            }
          : {
              url: "",
              username: "",
              password: "",
              filename: "maam-sync.maam",
              authHeaderName: "",
              authToken: "",
              gistId: "",
              slotId: "default",
            });
      modal.cloudProvider = next;
      modal.webdavUrlDraft = restored.url;
      modal.webdavUserDraft = restored.username;
      modal.webdavPassDraft = restored.password;
      modal.webdavFilenameDraft = restored.filename;
      modal.cloudAuthHeaderDraft = restored.authHeaderName;
      modal.cloudAuthTokenDraft = restored.authToken;
      modal.cloudGistIdDraft = restored.gistId;
      modal.cloudSlotIdDraft = restored.slotId;
      modal.cloudConfigQr = null;
      modal.webdavHint = undefined;
      modal.error = undefined;
      render();
    });
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-url")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavUrlDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
    modal.webdavHint = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-user")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavUserDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-filename")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavFilenameDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-header")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudAuthHeaderDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-token")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudAuthTokenDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-gist-id")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudGistIdDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-slot")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudSlotIdDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-sync-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavSyncPassDraft = (ev.currentTarget as HTMLInputElement).value;
    const mirror = document.querySelector<HTMLInputElement>("#sync-sh-e2ee-pass");
    if (mirror && mirror.value !== modal.webdavSyncPassDraft) {
      mirror.value = modal.webdavSyncPassDraft;
    }
    modal.error = undefined;
  });

  document.querySelectorAll<HTMLButtonElement>("[data-sh-auth-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "sync") return;
      const mode = btn.dataset.shAuthMode === "register" ? "register" : "login";
      if (modal.selfHostedAuthMode === mode) return;
      modal.selfHostedAuthMode = mode;
      modal.error = undefined;
      render();
    });
  });

  document.querySelector<HTMLInputElement>("#sync-sh-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.selfHostedPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-sh-invite")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.selfHostedInviteDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-sh-e2ee-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavSyncPassDraft = (ev.currentTarget as HTMLInputElement).value;
    const mirror = document.querySelector<HTMLInputElement>("#sync-webdav-sync-pass");
    if (mirror && mirror.value !== modal.webdavSyncPassDraft) {
      mirror.value = modal.webdavSyncPassDraft;
    }
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-sh-realtime")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.selfHostedRealtimeEnabled = (ev.currentTarget as HTMLInputElement).checked;
  });

  document.querySelector("#sync-sh-submit-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.selfHostedAuthBusy) return;
    cur.selfHostedAuthBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("self_hosted_sync_auth", {
        url: cur.webdavUrlDraft.trim(),
        username: cur.webdavUserDraft.trim(),
        password: cur.selfHostedPassDraft,
        inviteCode:
          cur.selfHostedAuthMode === "register" && cur.selfHostedInviteDraft.trim()
            ? cur.selfHostedInviteDraft.trim()
            : null,
        syncPassphrase: cur.webdavSyncPassDraft,
        isRegister: cur.selfHostedAuthMode === "register",
        syncRealtimeEnabled: cur.selfHostedRealtimeEnabled,
      });
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        syncCloudModalDrafts(cur, snapshot);
        cur.selfHostedPassDraft = "";
        cur.selfHostedInviteDraft = "";
        cur.webdavHint =
          cur.selfHostedAuthMode === "register"
            ? t("自建同步账号注册并连接成功")
            : t("自建同步账号登录成功");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.selfHostedAuthBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-sh-pull-events-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.selfHostedPullEventsBusy) return;
    cur.selfHostedPullEventsBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("self_hosted_sync_pull_events_now");
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.webdavHint = snapshot.settings.webdav?.lastSyncStatus || t("实时消息同步完成");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.selfHostedPullEventsBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-sh-devices-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.selfHostedDevicesBusy) return;
    if (cur.selfHostedDevicesOpen && cur.selfHostedDevices) {
      cur.selfHostedDevicesOpen = false;
      render();
      return;
    }
    cur.selfHostedDevicesBusy = true;
    cur.error = undefined;
    render();
    try {
      const devices = await invoke<SelfHostedDeviceInfo[]>("self_hosted_sync_list_devices");
      if (modal === cur) {
        cur.selfHostedDevices = devices;
        cur.selfHostedDevicesOpen = true;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.selfHostedDevicesBusy = false;
        render();
      }
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-revoke-device]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      const devId = btn.dataset.revokeDevice || "";
      if (cur.kind !== "sync" || !devId || cur.selfHostedRevokingId) return;
      cur.selfHostedRevokingId = devId;
      cur.error = undefined;
      render();
      try {
        const nextDevices = await invoke<SelfHostedDeviceInfo[]>(
          "self_hosted_sync_revoke_device",
          { deviceId: devId }
        );
        snapshot = await invoke<ManagerSnapshot>("get_manager_state");
        syncViewModeFromSnapshot(snapshot);
        if (modal === cur) {
          cur.selfHostedDevices = nextDevices;
          if (nextDevices.length === 0) {
            cur.selfHostedDevicesOpen = false;
            syncCloudModalDrafts(cur, snapshot);
          }
          cur.webdavHint = t("已踢出指定设备");
        }
      } catch (err) {
        if (modal === cur) cur.error = String(err);
      } finally {
        if (modal === cur) {
          cur.selfHostedRevokingId = null;
          render();
        }
      }
    });
  });

  document.querySelector("#sync-sh-logout-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.selfHostedLogoutBusy) return;
    cur.selfHostedLogoutBusy = true;
    cur.error = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("self_hosted_sync_logout");
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        syncCloudModalDrafts(cur, snapshot);
        cur.selfHostedDevices = null;
        cur.selfHostedDevicesOpen = false;
        cur.webdavHint = t("已退出自建同步账号");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.selfHostedLogoutBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-webdav-test-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.webdavTestBusy) return;
    cur.webdavTestBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      const res = await invoke<CloudSyncTestResult>("test_cloud_sync", {
        config: buildCloudRequestConfig(cur),
      });
      if (modal === cur) {
        if (res.resolvedGistId && !cur.cloudGistIdDraft.trim()) {
          cur.cloudGistIdDraft = res.resolvedGistId;
        }
        cur.webdavHint = res.message;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.webdavTestBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-webdav-push-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.webdavPushBusy || cur.webdavPullBusy) return;
    if ((snapshot?.accounts.length ?? 0) > 0 && cur.selectedAccountKeys.length === 0) {
      cur.error = t("请至少选择一个要同步的账号");
      render();
      return;
    }
    cur.webdavPushBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    cur.importSummary = null;
    render();
    try {
      const res = await invoke<CloudSyncPushResult>("push_cloud_sync", {
        config: buildCloudRequestConfig(cur),
        passphrase: cur.webdavSyncPassDraft,
        includeProxy: cur.includeProxy,
        accountKeys: cur.selectedAccountKeys,
      });
      if (modal === cur) {
        const kb = Math.max(1, Math.round(res.sizeBytes / 1024));
        const gistNote =
          res.resolvedGistId && !cur.cloudGistIdDraft.trim()
            ? t("（已自动创建私有 Gist：{0}）", res.resolvedGistId)
            : "";
        if (res.resolvedGistId) {
          cur.cloudGistIdDraft = res.resolvedGistId;
        }
        cur.webdavHint =
          t("已加密上传 {0} 个账号（含 {1} 个登录态，约 {2} KB）", res.accountCount, res.cookieAccountCount, kb) +
          gistNote;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.webdavPushBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-webdav-pull-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.webdavPullBusy || cur.webdavPushBusy) return;
    cur.webdavPullBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    cur.importSummary = null;
    render();
    try {
      const res = await invoke<ImportSyncBundleResponse>("pull_cloud_sync", {
        config: buildCloudRequestConfig(cur),
        passphrase: cur.webdavSyncPassDraft,
        includeProxy: cur.includeProxy,
      });
      snapshot = res.snapshot;
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.importSummary = res.summary;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.webdavPullBusy = false;
        render();
      }
    }
  });

  document.querySelector<HTMLInputElement>("#sync-webdav-auto-enabled")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavAutoEnabled = (ev.currentTarget as HTMLInputElement).checked;
  });
  document.querySelector<HTMLInputElement>("#sync-webdav-auto-pull")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavAutoPullStartup = (ev.currentTarget as HTMLInputElement).checked;
  });
  document.querySelector<HTMLInputElement>("#sync-cloud-auto-push-auth")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudAutoPushOnAuth = (ev.currentTarget as HTMLInputElement).checked;
  });
  document.querySelector<HTMLInputElement>("#sync-cloud-auto-pull-resume")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudAutoPullOnResume = (ev.currentTarget as HTMLInputElement).checked;
  });
  document.querySelector<HTMLInputElement>("#sync-webdav-auto-proxy")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    const checked = (ev.currentTarget as HTMLInputElement).checked;
    modal.webdavAutoIncludeProxy = checked;
    modal.includeProxy = checked;
    try {
      localStorage.setItem(SYNC_INCLUDE_PROXY_KEY, checked ? "1" : "0");
    } catch {
    }
    const topEl = document.querySelector<HTMLInputElement>("#sync-include-proxy-toggle");
    if (topEl) topEl.checked = checked;
  });
  document.querySelector<HTMLSelectElement>("#sync-webdav-auto-interval")?.addEventListener("change", (ev) => {
    if (modal.kind !== "sync") return;
    modal.webdavAutoIntervalMins = Number((ev.currentTarget as HTMLSelectElement).value) || 15;
  });
  document.querySelector("#sync-webdav-auto-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.webdavAutoSaving) return;
    cur.webdavAutoSaving = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      const isSelfHosted = cur.cloudProvider === "self_hosted";
      snapshot = await invoke<ManagerSnapshot>("update_cloud_sync_config", {
        config: buildCloudRequestConfig(cur),
        syncPassphrase: cur.webdavSyncPassDraft,
        autoSyncEnabled: isSelfHosted ? cur.selfHostedRealtimeEnabled : cur.webdavAutoEnabled,
        autoPullOnStartup: isSelfHosted ? true : cur.webdavAutoPullStartup,
        autoPushOnAuth: isSelfHosted ? true : cur.cloudAutoPushOnAuth,
        autoPullOnResume: isSelfHosted ? true : cur.cloudAutoPullOnResume,
        autoPushIntervalMins: cur.webdavAutoIntervalMins,
        autoIncludeProxy: isSelfHosted ? cur.includeProxy : cur.webdavAutoIncludeProxy,
      });
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.webdavHint = t("同步设置已保存");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.webdavAutoSaving = false;
        render();
      }
    }
  });

  document.querySelector("#sync-cloud-cfg-gen-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.cloudConfigQrBusy) return;
    cur.cloudConfigQrBusy = true;
    cur.error = undefined;
    render();
    try {
      const qr = await invoke<CloudSyncConfigQrResult>("export_cloud_sync_config_qr", {
        config: buildCloudRequestConfig(cur),
        syncPassphrase: cur.webdavSyncPassDraft,
        autoSyncEnabled: cur.webdavAutoEnabled,
        autoPullOnStartup: cur.webdavAutoPullStartup,
        autoPushOnAuth: cur.cloudAutoPushOnAuth,
        autoPullOnResume: cur.cloudAutoPullOnResume,
        autoPushIntervalMins: cur.webdavAutoIntervalMins,
        autoIncludeProxy: cur.webdavAutoIncludeProxy,
      });
      if (modal === cur) {
        cur.cloudConfigQr = qr;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.cloudConfigQrBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-cloud-cfg-copy-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || !cur.cloudConfigQr) return;
    try {
      await navigator.clipboard.writeText(cur.cloudConfigQr.configUri);
      cur.webdavHint = t("已复制配置串");
    } catch {
      cur.webdavHint = t("复制失败，请手动复制配置串");
    }
    render();
  });

  document.querySelector<HTMLInputElement>("#sync-cloud-cfg-input")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.cloudConfigImportDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  const applyCloudConfigUri = async (
    cur: Extract<typeof modal, { kind: "sync" }>,
    rawUri: string
  ) => {
    const uri = rawUri.trim();
    if (!uri) {
      cur.error = t("请先粘贴 maam-cloud-cfg:// 配置串");
      render();
      return;
    }
    cur.cloudConfigImportBusy = true;
    cur.error = undefined;
    cur.webdavHint = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("import_cloud_sync_config_uri", {
        configUri: uri,
        pullNow: true,
      });
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.tab = "webdav";
        cur.cloudConfigImportDraft = "";
        syncCloudModalDrafts(cur, snapshot);
        cur.webdavHint = t("已导入云端同步配置并完成首轮同步");
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.cloudConfigImportBusy = false;
        render();
      }
    }
  };

  document.querySelector("#sync-cloud-cfg-import-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.cloudConfigImportBusy) return;
    await applyCloudConfigUri(cur, cur.cloudConfigImportDraft);
  });

  document.querySelector("#sync-cloud-cfg-scan-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.cloudConfigImportBusy) return;
    cur.cloudConfigImportBusy = true;
    cur.error = undefined;
    render();
    try {
      const scanned = await invoke<ScanQrResult>("scan_sync_qr_code");
      if (modal !== cur || scanned.cancelled) return;
      const raw = (scanned.content || "").trim();
      if (!raw) {
        cur.error = t("未识别到有效的同步二维码内容");
        return;
      }
      await applyCloudConfigUri(cur, raw);
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.cloudConfigImportBusy = false;
        render();
      }
    }
  });

  document.querySelector<HTMLInputElement>("#sync-lan-share-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.lanSharePassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-lan-pull-addr")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    const val = (ev.currentTarget as HTMLInputElement).value;
    modal.lanPullAddrDraft = val;
    const hashIdx = val.indexOf("#");
    if (val.trim().startsWith("maam-sync://") && hashIdx > 0) {
      const addrPart = val.slice(0, hashIdx).trim();
      const frag = val.slice(hashIdx + 1).trim();
      if (frag) {
        try {
          modal.lanPullAddrDraft = addrPart;
          modal.lanPullPassDraft = decodeURIComponent(frag);
          (ev.currentTarget as HTMLInputElement).value = modal.lanPullAddrDraft;
          const passEl = document.querySelector<HTMLInputElement>("#sync-lan-pull-pass");
          if (passEl) passEl.value = modal.lanPullPassDraft;
        } catch {
        }
      }
    }
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-lan-pull-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.lanPullPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-file-export-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.fileExportPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-file-import-pass")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.fileImportPassDraft = (ev.currentTarget as HTMLInputElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLTextAreaElement>("#sync-file-import-json")?.addEventListener("input", (ev) => {
    if (modal.kind !== "sync") return;
    modal.fileImportJsonDraft = (ev.currentTarget as HTMLTextAreaElement).value;
    modal.error = undefined;
  });

  document.querySelector<HTMLInputElement>("#sync-file-picker")?.addEventListener("change", async (ev) => {
    const cur = modal;
    if (cur.kind !== "sync") return;
    const inputEl = ev.currentTarget as HTMLInputElement;
    const file = inputEl.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      if (modal !== cur) return;
      cur.fileImportFileName = file.name;
      cur.fileImportJsonDraft = text;
      cur.error = undefined;
      render();
    } catch (err) {
      if (modal !== cur) return;
      cur.error = t("读取备份文件失败: {0}", String(err));
      render();
    }
  });

  document.querySelector("#sync-lan-start-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.lanShareBusy) return;
    if ((snapshot?.accounts.length ?? 0) > 0 && cur.selectedAccountKeys.length === 0) {
      cur.error = t("请至少选择一个要同步的账号");
      render();
      return;
    }
    cur.lanShareBusy = true;
    cur.error = undefined;
    cur.copyHint = undefined;
    render();
    try {
      const info = cur.relayEnabled
        ? await invoke<LanSyncShareInfo>("start_relay_sync_share", {
            relayUrl: cur.relayUrlDraft.trim() || null,
            includeProxy: cur.includeProxy,
            accountKeys: cur.selectedAccountKeys,
          })
        : await invoke<LanSyncShareInfo>("start_lan_sync_share", {
            passphrase: cur.lanSharePassDraft.trim() || null,
            includeProxy: cur.includeProxy,
            accountKeys: cur.selectedAccountKeys,
          });
      if (modal === cur) {
        cur.lanShareInfo = info;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.lanShareBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-lan-stop-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync") return;
    await invoke("stop_lan_sync_share").catch(() => {});
    if (modal === cur) {
      cur.lanShareInfo = null;
      cur.copyHint = undefined;
      render();
    }
  });

  document.querySelector("#sync-lan-copy-uri-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || !cur.lanShareInfo) return;
    try {
      await navigator.clipboard.writeText(cur.lanShareInfo.syncUri);
      cur.copyHint = t("已复制同步串（可在另一台设备地址栏直接粘贴）");
    } catch {
      cur.copyHint = t("复制失败，请手动抄录地址与口令");
    }
    render();
  });

  document.querySelector("#sync-lan-scan-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.lanScanBusy || cur.lanPullBusy) return;
    cur.lanScanBusy = true;
    cur.error = undefined;
    cur.copyHint = undefined;
    cur.importSummary = null;
    render();
    try {
      const scanned = await invoke<ScanQrResult>("scan_sync_qr_code");
      if (modal !== cur || scanned.cancelled) return;
      const raw = (scanned.content || "").trim();
      if (!raw) {
        cur.error = t("未识别到有效的同步二维码内容");
        return;
      }
      if (raw.startsWith("maam-cloud-cfg://")) {
        await applyCloudConfigUri(cur, raw);
        return;
      }
      let parsedAddr = raw;
      let parsedPass = cur.lanPullPassDraft.trim();
      const hashIdx = raw.indexOf("#");
      if (hashIdx > 0) {
        parsedAddr = raw.slice(0, hashIdx).trim();
        const frag = raw.slice(hashIdx + 1).trim();
        if (frag) {
          try {
            parsedPass = decodeURIComponent(frag);
          } catch {
            parsedPass = frag;
          }
        }
      }
      cur.lanPullAddrDraft = parsedAddr;
      if (parsedPass) {
        cur.lanPullPassDraft = parsedPass;
      }
      if (!parsedPass) {
        cur.copyHint = t("已识别同步地址，请补充输入口令后点击「拉取并合并」");
        return;
      }
      cur.lanPullBusy = true;
      render();
      const res = await invoke<ImportSyncBundleResponse>("pull_lan_sync_share", {
        address: parsedAddr,
        passphrase: parsedPass,
        includeProxy: cur.includeProxy,
      });
      snapshot = res.snapshot;
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.importSummary = res.summary;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.lanScanBusy = false;
        cur.lanPullBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-lan-pull-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.lanPullBusy) return;
    if (cur.lanPullAddrDraft.trim().startsWith("maam-cloud-cfg://")) {
      await applyCloudConfigUri(cur, cur.lanPullAddrDraft.trim());
      return;
    }
    cur.lanPullBusy = true;
    cur.error = undefined;
    cur.importSummary = null;
    render();
    try {
      const res = await invoke<ImportSyncBundleResponse>("pull_lan_sync_share", {
        address: cur.lanPullAddrDraft.trim(),
        passphrase: cur.lanPullPassDraft.trim(),
        includeProxy: cur.includeProxy,
      });
      snapshot = res.snapshot;
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.importSummary = res.summary;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.lanPullBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-file-export-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.fileExportBusy) return;
    if ((snapshot?.accounts.length ?? 0) > 0 && cur.selectedAccountKeys.length === 0) {
      cur.error = t("请至少选择一个要同步的账号");
      render();
      return;
    }
    cur.fileExportBusy = true;
    cur.error = undefined;
    cur.copyHint = undefined;
    render();
    try {
      const res = await invoke<ExportSyncBundleResponse>("export_sync_bundle", {
        passphrase: cur.fileExportPassDraft,
        includeProxy: cur.includeProxy,
        accountKeys: cur.selectedAccountKeys,
      });
      if (modal === cur) {
        cur.fileExportResult = res;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.fileExportBusy = false;
        render();
      }
    }
  });

  document.querySelector("#sync-file-reveal-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "sync" || modal.fileExportResult?.downloadId == null) return;
    await invoke("reveal_downloaded_file", {
      downloadId: modal.fileExportResult.downloadId,
    }).catch(() => {});
  });

  document.querySelector("#sync-file-download-btn")?.addEventListener("click", () => {
    if (modal.kind !== "sync" || !modal.fileExportResult) return;
    const res = modal.fileExportResult;
    const blob = new Blob([res.bundleJson], { type: "application/json;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = res.filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  });

  document.querySelector("#sync-file-copy-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || !cur.fileExportResult) return;
    try {
      await navigator.clipboard.writeText(cur.fileExportResult.bundleJson);
      cur.copyHint = t("已复制密文备份内容");
    } catch {
      cur.copyHint = t("复制失败，请点击保存 .maam 文件");
    }
    render();
  });

  document.querySelector("#sync-file-import-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "sync" || cur.fileImportBusy) return;
    cur.fileImportBusy = true;
    cur.error = undefined;
    cur.importSummary = null;
    render();
    try {
      const res = await invoke<ImportSyncBundleResponse>("import_sync_bundle", {
        bundleJson: cur.fileImportJsonDraft,
        passphrase: cur.fileImportPassDraft,
        includeProxy: cur.includeProxy,
      });
      snapshot = res.snapshot;
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.importSummary = res.summary;
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.fileImportBusy = false;
        render();
      }
    }
  });

  const defaultProxyPoolSourceTab = (pool?: ProxyPool): "sub" | "manual" => {
    if (!pool) return "sub";
    const hasSub =
      (pool.subscriptionNodes?.length ?? 0) > 0 || Boolean(pool.subscriptionUrl?.trim());
    if (hasSub || pool.proxies.length === 0) return "sub";
    return "manual";
  };

  const openProxyPoolModal = async (opts?: { createNew?: boolean; poolId?: string }) => {
    const pools = state.proxyPools ?? [];
    const createOnly = Boolean(opts?.createNew);
    const targetPool: ProxyPool | undefined = createOnly
      ? undefined
      : opts?.poolId
        ? pools.find((p) => p.id === opts.poolId) ?? pools[0]
        : pools[0];
    const selectedAccounts = targetPool
      ? state.accounts
          .filter((a) => a.proxyPoolId === targetPool.id)
          .map((a) => ({ providerId: a.providerId, uuid: a.uuid }))
      : [];
    const relayCfg = state.settings.relayProxy;
    await setModal({
      kind: "proxy-pool",
      poolId: targetPool ? targetPool.id : null,
      createOnly,
      nameDraft: targetPool
        ? targetPool.name
        : pools.length === 0
          ? t("默认代理池")
          : t("代理池 {0}", pools.length + 1),
      proxiesDraft: targetPool ? targetPool.proxies.join("\n") : "",
      timezoneDraft: targetPool?.timezone ?? "",
      bypassTunDraft: targetPool?.bypassTun ?? true,
      dynamicRotatingDraft: Boolean(targetPool?.dynamicRotating),
      selectedAccounts,
      sourceTab: defaultProxyPoolSourceTab(targetPool),
      subUrlDraft: targetPool?.subscriptionUrl ?? "",
      subFilterDraft: targetPool?.nodeFilter ?? "",
      subNodes: (targetPool?.subscriptionNodes ?? []).map((n) => ({ ...n })),
      relayEnabledDraft: Boolean(relayCfg?.enabled),
      relayPoolIdDraft: relayCfg?.poolId ?? "",
      relayNodeIdDraft: relayCfg?.nodeId ?? "",
      relayManualUrlDraft: relayCfg?.manualUrl ?? "",
      relayBypassTunDraft: relayCfg?.bypassTun ?? true,
      relayEnableIpv6Draft: Boolean(relayCfg?.enableIpv6),
    });
  };

  document.querySelector("#proxy-pool-btn")?.addEventListener("click", () => {
    void openProxyPoolModal();
  });
  document.querySelector("#settings-open-proxy-pool-btn")?.addEventListener("click", () => {
    void openProxyPoolModal();
  });

  if (modal.kind === "proxy-pool") {
    document.querySelector<HTMLInputElement>("#relay-enabled-checkbox")?.addEventListener("change", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayEnabledDraft = (ev.currentTarget as HTMLInputElement).checked;
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
      render();
    });
    document.querySelector<HTMLSelectElement>("#relay-pool-select")?.addEventListener("change", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayPoolIdDraft = (ev.currentTarget as HTMLSelectElement).value;
      modal.relayNodeIdDraft = "";
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
      render();
    });
    document.querySelector<HTMLSelectElement>("#relay-node-select")?.addEventListener("change", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayNodeIdDraft = (ev.currentTarget as HTMLSelectElement).value;
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
    });
    document.querySelector<HTMLInputElement>("#relay-manual-url-input")?.addEventListener("input", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayManualUrlDraft = (ev.currentTarget as HTMLInputElement).value;
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
    });
    document.querySelector<HTMLInputElement>("#relay-bypass-tun-checkbox")?.addEventListener("change", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayBypassTunDraft = (ev.currentTarget as HTMLInputElement).checked;
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
    });
    document.querySelector<HTMLInputElement>("#relay-enable-ipv6-checkbox")?.addEventListener("change", (ev) => {
      if (modal.kind !== "proxy-pool" || modal.relaySaving) return;
      modal.relayEnableIpv6Draft = (ev.currentTarget as HTMLInputElement).checked;
      modal.relayError = undefined;
      modal.relaySavedMsg = undefined;
    });
    document.querySelector("#relay-save-btn")?.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "proxy-pool" || cur.relaySaving) return;
      cur.relaySaving = true;
      cur.relayError = undefined;
      cur.relaySavedMsg = undefined;
      render();
      try {
        const nextState = await invoke<ManagerSnapshot>("update_relay_proxy_settings", {
          enabled: cur.relayEnabledDraft,
          poolId: cur.relayPoolIdDraft.trim() || null,
          nodeId: cur.relayPoolIdDraft.trim() ? (cur.relayNodeIdDraft.trim() || null) : null,
          manualUrl: cur.relayPoolIdDraft.trim() ? null : (cur.relayManualUrlDraft.trim() || null),
          bypassTun: cur.relayBypassTunDraft,
          enableIpv6: cur.relayEnableIpv6Draft,
        });
        snapshot = nextState;
        if (modal === cur) {
          cur.relaySavedMsg = t("全局前置线路已保存");
        }
      } catch (err) {
        if (modal === cur) {
          cur.relayError = String(err);
        }
      } finally {
        cur.relaySaving = false;
        if (modal === cur) {
          render();
        }
      }
    });

    document.querySelectorAll<HTMLButtonElement>("[data-select-pool]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (modal.kind !== "proxy-pool" || modal.saving || modal.subFetching) return;
        const pid = btn.dataset.selectPool;
        const found = (state.proxyPools ?? []).find((p) => p.id === pid);
        if (!found) return;
        modal = {
          kind: "proxy-pool",
          poolId: found.id,
          nameDraft: found.name,
          proxiesDraft: found.proxies.join("\n"),
          timezoneDraft: found.timezone ?? "",
          bypassTunDraft: found.bypassTun ?? true,
          dynamicRotatingDraft: Boolean(found.dynamicRotating),
          selectedAccounts: state.accounts
            .filter((a) => a.proxyPoolId === found.id)
            .map((a) => ({ providerId: a.providerId, uuid: a.uuid })),
          sourceTab: defaultProxyPoolSourceTab(found),
          subUrlDraft: found.subscriptionUrl ?? "",
          subFilterDraft: found.nodeFilter ?? "",
          subNodes: (found.subscriptionNodes ?? []).map((n) => ({ ...n })),
          relayEnabledDraft: modal.relayEnabledDraft,
          relayPoolIdDraft: modal.relayPoolIdDraft,
          relayNodeIdDraft: modal.relayNodeIdDraft,
          relayManualUrlDraft: modal.relayManualUrlDraft,
          relayBypassTunDraft: modal.relayBypassTunDraft,
          relayEnableIpv6Draft: modal.relayEnableIpv6Draft,
          relaySavedMsg: modal.relaySavedMsg,
        };
        render();
      });
    });

    document.querySelector("#pool-new-tab-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool" || modal.saving || modal.subFetching) return;
      modal = {
        kind: "proxy-pool",
        poolId: null,
        createOnly: false,
        nameDraft: t("代理池 {0}", (state.proxyPools ?? []).length + 1),
        proxiesDraft: "",
        timezoneDraft: "",
        bypassTunDraft: true,
        dynamicRotatingDraft: false,
        selectedAccounts: [],
        sourceTab: defaultProxyPoolSourceTab(),
        subUrlDraft: "",
        subFilterDraft: "",
        subNodes: [],
        relayEnabledDraft: modal.relayEnabledDraft,
        relayPoolIdDraft: modal.relayPoolIdDraft,
        relayNodeIdDraft: modal.relayNodeIdDraft,
        relayManualUrlDraft: modal.relayManualUrlDraft,
        relayBypassTunDraft: modal.relayBypassTunDraft,
        relayEnableIpv6Draft: modal.relayEnableIpv6Draft,
        relaySavedMsg: modal.relaySavedMsg,
      };
      render();
    });

    document.querySelectorAll<HTMLButtonElement>("[data-pool-source-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (modal.kind !== "proxy-pool" || modal.saving || modal.testing || modal.subFetching) {
          return;
        }
        const tab = btn.dataset.poolSourceTab === "manual" ? "manual" : "sub";
        if (modal.sourceTab === tab) return;
        modal.sourceTab = tab;
        modal.error = undefined;
        render();
      });
    });

    document.querySelector<HTMLInputElement>("#pool-sub-url-input")?.addEventListener("input", (ev) => {
      if (modal.kind === "proxy-pool") {
        modal.subUrlDraft = (ev.currentTarget as HTMLInputElement).value;
        modal.subError = undefined;
        modal.error = undefined;
      }
    });
    document.querySelector<HTMLInputElement>("#pool-sub-filter-input")?.addEventListener("input", (ev) => {
      if (modal.kind !== "proxy-pool") return;
      modal.subFilterDraft = (ev.currentTarget as HTMLInputElement).value;
      render();
    });
    document.querySelector("#pool-sub-fetch-btn")?.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "proxy-pool" || cur.subFetching || cur.saving || cur.testing) return;
      const source = cur.subUrlDraft.trim();
      if (!source) {
        cur.subError = t("请先输入订阅链接或分享节点内容");
        render();
        return;
      }
      cur.subFetching = true;
      cur.subError = undefined;
      cur.error = undefined;
      render();
      try {
        let timerId: ReturnType<typeof setTimeout> | undefined;
        const fetched = await Promise.race([
          invoke<SubscriptionNode[]>("fetch_subscription_nodes", { source }),
          new Promise<never>((_, reject) => {
            timerId = setTimeout(
              () => reject(new Error(t("拉取订阅超时（30秒），请检查网络或订阅链接"))),
              30000
            );
          }),
        ]).finally(() => {
          if (timerId !== undefined) clearTimeout(timerId);
        });
        const terms = cur.subFilterDraft
          .split(/[|,，\s]+/)
          .map((s) => s.trim().toLowerCase())
          .filter(Boolean);
        const mapped = fetched.map((n, idx) => ({
          ...n,
          enabled:
            terms.length > 0
              ? terms.some((t) => n.name.toLowerCase().includes(t))
              : idx < 40,
        }));
        if (modal === cur) {
          cur.subNodes = mapped;
          cur.subTestMap = undefined;
        }
      } catch (err) {
        if (modal === cur) cur.subError = String(err);
      } finally {
        if (modal === cur) {
          cur.subFetching = false;
          render();
        }
      }
    });
    document.querySelector("#pool-sub-select-matched-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      const terms = modal.subFilterDraft
        .split(/[|,，\s]+/)
        .map((s) => s.trim().toLowerCase())
        .filter(Boolean);
      modal.subNodes = modal.subNodes.map((n) => ({
        ...n,
        enabled:
          terms.length === 0 || terms.some((t) => n.name.toLowerCase().includes(t)),
      }));
      render();
    });
    document.querySelector("#pool-sub-select-all-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.subNodes = modal.subNodes.map((n) => ({ ...n, enabled: true }));
      render();
    });
    document.querySelector("#pool-sub-clear-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.subNodes = modal.subNodes.map((n) => ({ ...n, enabled: false }));
      render();
    });
    document.querySelector("#pool-sub-keep-ok-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      const map = modal.subTestMap ?? {};
      modal.subNodes = modal.subNodes.map((n) => ({
        ...n,
        enabled: Boolean(map[n.id]?.ok),
      }));
      render();
    });
    document.querySelector("#pool-sub-sort-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      const map = modal.subTestMap ?? {};
      const rank = (n: SubscriptionNode) => {
        const r = map[n.id];
        if (!r) return Number.MAX_SAFE_INTEGER;
        if (!r.ok) return Number.MAX_SAFE_INTEGER - 1;
        return r.latencyMs;
      };
      modal.subNodes = [...modal.subNodes].sort((a, b) => rank(a) - rank(b));
      render();
    });
    document.querySelectorAll<HTMLInputElement>("[data-sub-node-id]").forEach((cb) => {
      cb.addEventListener("change", () => {
        if (modal.kind !== "proxy-pool") return;
        const nid = cb.dataset.subNodeId;
        const node = modal.subNodes.find((n) => n.id === nid);
        if (node) {
          node.enabled = cb.checked;
        }
        render();
      });
    });

    document.querySelector<HTMLInputElement>("#pool-name-input")?.addEventListener("input", (e) => {
      if (modal.kind === "proxy-pool") {
        modal.nameDraft = (e.currentTarget as HTMLInputElement).value;
      }
    });
    document.querySelector<HTMLTextAreaElement>("#pool-proxies-input")?.addEventListener("input", (e) => {
      if (modal.kind === "proxy-pool") {
        modal.proxiesDraft = (e.currentTarget as HTMLTextAreaElement).value;
        modal.testResults = undefined;
        const cntEl = document.querySelector("#pool-manual-count");
        if (cntEl) {
          const cnt = modal.proxiesDraft
            .split(/\r?\n/)
            .map((s) => s.trim())
            .filter((s) => s && !s.startsWith("#")).length;
          cntEl.textContent = `(${cnt})`;
        }
      }
    });
    document.querySelector<HTMLInputElement>("#pool-timezone-input")?.addEventListener("input", (e) => {
      if (modal.kind === "proxy-pool") {
        modal.timezoneDraft = (e.currentTarget as HTMLInputElement).value;
      }
    });
    document
      .querySelector<HTMLInputElement>("#pool-bypass-tun-checkbox")
      ?.addEventListener("change", (e) => {
        if (modal.kind === "proxy-pool") {
          modal.bypassTunDraft = (e.currentTarget as HTMLInputElement).checked;
        }
      });
    document
      .querySelector<HTMLInputElement>("#pool-enable-ipv6-checkbox")
      ?.addEventListener("change", (e) => {
        if (modal.kind === "proxy-pool") {
          modal.relayEnableIpv6Draft = (e.currentTarget as HTMLInputElement).checked;
        }
      });
    document
      .querySelector<HTMLInputElement>("#pool-dynamic-rotating-checkbox")
      ?.addEventListener("change", (e) => {
        if (modal.kind === "proxy-pool") {
          modal.dynamicRotatingDraft = (e.currentTarget as HTMLInputElement).checked;
        }
      });
    document.querySelectorAll<HTMLButtonElement>("[data-pool-timezone-preset]").forEach((btn) => {
      btn.addEventListener("click", () => {
        if (modal.kind !== "proxy-pool") return;
        modal.timezoneDraft = btn.dataset.poolTimezonePreset ?? "";
        render();
      });
    });

    document.querySelector("#pool-select-all-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.selectedAccounts = state.accounts.map((a) => ({
        providerId: a.providerId,
        uuid: a.uuid,
      }));
      render();
    });
    document.querySelector("#pool-select-unassigned-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.selectedAccounts = state.accounts
        .filter((a) => !a.proxyPoolId && !a.proxyUrl)
        .map((a) => ({ providerId: a.providerId, uuid: a.uuid }));
      render();
    });
    document.querySelector("#pool-clear-select-btn")?.addEventListener("click", () => {
      if (modal.kind !== "proxy-pool") return;
      modal.selectedAccounts = [];
      render();
    });

    document.querySelectorAll<HTMLInputElement>("[data-pool-account-uuid]").forEach((cb) => {
      cb.addEventListener("change", () => {
        if (modal.kind !== "proxy-pool") return;
        const uuid = cb.dataset.poolAccountUuid ?? "";
        const pid = (cb.dataset.poolAccountProvider as ProviderId) || provider.id;
        const key: AccountKey = { providerId: pid, uuid };
        if (cb.checked) {
          if (!modal.selectedAccounts.some((k) => k.providerId === key.providerId && k.uuid === key.uuid)) {
            modal.selectedAccounts = [...modal.selectedAccounts, key];
          }
        } else {
          modal.selectedAccounts = modal.selectedAccounts.filter(
            (k) => !(k.providerId === key.providerId && k.uuid === key.uuid)
          );
        }
        render();
      });
    });

    document.querySelector("#pool-test-btn")?.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "proxy-pool" || cur.testing || cur.subFetching) return;
      const targetTab = cur.sourceTab;
      if (targetTab === "sub") {
        if (!cur.subNodes.some((n) => n.enabled)) {
          cur.subError = t("请先勾选至少 1 个订阅节点");
          render();
          return;
        }
      } else {
        const lines = cur.proxiesDraft
          .split(/\r?\n/)
          .map((s) => s.trim())
          .filter((s) => s && !s.startsWith("#"));
        if (lines.length === 0) {
          cur.error = t("请先输入至少一条代理地址");
          render();
          return;
        }
      }
      const targetProviderId = resolveProxyPoolTestProviderId(
        cur.selectedAccounts,
        provider.id,
        targetTab === "sub",
        state.providers
      );
      cur.testing = true;
      cur.error = undefined;
      if (targetTab === "sub") {
        cur.subError = undefined;
      }
      render();
      try {
        if (targetTab === "sub") {
          const res = await invoke<ProxyPoolNodeTestResult[]>("test_proxy_pool", {
            providerId: targetProviderId,
            rawProxies: [],
            subscriptionNodes: cur.subNodes,
            bypassTun: cur.bypassTunDraft,
            enableIpv6: cur.relayEnableIpv6Draft,
          });
          if (modal === cur) {
            const nextMap: Record<string, ProxyPoolSubLatency> = {};
            for (const r of res) {
              if (r.nodeId) {
                nextMap[r.nodeId] = {
                  ok: r.ok,
                  latencyMs: r.latencyMs,
                  message: r.message,
                };
              }
            }
            cur.subTestMap = nextMap;
          }
        } else {
          const lines = cur.proxiesDraft.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
          const res = await invoke<ProxyPoolNodeTestResult[]>("test_proxy_pool", {
            providerId: targetProviderId,
            rawProxies: lines,
            subscriptionNodes: null,
            bypassTun: cur.bypassTunDraft,
            enableIpv6: cur.relayEnableIpv6Draft,
          });
          if (modal === cur) {
            cur.testResults = res;
          }
        }
      } catch (err) {
        if (modal === cur) {
          if (targetTab === "sub") {
            cur.subError = String(err);
          } else {
            cur.error = String(err);
          }
        }
      } finally {
        if (modal === cur) {
          cur.testing = false;
          render();
          if (cur.error) {
            document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
          }
        }
      }
    });

    document.querySelector("#pool-delete-btn")?.addEventListener("click", async () => {
      if (modal.kind !== "proxy-pool" || !modal.poolId || modal.saving) return;
      modal.saving = true;
      render();
      const ok = await callCommand("delete_proxy_pool", { poolId: modal.poolId });
      if (ok) {
        await setModal({ kind: "none" });
      } else if (modal.kind === "proxy-pool") {
        modal.saving = false;
        render();
      }
    });
  }

  const handleSmartSwitchProvider = async (targetPid: ProviderId) => {
    if (modal.kind !== "none" || state.conflicts.length > 0) return;
    const candidates = state.accounts.filter((a) => a.providerId === targetPid);
    if (candidates.length === 0) return;
    const ranked = [...candidates]
      .filter((a) => scoreAccountAvailability(a, findAccountPageError(state, a)).available)
      .sort((a, b) => compareAccountAvailability(a, b, state));
    const best = ranked[0];
    if (!best) {
      if (snapshot) {
        snapshot = { ...snapshot, notice: t("暂无可用在线账号，请先登录或等待同步") };
        rerenderPreservingScroll();
      }
      return;
    }
    if (isSameKey(state.activeAccount, best)) {
      if (snapshot) {
        snapshot = {
          ...snapshot,
          notice: t("当前账号已是可用余量最多的账号"),
        };
        rerenderPreservingScroll();
      }
      return;
    }
    const alreadyWarm = state.warmAccounts.some(
      (k) => k.providerId === best.providerId && k.uuid === best.uuid
    );
    await callCommand(
      "switch_account",
      { providerId: best.providerId, uuid: best.uuid },
      alreadyWarm ? null : { providerId: best.providerId, uuid: best.uuid }
    );
  };

  document.querySelector("#smart-switch-btn")?.addEventListener("click", async () => {
    await handleSmartSwitchProvider(provider.id);
  });

  document.querySelectorAll<HTMLElement>("[data-smart-switch-provider]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const targetPid = (btn.dataset.smartSwitchProvider as ProviderId) || provider.id;
      await handleSmartSwitchProvider(targetPid);
    });
  });

  document.querySelector("#sort-quota-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "none" || state.conflicts.length > 0) return;
    const candidates = state.accounts.filter((a) => a.providerId === provider.id);
    if (candidates.length <= 1) return;
    const sorted = [...candidates].sort((a, b) => compareAccountAvailability(a, b, state));
    const orderedUuids = sorted.map((a) => a.uuid);
    const changed = orderedUuids.some((u, idx) => u !== candidates[idx].uuid);
    if (!changed) {
      if (snapshot) {
        snapshot = {
          ...snapshot,
          notice: t("当前已是按可用余量降序排列"),
        };
        rerenderPreservingScroll();
      }
      return;
    }
    await callCommand("reorder_accounts", {
      providerId: provider.id,
      orderedUuids,
    });
  });

  const openOfficial = async () => {
    await callCommand("open_official_site", { providerId: provider.id });
  };
  document.querySelector("#open-site-btn")?.addEventListener("click", openOfficial);
  document.querySelector("#stage-open-site-btn")?.addEventListener("click", openOfficial);

  document.querySelector("#sync-all-btn")?.addEventListener("click", async () => {
    const btn = document.querySelector("#sync-all-btn");
    btn?.classList.add("spinning");
    try {
      await callCommand("trigger_quota_sync");
    } finally {
      setTimeout(() => btn?.classList.remove("spinning"), 650);
    }
  });

  const openAddModal = async () => {
    await setModal({ kind: "add", providerId: provider.id, draft: "", proxyDraft: "", proxyViaRelayDraft: false, proxyPoolIdDraft: "", proxyPoolNodeIdDraft: "", timezoneDraft: "", cookieDraft: "" });
  };
  document.querySelector("#add-account-btn")?.addEventListener("click", openAddModal);
  document.querySelector("#stage-add-btn")?.addEventListener("click", openAddModal);

  const cueAuthModal = modal.kind === "cue-auth" ? modal : null;
  const activeDirectTarget = (() => {
    if (cueAuthModal) {
      const pid = cueAuthModal.providerId ?? "cue";
      if (pid === "api" || pid === "cli") {
        const ext = (state.externalAgents ?? []).find((e) => e.id === cueAuthModal.uuid);
        return ext
          ? {
              providerId: pid as ProviderId,
              uuid: ext.id,
              displayName: ext.name,
              isExternal: true,
              externalAgent: ext,
            }
          : null;
      }
      const acc = state.accounts.find((a) => a.providerId === pid && a.uuid === cueAuthModal.uuid);
      return acc
        ? {
            providerId: acc.providerId,
            uuid: acc.uuid,
            displayName: acc.alias,
            isExternal: false,
            account: acc,
          }
        : null;
    }
    if (!state.activeAccount) return null;
    if (state.activeAccount.providerId === "api" || state.activeAccount.providerId === "cli") {
      const ext = (state.externalAgents ?? []).find((e) => e.id === state.activeAccount?.uuid);
      return ext
        ? {
            providerId: state.activeAccount.providerId,
            uuid: ext.id,
            displayName: ext.name,
            isExternal: true,
            externalAgent: ext,
          }
        : null;
    }
    const candidate = state.accounts.find(
      (a) =>
        a.providerId === state.activeAccount?.providerId &&
        a.uuid === state.activeAccount?.uuid
    );
    if (!candidate) return null;
    if (candidate.providerId === "cue" || candidate.providerId === "xiaodou" || usesNativeDirectStage(candidate)) {
      return {
        providerId: candidate.providerId,
        uuid: candidate.uuid,
        displayName: candidate.alias,
        isExternal: false,
        account: candidate,
      };
    }
    return null;
  })();

  if (activeDirectTarget) {
    const activeCueUuid = activeDirectTarget.uuid;
    const activeDirectPid = activeDirectTarget.providerId;
    const activeDraftKey = `${activeDirectPid}:${activeCueUuid}`;
    const runCueStageAction = async (fn: () => Promise<void>) => {
      if (cueStageBusy) return;
      cueStageBusy = true;
      cueStageError = "";
      rerenderPreservingScroll();
      try {
        await fn();
      } catch (err) {
        cueStageError = String(err);
      } finally {
        cueStageBusy = false;
        rerenderPreservingScroll();
      }
    };

    document.querySelector("#direct-search-toggle-btn")?.addEventListener("click", () => {
      directSearchOpen = !directSearchOpen;
      if (!directSearchOpen) {
        directSearchQuery = "";
      }
      rerenderPreservingScroll();
      if (directSearchOpen) {
        document.querySelector<HTMLInputElement>("#direct-search-input")?.focus();
      }
    });
    document.querySelector<HTMLInputElement>("#direct-search-input")?.addEventListener("input", (ev) => {
      directSearchQuery = (ev.currentTarget as HTMLInputElement).value;
      rerenderPreservingScroll();
    });
    document.querySelector("#direct-search-clear-btn")?.addEventListener("click", () => {
      directSearchOpen = false;
      directSearchQuery = "";
      rerenderPreservingScroll();
    });
    document.querySelector("#direct-export-md-btn")?.addEventListener("click", () => {
      const chat = (state.cueDirectChats ?? []).find(
        (c) => (c.providerId ?? "cue") === activeDirectPid && c.accountUuid === activeCueUuid
      );
      if (!chat || chat.messages.length === 0) return;
      void exportConversationMarkdown(
        t("{0}-对话记录.md", activeDirectTarget.displayName),
        t("{0} 单聊记录", activeDirectTarget.displayName),
        chat.messages,
        `direct:${activeDirectPid}:${activeCueUuid}:${chat.activeTopicId ?? ""}`,
        (err) => {
          cueStageError = err;
          rerenderPreservingScroll();
        }
      );
    });
    document.querySelectorAll<HTMLButtonElement>("[data-copy-direct-msg-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const mid = btn.dataset.copyDirectMsgId;
        const chat = (state.cueDirectChats ?? []).find(
          (c) => (c.providerId ?? "cue") === activeDirectPid && c.accountUuid === activeCueUuid
        );
        const msg = chat?.messages.find((m) => m.id === mid);
        if (msg?.content) {
          void copyTextWithFlash(msg.content, btn);
        }
      });
    });
    document.querySelectorAll<HTMLButtonElement>("[data-save-note-direct-id]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const mid = btn.dataset.saveNoteDirectId;
        const chat = (state.cueDirectChats ?? []).find(
          (c) => (c.providerId ?? "cue") === activeDirectPid && c.accountUuid === activeCueUuid
        );
        const msg = chat?.messages.find((m) => m.id === mid);
        if (!msg?.content?.trim()) return;
        const firstLine = msg.content
          .trim()
          .split(/\r?\n/)[0]
          .replace(/^#+\s*/, "")
          .slice(0, 36);
        try {
          snapshot = await invoke<ManagerSnapshot>("upsert_note", {
            id: null,
            title: firstLine || activeDirectTarget.displayName,
            content: msg.content.trim(),
            tags: [activeDirectPid],
            pinned: false,
            sourceLabel: activeDirectTarget.displayName,
          });
          snapshot.notice = t("已收藏到笔记本");
          rerenderPreservingScroll();
        } catch (err) {
          cueStageError = String(err);
          rerenderPreservingScroll();
        }
      });
    });
    document.querySelectorAll<HTMLButtonElement>("[data-resend-direct-msg-id]").forEach((btn) => {
      btn.addEventListener("click", async () => {
        if (cueDirectSending) return;
        const mid = btn.dataset.resendDirectMsgId;
        const chat = (state.cueDirectChats ?? []).find(
          (c) => (c.providerId ?? "cue") === activeDirectPid && c.accountUuid === activeCueUuid
        );
        const msg = chat?.messages.find((m) => m.id === mid);
        if (!msg) return;
        const directScrollKey = `direct:${activeDirectPid}:${activeCueUuid}`;
        cueDirectSending = true;
        cueStageError = "";
        forceChatScrollBottomKeys.add(directScrollKey);
        rerenderPreservingScroll();
        try {
          const uploadAttachments = await rebuildAttachmentsFromMessageMedia(msg.media);
          if (!msg.content.trim() && uploadAttachments.length === 0) return;
          snapshot = await invoke<ManagerSnapshot>("send_direct_message", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
            content: msg.content,
            attachments: uploadAttachments.length > 0 ? uploadAttachments : undefined,
          });
          forceChatScrollBottomKeys.add(directScrollKey);
        } catch (err) {
          cueStageError = String(err);
        } finally {
          cueDirectSending = false;
          rerenderPreservingScroll();
        }
      });
    });
    document.querySelector("#ext-direct-edit-btn")?.addEventListener("click", async () => {
      if (activeDirectTarget.externalAgent) {
        await openExternalAgentsModal(activeDirectTarget.externalAgent);
      }
    });

    const appendDirectFiles = async (files: FileList | File[] | null) => {
      await appendComposerFiles(files, directAttachedFiles, activeDraftKey, (msg) => {
        cueStageError = msg;
      });
    };
    document.querySelector("#direct-attach-btn")?.addEventListener("click", () => {
      void pickDesktopComposerFiles(directAttachedFiles, activeDraftKey, "#direct-file-input", (msg) => {
        cueStageError = msg;
      });
    });
    document.querySelector<HTMLInputElement>("#direct-file-input")?.addEventListener("change", (ev) => {
      const input = ev.currentTarget as HTMLInputElement;
      const picked = Array.from(input.files ?? []);
      input.value = "";
      if (picked.length > 0) {
        void appendDirectFiles(picked);
      }
    });
    document.querySelectorAll<HTMLButtonElement>("[data-remove-attach-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const idx = Number(btn.dataset.removeAttachIdx ?? "-1");
        const arr = directAttachedFiles[activeDraftKey] ?? [];
        if (idx >= 0 && idx < arr.length) {
          arr.splice(idx, 1);
          directAttachedFiles[activeDraftKey] = arr;
          rerenderPreservingScroll();
        }
      });
    });

    document.querySelector("#cue-browser-login-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("start_cue_browser_login", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#cue-open-ext-btn")?.addEventListener("click", async () => {
      try {
        await invoke<void>("open_external_url", {
          url: "https://cue.im/login",
        });
      } catch (err) {
        cueStageError = String(err);
        rerenderPreservingScroll();
      }
    });

    const cueTokenInput = document.querySelector<HTMLTextAreaElement>("#cue-token-input");
    cueTokenInput?.addEventListener("input", () => {
      cueTokenDraft = cueTokenInput.value;
      cueStageError = "";
    });

    document.querySelector("#cue-import-token-btn")?.addEventListener("click", () => {
      const raw = cueTokenDraft.trim();
      if (!raw) {
        cueStageError = t("请先粘贴 Cue Token、回调链接或 Cookie");
        rerenderPreservingScroll();
        return;
      }
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("import_cue_token_or_cookies", {
          uuid: activeCueUuid,
          rawInput: raw,
        });
        cueTokenDraft = "";
        cueShowTokenPaste = false;
      });
    });

    document.querySelector("#cue-toggle-paste-btn")?.addEventListener("click", () => {
      cueShowTokenPaste = !cueShowTokenPaste;
      cueStageError = "";
      rerenderPreservingScroll();
    });

    document.querySelector("#cue-refresh-status-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        if (activeDirectPid === "cue") {
          snapshot = await invoke<ManagerSnapshot>("refresh_cue_account_status", {
            uuid: activeCueUuid,
          });
        } else {
          snapshot = await invoke<ManagerSnapshot>("reload_account", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
          });
        }
      });
    });

    const switchBackToWebView = async () => {
      if (modal.kind === "cue-auth") {
        await setModal({ kind: "none" });
      }
      await runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("set_account_lightweight_chat", {
          providerId: activeDirectPid,
          uuid: activeCueUuid,
          enabled: false,
        });
      });
    };

    document.querySelector("#direct-switch-webview-btn")?.addEventListener("click", () => {
      void switchBackToWebView();
    });
    document.querySelectorAll<HTMLButtonElement>(".direct-switch-webview-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        void switchBackToWebView();
      });
    });

    const cancelDirectMsg = (msgId: string) => {
      if (!msgId) return;
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("cancel_direct_message", {
          providerId: activeDirectPid,
          uuid: activeCueUuid,
          msgId,
        });
      });
    };
    document.querySelector("#cue-direct-stop-btn")?.addEventListener("click", (ev) => {
      const msgId = (ev.currentTarget as HTMLButtonElement).dataset.stopMsgId ?? "";
      cancelDirectMsg(msgId);
    });
    document.querySelectorAll<HTMLButtonElement>("[data-direct-cancel-msg-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        cancelDirectMsg(btn.dataset.directCancelMsgId ?? "");
      });
    });
    document.querySelectorAll<HTMLButtonElement>("[data-direct-retry-msg-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const msgId = btn.dataset.directRetryMsgId ?? "";
        if (!msgId) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("retry_direct_message", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
            msgId,
          });
        });
      });
    });
    document.querySelectorAll<HTMLButtonElement>("[data-approve-msg-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const msgId = btn.dataset.approveMsgId ?? "";
        const decision = btn.dataset.approveDecision ?? "";
        if (!msgId || !decision) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("resolve_direct_approval", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
            msgId,
            decision,
          });
        });
      });
    });

    document.querySelector("#cue-goto-group-btn")?.addEventListener("click", async () => {
      if (modal.kind === "cue-auth") {
        await setModal({ kind: "none" });
      }
      if (isMobilePlatform(state.platform)) {
        mobileTab = "messages";
        mobileGroupListOpen = true;
      }
      viewMode = "groups";
      rerenderPreservingScroll();
    });

    document.querySelector("#cue-cancel-waiting-btn")?.addEventListener("click", async () => {
      try {
        snapshot = await invoke<ManagerSnapshot>("cancel_cue_browser_waiting", {
          uuid: activeCueUuid,
        });
        cueStageError = "";
      } catch (err) {
        cueStageError = String(err);
      }
      rerenderPreservingScroll();
    });

    document.querySelector("#cue-toggle-paste-btn-close")?.addEventListener("click", () => {
      cueShowTokenPaste = false;
      cueStageError = "";
      rerenderPreservingScroll();
    });

    document.querySelector("#cue-logout-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("logout_cue_account", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#cue-sync-agents-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("sync_cue_agents", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#cue-toggle-role-form-btn")?.addEventListener("click", () => {
      cueRoleComposerOpen = !cueRoleComposerOpen;
      cueStageError = "";
      rerenderPreservingScroll();
    });

    document.querySelector("#cue-role-cancel-btn")?.addEventListener("click", () => {
      cueRoleComposerOpen = false;
      cueRoleNameDraft = "";
      cueRoleSessionDraft = "";
      cueRolePromptDraft = "";
      rerenderPreservingScroll();
    });

    document.querySelector<HTMLInputElement>("#cue-role-name-input")?.addEventListener("input", (ev) => {
      cueRoleNameDraft = (ev.currentTarget as HTMLInputElement).value;
    });
    document.querySelector<HTMLSelectElement>("#cue-role-session-select")?.addEventListener("change", (ev) => {
      cueRoleSessionDraft = (ev.currentTarget as HTMLSelectElement).value;
    });
    document.querySelector<HTMLTextAreaElement>("#cue-role-prompt-input")?.addEventListener("input", (ev) => {
      cueRolePromptDraft = (ev.currentTarget as HTMLTextAreaElement).value;
    });

    document.querySelector("#cue-role-save-btn")?.addEventListener("click", () => {
      const roleName = cueRoleNameDraft.trim();
      if (!roleName) {
        cueStageError = t("角色名称不能为空");
        rerenderPreservingScroll();
        return;
      }
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("save_cue_custom_role", {
          uuid: activeCueUuid,
          roleId: null,
          name: roleName,
          sessionUid: cueRoleSessionDraft.trim() || null,
          rolePrompt: cueRolePromptDraft.trim() || null,
        });
        cueRoleComposerOpen = false;
        cueRoleNameDraft = "";
        cueRoleSessionDraft = "";
        cueRolePromptDraft = "";
      });
    });

    document.querySelectorAll<HTMLButtonElement>("[data-select-cue-agent]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const agentUid = btn.dataset.selectCueAgent;
        if (!agentUid) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("select_cue_agent", {
            uuid: activeCueUuid,
            agentUid,
          });
        });
      });
    });

    document.querySelectorAll<HTMLButtonElement>("[data-delete-cue-role]").forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const roleId = btn.dataset.deleteCueRole;
        if (!roleId) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("delete_cue_custom_role", {
            uuid: activeCueUuid,
            roleId,
          });
        });
      });
    });

    document.querySelector("#xiaodou-logout-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        clearXiaodouAuthDrafts();
        snapshot = await invoke<ManagerSnapshot>("logout_xiaodou_account", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelectorAll<HTMLButtonElement>("[data-xiaodou-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const tab = btn.dataset.xiaodouTab as "sms" | "qr" | "cookie" | undefined;
        if (!tab || xiaodouLoginTab === tab) return;
        xiaodouLoginTab = tab;
        cueStageError = "";
        rerenderPreservingScroll();
      });
    });

    document.querySelector("#xiaodou-sso-login-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("open_xiaodou_sso_login", {
          uuid: activeCueUuid,
        });
        xiaodouSmsHint = t("已打开小豆官方认证窗口，完成手机号验证码登录后将自动同步");
      });
    });

    document.querySelector("#xiaodou-check-login-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("check_xiaodou_login_status", {
          uuid: activeCueUuid,
        });
        const synced = snapshot.accounts.find(
          (a) => a.providerId === "xiaodou" && a.uuid === activeCueUuid
        );
        if (synced?.authState === "authenticated") {
          clearXiaodouAuthDrafts();
        }
      });
    });

    document.querySelector("#xiaodou-qr-refresh-btn")?.addEventListener("click", () => {
      void loadXiaodouQrCode(activeCueUuid);
    });

    const xdCookieInput = document.querySelector<HTMLTextAreaElement>("#xiaodou-cookie-input");
    xdCookieInput?.addEventListener("input", () => {
      xiaodouCookieDraft = xdCookieInput.value;
      cueStageError = "";
    });

    document.querySelector("#xiaodou-import-cookie-btn")?.addEventListener("click", () => {
      const raw = xiaodouCookieDraft.trim();
      if (!raw) {
        cueStageError = t("请先粘贴包含 sessionid / sid_tt 的 Cookie");
        rerenderPreservingScroll();
        return;
      }
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("import_account_cookies", {
          providerId: "xiaodou",
          uuid: activeCueUuid,
          rawCookies: raw,
        });
        clearXiaodouAuthDrafts();
      });
    });

    document.querySelector("#dot-browser-login-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("start_dot_browser_login", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#dot-cancel-waiting-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("cancel_dot_browser_login", {
          uuid: activeCueUuid,
        });
      });
    });

    document.querySelector("#dot-copy-oauth-url-btn")?.addEventListener("click", async () => {
      const url = snapshot?.dotOauthAuthorizeUrl;
      if (!url) return;
      try {
        await navigator.clipboard.writeText(url);
        if (snapshot) {
          snapshot = { ...snapshot, notice: t("已复制 OpenAI 授权链接，可粘贴到无痕窗口登录") };
          rerenderPreservingScroll();
        }
      } catch (err) {
        cueStageError = String(err);
        rerenderPreservingScroll();
      }
    });

    document.querySelector("#dot-toggle-paste-btn")?.addEventListener("click", () => {
      dotShowManualPaste = !dotShowManualPaste;
      cueStageError = "";
      rerenderPreservingScroll();
    });

    const dotCallbackInput = document.querySelector<HTMLTextAreaElement>("#dot-callback-input");
    dotCallbackInput?.addEventListener("input", () => {
      dotCallbackDraft = dotCallbackInput.value;
      cueStageError = "";
    });

    document.querySelector("#dot-complete-callback-btn")?.addEventListener("click", () => {
      const raw = dotCallbackDraft.trim();
      if (!raw) {
        cueStageError = t("请先粘贴回调 URL 或 OpenAI Access Token");
        rerenderPreservingScroll();
        return;
      }
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("complete_dot_oauth_callback", {
          uuid: activeCueUuid,
          input: raw,
        });
        dotCallbackDraft = "";
        dotShowManualPaste = false;
      });
    });

    document.querySelector("#dot-logout-btn")?.addEventListener("click", () => {
      void runCueStageAction(async () => {
        dotCallbackDraft = "";
        dotShowManualPaste = false;
        snapshot = await invoke<ManagerSnapshot>("logout_dot_account", {
          uuid: activeCueUuid,
        });
      });
    });

    const cueDirectInput = document.querySelector<HTMLTextAreaElement>("#cue-direct-input");
    const submitCueDirect = async () => {
      if (cueDirectSending || document.querySelector("#cue-direct-stop-btn")) return;
      const baseText = (cueDirectDrafts[activeDraftKey] ?? cueDirectInput?.value ?? "").trim();
      const files = directAttachedFiles[activeDraftKey] ?? [];
      if (!baseText && files.length === 0) return;
      const uploadAllAsBinary = activeDirectPid === "muse";
      const textFiles = uploadAllAsBinary ? [] : files.filter((f) => !f.isBinary && f.textContent != null);
      const binFiles = uploadAllAsBinary
        ? files.filter((f) => f.dataBase64 != null || f.textContent != null || Boolean(f.localPath))
        : files.filter((f) => f.isBinary && (f.dataBase64 != null || Boolean(f.localPath)));
      const attachBlock = textFiles
        .map((f) => {
          const ext = f.name.includes(".") ? f.name.split(".").pop()?.toLowerCase() ?? "text" : "text";
          return `${t("[附件: {0}]", f.name)}\n\`\`\`${ext}\n${(f.textContent ?? "").trimEnd()}\n\`\`\``;
        })
        .join("\n\n");
      const text = [baseText, attachBlock].filter(Boolean).join("\n\n");
      const uploadAttachments: DirectUploadAttachment[] = binFiles.map((f) => ({
        name: f.name,
        mimeType: f.mimeType,
        dataBase64: f.dataBase64 ?? (f.textContent != null ? utf8ToBase64(f.textContent) : ""),
        size: f.size,
        localPath: f.localPath,
      }));
      const directScrollKey = `direct:${activeDirectPid}:${activeCueUuid}`;
      cueDirectSending = true;
      cueStageError = "";
      forceChatScrollBottomKeys.add(directScrollKey);
      rerenderPreservingScroll();
      try {
        snapshot = await invoke<ManagerSnapshot>("send_direct_message", {
          providerId: activeDirectPid,
          uuid: activeCueUuid,
          content: text,
          attachments: uploadAttachments.length > 0 ? uploadAttachments : undefined,
        });
        forceChatScrollBottomKeys.add(directScrollKey);
        cueDirectDrafts[activeDraftKey] = "";
        directAttachedFiles[activeDraftKey] = [];
      } catch (err) {
        cueStageError = String(err);
      } finally {
        cueDirectSending = false;
        rerenderPreservingScroll();
      }
    };

    autoResizeComposerTextarea(cueDirectInput);
    cueDirectInput?.addEventListener("input", () => {
      cueDirectDrafts[activeDraftKey] = cueDirectInput.value;
      autoResizeComposerTextarea(cueDirectInput);
    });
    cueDirectInput?.addEventListener("dragover", (e) => {
      e.preventDefault();
    });
    cueDirectInput?.addEventListener("drop", (e) => {
      if (e.dataTransfer?.files?.length) {
        e.preventDefault();
        void appendDirectFiles(e.dataTransfer.files);
      }
    });
    cueDirectInput?.addEventListener("paste", (e) => {
      const pasted = extractClipboardFiles(e.clipboardData);
      if (pasted.length > 0) {
        e.preventDefault();
        void appendDirectFiles(pasted);
      }
    });
    const cueSlashCtrl = bindSlashTemplateMenu(
      cueDirectInput,
      document.querySelector<HTMLElement>("#direct-slash-menu"),
      (nextVal) => {
        cueDirectDrafts[activeDraftKey] = nextVal;
        autoResizeComposerTextarea(cueDirectInput);
      }
    );
    cueDirectInput?.addEventListener("keydown", (e) => {
      if (cueSlashCtrl.handleKeyDown(e)) {
        return;
      }
      if (e.key === "Enter" && !e.shiftKey && !isImeComposingKeyEvent(e)) {
        e.preventDefault();
        void submitCueDirect();
      }
    });
    document.querySelector("#cue-direct-send-btn")?.addEventListener("click", () => {
      void submitCueDirect();
    });
    document.querySelector("#direct-topics-toggle-btn")?.addEventListener("click", (ev) => {
      ev.stopPropagation();
      directTopicsOpen = !directTopicsOpen;
      rerenderPreservingScroll();
    });
    document.querySelector("#direct-topics-close-btn")?.addEventListener("click", (ev) => {
      ev.stopPropagation();
      directTopicsOpen = false;
      rerenderPreservingScroll();
    });
    document.querySelectorAll<HTMLElement>("[data-switch-topic-id]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const topicId = btn.dataset.switchTopicId;
        if (!topicId) return;
        directTopicsOpen = false;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("switch_direct_chat_topic", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
            topicId,
          });
        });
      });
    });
    document.querySelectorAll<HTMLElement>("[data-delete-topic-id]").forEach((btn) => {
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const topicId = btn.dataset.deleteTopicId;
        if (!topicId) return;
        void runCueStageAction(async () => {
          snapshot = await invoke<ManagerSnapshot>("delete_direct_chat_topic", {
            providerId: activeDirectPid,
            uuid: activeCueUuid,
            topicId,
          });
          if (topicId === "__current__") {
            directTopicsOpen = false;
          }
        });
      });
    });
    document.querySelector("#cue-direct-new-topic-btn")?.addEventListener("click", () => {
      directTopicsOpen = false;
      void runCueStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("clear_direct_chat", {
          providerId: activeDirectPid,
          uuid: activeCueUuid,
        });
      });
    });
  }

  ensureXiaodouQrLifecycle(activeDirectTarget);

  const activeHarkUuid =
    provider.id === "hark" && state.activeAccount?.providerId === "hark"
      ? state.activeAccount.uuid
      : null;

  if (activeHarkUuid) {
    const runHarkStageAction = async (fn: () => Promise<void>) => {
      if (harkStageBusy) return;
      harkStageBusy = true;
      harkStageError = "";
      rerenderPreservingScroll();
      try {
        await fn();
      } catch (err) {
        harkStageError = String(err);
      } finally {
        harkStageBusy = false;
        rerenderPreservingScroll();
      }
    };

    document.querySelector("#hark-reopen-browser-btn")?.addEventListener("click", () => {
      void runHarkStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("reopen_hark_browser_login", {
          uuid: activeHarkUuid,
        });
      });
    });

    document.querySelector("#hark-cancel-waiting-btn")?.addEventListener("click", () => {
      void runHarkStageAction(async () => {
        snapshot = await invoke<ManagerSnapshot>("cancel_hark_browser_waiting", {
          uuid: activeHarkUuid,
        });
      });
    });
  }

  document.querySelector("#dismiss-notice-btn")?.addEventListener("click", () => {
    dismissDesktopNoticeNow();
  });

  const topToastEl = document.querySelector("#wx-top-toast");
  if (topToastEl) {
    topToastEl.addEventListener("mouseenter", () => {
      desktopNoticeHovering = true;
      clearDesktopNoticeTimer();
    });
    topToastEl.addEventListener("mouseleave", () => {
      desktopNoticeHovering = false;
      const cur = snapshot?.notice?.trim();
      if (cur) {
        scheduleDesktopNoticeDismiss(cur);
      }
    });
  }

  const toastEl = document.querySelector("#download-toast");
  if (toastEl) {
    toastEl.addEventListener("mouseenter", () => {
      clearDownloadToastTimer();
    });
    toastEl.addEventListener("mouseleave", () => {
      scheduleDownloadToastDismiss();
    });
  }
  document.querySelector<HTMLButtonElement>("#download-reveal-btn")?.addEventListener("click", async (ev) => {
    const rawId = (ev.currentTarget as HTMLButtonElement).dataset.downloadId;
    const downloadId = rawId ? Number(rawId) : NaN;
    if (!Number.isFinite(downloadId)) return;
    try {
      await invoke<void>("reveal_downloaded_file", { downloadId });
    } catch (err) {
      if (snapshot) {
        snapshot = { ...snapshot, notice: String(err) };
        rerenderPreservingScroll();
      }
    }
  });
  document.querySelector("#download-close-btn")?.addEventListener("click", () => {
    clearDownloadToastTimer();
    downloadToast = null;
    rerenderPreservingScroll();
  });

  document.querySelector("#check-update-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "none") return;
    await setModal({ kind: "update" });
    const stale =
      !updateState.result ||
      (!updateState.result.hasUpdate && Date.now() - updateState.lastCheckedAt > 5 * 60 * 1000);
    if (stale && !updateState.checking && !updateState.installing) {
      await runCheckForUpdates(false);
    }
  });

  document.querySelector("#update-recheck-btn")?.addEventListener("click", async () => {
    await runCheckForUpdates(false);
  });

  document.querySelector("#update-install-btn")?.addEventListener("click", async () => {
    await runDownloadAndInstall();
  });

  document.querySelector("#update-open-page-btn")?.addEventListener("click", async () => {
    const pageUrl = updateState.result?.releasePageUrl;
    if (!pageUrl) return;
    try {
      await invoke("open_external_url", { url: pageUrl });
    } catch (err) {
      updateState.error = String(err);
      rerenderPreservingScroll();
    }
  });

  document.querySelectorAll<HTMLElement>("[data-resolve-uuid]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const uuid = btn.dataset.resolveUuid;
      const keepProviderId = btn.dataset.resolveProvider;
      if (uuid && keepProviderId) {
        await callCommand("resolve_uuid_conflict", { keepProviderId, uuid });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-copy-cookie-uuid]").forEach((button) => {
    let feedbackTimer: number | undefined;
    button.addEventListener("click", async (event) => {
      event.stopPropagation();
      const uuid = button.dataset.copyCookieUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(button, provider.id);
      const copyKey = `${targetPid}:${uuid}`;
      if (copyingCookies.has(copyKey)) return;
      copyingCookies.add(copyKey);
      window.clearTimeout(feedbackTimer);
      const isIconBtn = button.classList.contains("copy-cookie-btn");
      const defaultText = button.dataset.origLabel ?? (button.textContent?.trim() || t("复制 Cookie"));
      if (!isIconBtn && !button.dataset.origLabel) {
        button.dataset.origLabel = defaultText;
      }
      button.classList.remove("copied");
      button.dataset.copyLabel = t("复制中…");
      if (!isIconBtn) button.textContent = t("复制中…");
      try {
        await invoke<void>("copy_account_cookie", { providerId: targetPid, uuid });
        button.dataset.copyLabel = t("已复制 Cookie");
        if (!isIconBtn) button.textContent = t("已复制 Cookie");
        button.classList.add("copied");
        feedbackTimer = window.setTimeout(() => {
          button.classList.remove("copied");
          button.dataset.copyLabel = t("复制 Cookie");
          if (!isIconBtn) button.textContent = defaultText;
        }, 1800);
      } catch (err) {
        button.dataset.copyLabel = t("复制 Cookie");
        if (!isIconBtn) button.textContent = defaultText;
        if (snapshot) {
          snapshot = { ...snapshot, notice: String(err) };
          rerenderPreservingScroll();
        }
      } finally {
        copyingCookies.delete(copyKey);
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-reload-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.reloadUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const isActive =
        snapshot?.activeAccount?.providerId === targetPid &&
        snapshot?.activeAccount?.uuid === uuid;
      const optimistic = isActive ? { providerId: targetPid, uuid } : null;
      await callCommand("reload_account", { providerId: targetPid, uuid }, optimistic);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-relogin-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.reloginUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(btn, provider.id);
      await callCommand(
        "clear_account_data",
        { providerId: targetPid, uuid },
        { providerId: targetPid, uuid }
      );
    });
  });

  document.querySelectorAll<HTMLElement>("[data-rename-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.renameUuid;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const acc = state.accounts.find((a) => a.providerId === targetPid && a.uuid === uuid);
      if (acc) {
        await setModal({
          kind: "rename",
          account: acc,
          draft: acc.autoAlias ? "" : acc.alias,
          proxyDraft: acc.proxyUrl ?? "",
          proxyViaRelayDraft: Boolean(acc.proxyViaRelay),
          proxyPoolIdDraft: acc.proxyPoolId ?? "",
          proxyPoolNodeIdDraft: acc.proxyPoolNodeId ?? "",
          timezoneDraft: acc.timezone ?? "",
          cookieDraft: "",
          lightweightChat: Boolean(acc.lightweightChat),
        });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-toggle-lightweight-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.toggleLightweightUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const enabled = btn.dataset.lightweightEnabled !== "1";
      cueStageError = "";
      await callCommand("set_account_lightweight_chat", {
        providerId: targetPid,
        uuid,
        enabled,
      });
    });
  });

  document.querySelectorAll<HTMLElement>("[data-remove-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const uuid = btn.dataset.removeUuid;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const acc = state.accounts.find((a) => a.providerId === targetPid && a.uuid === uuid);
      if (acc) {
        await setModal({ kind: "remove", account: acc });
      }
    });
  });

  document.querySelectorAll<HTMLElement>(".row-ops").forEach((ops) => {
    ops.addEventListener("click", (ev) => {
      ev.stopPropagation();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-move-provider-id]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      if (modal.kind !== "none" || state.conflicts.length > 0) return;
      const pid = btn.dataset.moveProviderId;
      const dir = btn.dataset.moveDir;
      if (!pid || (dir !== "up" && dir !== "down")) return;
      const enabledIds = state.providers.filter((p) => p.enabled).map((p) => p.id);
      const disabledIds = state.providers.filter((p) => !p.enabled).map((p) => p.id);
      const idx = enabledIds.indexOf(pid as ProviderId);
      if (idx === -1) return;
      const targetIdx = dir === "up" ? idx - 1 : idx + 1;
      if (targetIdx < 0 || targetIdx >= enabledIds.length) return;
      [enabledIds[idx], enabledIds[targetIdx]] = [enabledIds[targetIdx], enabledIds[idx]];
      await callCommand("reorder_providers", {
        orderedProviderIds: [...enabledIds, ...disabledIds],
      });
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-move-group-id]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      if (modal.kind !== "none" || state.conflicts.length > 0) return;
      const gid = btn.dataset.moveGroupId;
      const dir = btn.dataset.moveDir;
      if (!gid || (dir !== "up" && dir !== "down")) return;
      const ordered = state.groupChats.map((g) => g.id);
      const idx = ordered.indexOf(gid);
      if (idx === -1) return;
      const targetIdx = dir === "up" ? idx - 1 : idx + 1;
      if (targetIdx < 0 || targetIdx >= ordered.length) return;
      [ordered[idx], ordered[targetIdx]] = [ordered[targetIdx], ordered[idx]];
      await callCommand("reorder_group_chats", {
        orderedGroupIds: ordered,
      });
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-move-uuid]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      if (modal.kind !== "none" || state.conflicts.length > 0) return;
      const uuid = btn.dataset.moveUuid;
      const dir = btn.dataset.moveDir;
      if (!uuid || (dir !== "up" && dir !== "down")) return;
      const targetPid = resolveElementProviderId(btn, provider.id);
      const ordered = state.accounts
        .filter((a) => a.providerId === targetPid)
        .map((a) => a.uuid);
      const idx = ordered.indexOf(uuid);
      if (idx === -1) return;
      const targetIdx = dir === "up" ? idx - 1 : idx + 1;
      if (targetIdx < 0 || targetIdx >= ordered.length) return;
      [ordered[idx], ordered[targetIdx]] = [ordered[targetIdx], ordered[idx]];
      await callCommand("reorder_accounts", {
        providerId: targetPid,
        orderedUuids: ordered,
      });
    });
  });

  document.querySelectorAll<HTMLElement>("[data-switch-uuid]").forEach((row) => {
    row.addEventListener("dragstart", (ev) => {
      if (row.classList.contains("wx-chat-row")) return;
      if (
        row.getAttribute("draggable") !== "true" ||
        isMobilePlatform(state.platform) ||
        modal.kind !== "none" ||
        state.conflicts.length > 0 ||
        busy
      ) {
        ev.preventDefault();
        return;
      }
      const uuid = row.dataset.switchUuid;
      if (!uuid) {
        ev.preventDefault();
        return;
      }
      draggingAccountUuid = uuid;
      draggingAccountProviderId = resolveElementProviderId(row, provider.id);
      if (ev.dataTransfer) {
        ev.dataTransfer.effectAllowed = "move";
        ev.dataTransfer.setData("text/plain", uuid);
      }
      requestAnimationFrame(() => row.classList.add("dragging"));
    });

    row.addEventListener("dragover", (ev) => {
      if (row.classList.contains("wx-chat-row")) return;
      if (!draggingAccountUuid || !draggingAccountProviderId) return;
      const targetUuid = row.dataset.switchUuid;
      const targetPid = resolveElementProviderId(row, provider.id);
      if (!targetUuid || targetUuid === draggingAccountUuid || targetPid !== draggingAccountProviderId) return;
      ev.preventDefault();
      if (ev.dataTransfer) {
        ev.dataTransfer.dropEffect = "move";
      }
      const rect = row.getBoundingClientRect();
      const insertBefore = ev.clientY < rect.top + rect.height / 2;
      row.classList.toggle("drag-over-top", insertBefore);
      row.classList.toggle("drag-over-bottom", !insertBefore);
    });

    row.addEventListener("dragleave", (ev) => {
      if (row.contains(ev.relatedTarget as Node | null)) return;
      row.classList.remove("drag-over-top", "drag-over-bottom");
    });

    row.addEventListener("drop", async (ev) => {
      if (!draggingAccountUuid || !draggingAccountProviderId) return;
      ev.preventDefault();
      ev.stopPropagation();
      const srcUuid = draggingAccountUuid;
      const targetPid = draggingAccountProviderId;
      const targetUuid = row.dataset.switchUuid;
      const rowPid = resolveElementProviderId(row, provider.id);
      const insertBefore = row.classList.contains("drag-over-top");
      row.classList.remove("drag-over-top", "drag-over-bottom");
      if (!targetUuid || targetUuid === srcUuid || rowPid !== targetPid) return;
      const ordered = state.accounts
        .filter((a) => a.providerId === targetPid)
        .map((a) => a.uuid);
      const fromIdx = ordered.indexOf(srcUuid);
      if (fromIdx === -1) return;
      ordered.splice(fromIdx, 1);
      const toIdx = ordered.indexOf(targetUuid);
      if (toIdx === -1) return;
      ordered.splice(insertBefore ? toIdx : toIdx + 1, 0, srcUuid);
      draggingAccountUuid = null;
      draggingAccountProviderId = null;
      await callCommand("reorder_accounts", {
        providerId: targetPid,
        orderedUuids: ordered,
      });
    });

    row.addEventListener("dragend", () => {
      draggingAccountUuid = null;
      draggingAccountProviderId = null;
      document
        .querySelectorAll<HTMLElement>(".account-row.dragging, .account-row.drag-over-top, .account-row.drag-over-bottom")
        .forEach((el) => {
          el.classList.remove("dragging", "drag-over-top", "drag-over-bottom");
        });
    });

    row.addEventListener("mouseenter", () => {
      clearHoverPrewarmTimer();
      if (isMobilePlatform(state.platform) || modal.kind !== "none" || busy) return;
      const uuid = row.dataset.switchUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(row, provider.id);
      if (
        targetPid === "cue" ||
        targetPid === "xiaodou" ||
        targetPid === "dot" ||
        targetPid === "api" ||
        targetPid === "cli"
      ) {
        return;
      }
      const acc = state.accounts.find((a) => a.providerId === targetPid && a.uuid === uuid);
      if (!acc || acc.lightweightChat) return;
      const isActive =
        state.activeAccount?.providerId === targetPid && state.activeAccount?.uuid === uuid;
      const isWarm = state.warmAccounts.some(
        (w) => w.providerId === targetPid && w.uuid === uuid
      );
      if (isActive || isWarm) return;
      hoverPrewarmTimer = window.setTimeout(() => {
        hoverPrewarmTimer = null;
        void invoke("prewarm_account", { providerId: targetPid, uuid }).catch(() => {});
      }, 260);
    });

    row.addEventListener("mouseleave", clearHoverPrewarmTimer);
    row.addEventListener("mousedown", clearHoverPrewarmTimer);

    row.addEventListener("click", async (ev) => {
      if (
        (ev.target as HTMLElement | null)?.closest(".reorder-stack, .mob-drag-handle, [data-desktop-pin-id]") ||
        Date.now() < suppressMobileRowClickUntilMs
      ) {
        return;
      }
      clearHoverPrewarmTimer();
      const uuid = row.dataset.switchUuid;
      if (!uuid) return;
      const targetPid = resolveElementProviderId(row, provider.id);
      await openAccountSession(targetPid, uuid);
    });
  });

  if (isMobilePlatform(state.platform) && modal.kind === "none" && state.conflicts.length === 0) {
    document.querySelectorAll<HTMLButtonElement>(".mob-drag-handle").forEach((handle) => {
      let pressTimer: number | null = null;
      let startX = 0;
      let startY = 0;
      let dragActive = false;
      let dragCancelled = false;
      let dragRow: HTMLElement | null = null;
      let dragParent: HTMLElement | null = null;
      let dragPid: ProviderId | null = null;
      let dragChatId: string | null = null;
      let dragChatPinned = false;
      let dragOrigVisibleIds: string[] = [];

      const clearPressTimer = () => {
        if (pressTimer !== null) {
          window.clearTimeout(pressTimer);
          pressTimer = null;
        }
      };

      const finishDrag = async (commit: boolean) => {
        clearPressTimer();
        if (!dragActive || !dragRow || !dragParent || (!dragPid && !dragChatId)) {
          dragActive = false;
          return;
        }
        dragActive = false;
        dragRow.classList.remove("mob-dragging");
        dragParent.classList.remove("mob-drag-active");
        suppressMobileRowClickUntilMs = Date.now() + 350;

        if (dragChatId) {
          const allVisible = Array.from(dragParent.children)
            .filter((el): el is HTMLElement => el instanceof HTMLElement && Boolean(el.dataset.chatEntryId))
            .map((el) => el.dataset.chatEntryId || "")
            .filter(Boolean);
          const origVisible = dragOrigVisibleIds;
          dragRow = null;
          dragParent = null;
          dragChatId = null;
          dragOrigVisibleIds = [];
          if (
            commit &&
            allVisible.length === origVisible.length &&
            allVisible.some((id, i) => id !== origVisible[i])
          ) {
            applyChatOrderReorder(origVisible, allVisible);
            rerenderPreservingScroll();
          } else {
            rerenderPreservingScroll();
          }
          return;
        }

        const pid = dragPid!;
        const siblings = Array.from(dragParent.children).filter(
          (el): el is HTMLElement =>
            el instanceof HTMLElement &&
            el.dataset.providerId === pid &&
            Boolean(el.dataset.switchUuid)
        );
        const orderedUuids = siblings
          .map((el) => el.dataset.switchUuid || "")
          .filter(Boolean);
        const origUuids = state.accounts
          .filter((a) => a.providerId === pid)
          .map((a) => a.uuid);
        dragRow = null;
        dragParent = null;
        dragPid = null;
        if (
          commit &&
          orderedUuids.length === origUuids.length &&
          orderedUuids.some((u, i) => u !== origUuids[i])
        ) {
          await callCommand("reorder_accounts", {
            providerId: pid,
            orderedUuids,
          });
        }
      };

      handle.addEventListener("click", (ev) => {
        ev.stopPropagation();
        ev.preventDefault();
      });

      handle.addEventListener(
        "touchstart",
        (ev) => {
          if (ev.touches.length !== 1 || busy) return;
          ev.stopPropagation();
          const chatId = handle.dataset.mobChatDragId;
          if (chatId) {
            const row = handle.closest<HTMLElement>("[data-chat-entry-id]");
            const parent = row?.parentElement;
            if (!row || !parent) return;
            dragRow = row;
            dragParent = parent;
            dragPid = null;
            dragChatId = chatId;
            dragChatPinned = handle.dataset.mobChatPinned === "1";
            dragOrigVisibleIds = Array.from(parent.children)
              .filter((el): el is HTMLElement => el instanceof HTMLElement && Boolean(el.dataset.chatEntryId))
              .map((el) => el.dataset.chatEntryId || "")
              .filter(Boolean);
          } else {
            const row = handle.closest<HTMLElement>("[data-switch-uuid]");
            const parent = row?.parentElement;
            const pid = handle.dataset.mobDragProvider as ProviderId | undefined;
            if (!row || !parent || !pid) return;
            dragRow = row;
            dragParent = parent;
            dragPid = pid;
            dragChatId = null;
            dragOrigVisibleIds = [];
          }
          dragActive = false;
          dragCancelled = false;
          startX = ev.touches[0].clientX;
          startY = ev.touches[0].clientY;
          clearPressTimer();
          pressTimer = window.setTimeout(() => {
            pressTimer = null;
            if (dragCancelled || !dragRow || !dragParent) return;
            dragActive = true;
            dragRow.classList.add("mob-dragging");
            dragParent.classList.add("mob-drag-active");
            try {
              navigator.vibrate?.(15);
            } catch {}
          }, 350);
        },
        { passive: true }
      );

      handle.addEventListener(
        "touchmove",
        (ev) => {
          if (ev.touches.length !== 1) return;
          const touch = ev.touches[0];
          if (!dragActive) {
            if (Math.hypot(touch.clientX - startX, touch.clientY - startY) > 8) {
              dragCancelled = true;
              clearPressTimer();
            }
            return;
          }
          ev.preventDefault();
          ev.stopPropagation();
          if (!dragRow || !dragParent || (!dragPid && !dragChatId)) return;
          const siblings = dragChatId
            ? Array.from(dragParent.children).filter(
                (el): el is HTMLElement =>
                  el instanceof HTMLElement &&
                  Boolean(el.dataset.chatEntryId) &&
                  (el.dataset.chatPinned === "1") === dragChatPinned
              )
            : Array.from(dragParent.children).filter(
                (el): el is HTMLElement =>
                  el instanceof HTMLElement &&
                  el.dataset.providerId === dragPid &&
                  Boolean(el.dataset.switchUuid)
              );
          const dragIdx = siblings.indexOf(dragRow);
          if (dragIdx === -1) return;
          const y = touch.clientY;
          for (let i = 0; i < siblings.length; i++) {
            const sib = siblings[i];
            if (sib === dragRow) continue;
            const rect = sib.getBoundingClientRect();
            const mid = rect.top + rect.height / 2;
            if (i < dragIdx && y < mid) {
              dragParent.insertBefore(dragRow, sib);
              break;
            }
            if (i > dragIdx && y > mid) {
              dragParent.insertBefore(dragRow, sib.nextElementSibling);
              break;
            }
          }
        },
        { passive: false }
      );

      handle.addEventListener("touchend", (ev) => {
        if (dragActive) {
          ev.stopPropagation();
          ev.preventDefault();
        }
        void finishDrag(true);
      });

      handle.addEventListener("touchcancel", () => {
        dragCancelled = true;
        void finishDrag(false);
      });
    });
  }

  document.querySelectorAll<HTMLButtonElement>("[data-shortcut-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      modal.globalShortcut = btn.dataset.shortcutPreset ?? "";
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-timezone-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if ((modal.kind !== "add" && modal.kind !== "rename") || modal.saving) return;
      modal.timezoneDraft = btn.dataset.timezonePreset ?? "";
      modal.error = undefined;
      render();
    });
  });

  document.querySelector<HTMLSelectElement>("#modal-proxy-pool-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "add" && modal.kind !== "rename") return;
    modal.proxyPoolIdDraft = (ev.currentTarget as HTMLSelectElement).value;
    modal.proxyPoolNodeIdDraft = "";
    modal.proxyTestResult = null;
    modal.error = undefined;
    render();
  });

  document.querySelector<HTMLSelectElement>("#modal-proxy-pool-node-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "add" && modal.kind !== "rename") return;
    modal.proxyPoolNodeIdDraft = (ev.currentTarget as HTMLSelectElement).value;
    modal.proxyTestResult = null;
    modal.error = undefined;
    render();
  });

  document.querySelector<HTMLInputElement>("#modal-proxy-via-relay-toggle")?.addEventListener("change", (ev) => {
    if (modal.kind !== "add" && modal.kind !== "rename") return;
    modal.proxyViaRelayDraft = (ev.currentTarget as HTMLInputElement).checked;
    modal.proxyTestResult = null;
    modal.error = undefined;
    render();
  });

  document.querySelector("#proxy-rotate-session-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "rename" || currentModal.saving || currentModal.proxyTesting || currentModal.proxyRotating) {
      return;
    }
    currentModal.proxyRotating = true;
    currentModal.proxyTestResult = null;
    currentModal.error = undefined;
    render();
    try {
      const nextState = await invoke<ManagerSnapshot>("rotate_account_proxy_session", {
        providerId: currentModal.account.providerId,
        uuid: currentModal.account.uuid,
      });
      snapshot = nextState;
      syncViewModeFromSnapshot(snapshot);
      if (modal === currentModal) {
        currentModal.proxyTestResult = {
          ok: true,
          latencyMs: 0,
          statusCode: null,
          targetHost: "",
          usedProxy: true,
          message: t("已为当前账号分配新会话标识，可点击「测速查IP」验证新出口"),
        };
      }
    } catch (err) {
      if (modal === currentModal) {
        currentModal.error = String(err);
      }
    } finally {
      currentModal.proxyRotating = false;
      if (modal === currentModal) {
        render();
      }
    }
  });

  document.querySelector("#proxy-test-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "add" && currentModal.kind !== "rename") return;
    if (currentModal.saving || currentModal.proxyTesting) return;
    const pid =
      currentModal.kind === "add" ? currentModal.providerId : currentModal.account.providerId;
    currentModal.proxyTesting = true;
    currentModal.proxyTestResult = null;
    currentModal.error = undefined;
    render();
    try {
      const res = await invoke<ProxyTestResult>("test_account_proxy", {
        providerId: pid,
        proxyUrl: currentModal.proxyDraft.trim(),
        accountUuid: currentModal.kind === "rename" ? currentModal.account.uuid : null,
        proxyPoolId: currentModal.proxyPoolIdDraft.trim() || null,
        proxyPoolNodeId: currentModal.proxyPoolNodeIdDraft.trim() || null,
        proxyViaRelay: Boolean(currentModal.proxyViaRelayDraft),
      });
      if (modal === currentModal) {
        currentModal.proxyTestResult = res;
      }
    } catch (err) {
      if (modal === currentModal) {
        currentModal.error = String(err);
      }
    } finally {
      currentModal.proxyTesting = false;
      if (modal === currentModal) {
        render();
      }
    }
  });

  document.querySelector("#modal-clear-data-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "rename" || currentModal.saving) return;
    if (!currentModal.confirmClear) {
      currentModal.confirmClear = true;
      render();
      return;
    }
    currentModal.error = undefined;
    currentModal.saving = true;
    render();
    let cleared = false;
    try {
      cleared = await callCommand("clear_account_data", {
        providerId: currentModal.account.providerId,
        uuid: currentModal.account.uuid,
      });
    } finally {
      currentModal.saving = false;
      if (modal === currentModal && !cleared) {
        currentModal.confirmClear = false;
        render();
      }
    }
    if (cleared && modal === currentModal) {
      await setModal({ kind: "none" });
    }
  });

  document.querySelector<HTMLInputElement>("#modal-tray-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.minimizeToTray = (ev.currentTarget as HTMLInputElement).checked;
    }
  });

  document.querySelector<HTMLInputElement>("#modal-auto-approve-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.autoApprove = (ev.currentTarget as HTMLInputElement).checked;
    }
  });

  document.querySelector<HTMLInputElement>("#modal-isolate-proxy-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.isolateSameProxyKeepAlive = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-protocol-transport-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.enableProtocolTransport = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-reply-notification-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.replyNotificationEnabled = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-reply-sound-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.replySoundEnabled = (ev.currentTarget as HTMLInputElement).checked;
      if (modal.replySoundEnabled) ensureNotifyAudioContext();
    }
  });
  document.querySelector<HTMLInputElement>("#modal-reply-sound-volume")?.addEventListener("input", (ev) => {
    if (modal.kind !== "settings") return;
    const val = Math.max(10, Math.min(100, Number((ev.currentTarget as HTMLInputElement).value) || 85));
    modal.replySoundVolume = val;
    const pctEl = document.querySelector("#modal-reply-sound-volume-pct");
    if (pctEl) pctEl.textContent = `${val}%`;
  });
  document.querySelectorAll<HTMLButtonElement>("[data-reply-sound-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const presetId = resolveReplySoundPreset(btn.dataset.replySoundPreset).id;
      modal.replySoundPreset = presetId;
      modal.replySoundCustomName = null;
      modal.replySoundCustomDataUrl = null;
      modal.clearReplySoundCustom = true;
      modal.replySoundEnabled = true;
      modal.error = undefined;
      ensureNotifyAudioContext();
      render();
      playReplyNotificationSound(true, {
        volume: modal.replySoundVolume,
        preset: presetId,
        customDataUrl: null,
      });
    });
  });
  document.querySelector("#modal-preview-sound-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings") return;
    ensureNotifyAudioContext();
    playReplyNotificationSound(true, {
      volume: modal.replySoundVolume,
      preset: modal.replySoundPreset,
      customDataUrl: modal.replySoundCustomDataUrl,
    });
  });
  document.querySelector("#modal-pick-sound-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || modal.saving) return;
    document.querySelector<HTMLInputElement>("#modal-reply-sound-file")?.click();
  });
  document.querySelector<HTMLInputElement>("#modal-reply-sound-file")?.addEventListener("change", (ev) => {
    const input = ev.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    const currentModal = modal;
    if (!file || currentModal.kind !== "settings") return;
    const isAudioMime = file.type.toLowerCase().startsWith("audio/");
    const hasAudioExt = /\.(mp3|wav|ogg|m4a|aac|flac|webm|opus)$/i.test(file.name);
    if (!isAudioMime && !hasAudioExt) {
      currentModal.error = t("请选择 MP3 / WAV / OGG / M4A 等常见音频文件");
      render();
      return;
    }
    if (file.size > 2 * 1024 * 1024) {
      currentModal.error = t("自定义通知音文件过大，请选择 2MB 以内的音频");
      render();
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      if (modal !== currentModal) return;
      const result = typeof reader.result === "string" ? reader.result : "";
      const b64Idx = result.indexOf(",");
      if (!result.startsWith("data:") || b64Idx === -1) {
        currentModal.error = t("读取音频文件失败，请重试");
        render();
        return;
      }
      let normalized = result;
      if (!result.startsWith("data:audio/")) {
        const ext = file.name.split(".").pop()?.toLowerCase();
        const mime =
          ext === "wav"
            ? "audio/wav"
            : ext === "ogg" || ext === "opus"
              ? "audio/ogg"
              : ext === "m4a"
                ? "audio/mp4"
                : ext === "flac"
                  ? "audio/flac"
                  : ext === "webm"
                    ? "audio/webm"
                    : "audio/mpeg";
        normalized = `data:${mime};base64,${result.slice(b64Idx + 1)}`;
      }
      currentModal.error = undefined;
      currentModal.replySoundCustomName = file.name;
      currentModal.replySoundCustomDataUrl = normalized;
      currentModal.clearReplySoundCustom = false;
      currentModal.replySoundEnabled = true;
      render();
      playReplyNotificationSound(true, {
        volume: currentModal.replySoundVolume,
        customDataUrl: normalized,
      });
    };
    reader.onerror = () => {
      if (modal !== currentModal) return;
      currentModal.error = t("读取音频文件失败，请重试");
      render();
    };
    reader.readAsDataURL(file);
  });
  document.querySelector("#modal-clear-sound-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || modal.saving) return;
    modal.replySoundCustomName = null;
    modal.replySoundCustomDataUrl = null;
    modal.clearReplySoundCustom = true;
    modal.error = undefined;
    render();
  });
  document.querySelector<HTMLInputElement>("#modal-notify-background-only-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.notifyOnlyWhenBackground = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector("#modal-test-notify-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "settings" || currentModal.saving) return;
    currentModal.error = undefined;
    if (currentModal.replySoundEnabled) {
      ensureNotifyAudioContext();
      playReplyNotificationSound(true, {
        volume: currentModal.replySoundVolume,
        preset: currentModal.replySoundPreset,
        customDataUrl: currentModal.replySoundCustomDataUrl,
      });
    }
    try {
      await invoke("test_reply_notification", {
        enablePopup: currentModal.replyNotificationEnabled,
        enableSound: false,
      });
    } catch (err) {
      if (modal === currentModal) {
        currentModal.error = String(err);
        render();
      }
    }
  });
  const applyBridgeConfig = async (regenerateToken: boolean) => {
    const cur = modal;
    if (cur.kind !== "settings" || cur.bridgeSaving) return;
    cur.bridgeSaving = true;
    cur.bridgeMessage = null;
    cur.error = undefined;
    render();
    try {
      const res = await invoke<BrowserBridgeUpdateResponse>("update_browser_bridge_config", {
        enabled: cur.bridgeEnabled,
        port: Math.min(65535, Math.max(1024, Math.trunc(cur.bridgePort || 17865))),
        maxAgentSteps: Math.min(30, Math.max(1, Math.trunc(cur.bridgeMaxSteps || 12))),
        requireApprovalForSensitive: cur.bridgeRequireApproval,
        regenerateToken,
      });
      snapshot = res.snapshot;
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.bridgeStatus = res.status;
        cur.bridgeMessage = regenerateToken
          ? t("密钥已重置，请在扩展侧栏重新粘贴连接")
          : t("浏览器伴侣配置已更新");
      }
    } catch (err) {
      if (modal === cur) {
        cur.error = String(err);
      }
    } finally {
      if (modal === cur) {
        cur.bridgeSaving = false;
        render();
      }
    }
  };
  document.querySelector<HTMLInputElement>("#modal-bridge-enabled-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.bridgeEnabled = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-bridge-port-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings") {
      const parsed = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      if (Number.isFinite(parsed)) modal.bridgePort = parsed;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-bridge-steps-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings") {
      const parsed = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      if (Number.isFinite(parsed)) modal.bridgeMaxSteps = parsed;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-bridge-approval-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings") {
      modal.bridgeRequireApproval = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector("#modal-bridge-copy-token-btn")?.addEventListener("click", (ev) => {
    const token = snapshot?.settings.browserBridge?.token ?? "";
    void copyTextWithFlash(token, ev.currentTarget as HTMLElement);
  });
  document.querySelector("#modal-bridge-regen-token-btn")?.addEventListener("click", () => {
    void applyBridgeConfig(true);
  });
  document.querySelector("#modal-bridge-apply-btn")?.addEventListener("click", () => {
    void applyBridgeConfig(false);
  });
  document.querySelector("#modal-bridge-copy-chrome-url-btn")?.addEventListener("click", (ev) => {
    void copyTextWithFlash("chrome://extensions", ev.currentTarget as HTMLElement);
  });
  document.querySelector("#modal-bridge-open-ext-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "settings" || cur.bridgeSaving) return;
    cur.error = undefined;
    try {
      const dir = await invoke<string>("open_browser_extension_dir");
      let copied = false;
      try {
        await navigator.clipboard.writeText(dir);
        copied = true;
      } catch {
      }
      if (modal === cur) {
        cur.bridgeMessage = copied
          ? t("已定位 browser-extension 文件夹（路径已复制，可直接拖进 Chrome 扩展页）：{0}", dir)
          : t("已定位扩展文件夹：{0}", dir);
        render();
      }
    } catch (err) {
      if (modal === cur) {
        cur.error = String(err);
        render();
      }
    }
  });

  bindImChannelEvents();

  document.querySelector<HTMLInputElement>("#modal-proto-capture-checkbox")?.addEventListener("change", async (ev) => {
    const enabled = (ev.currentTarget as HTMLInputElement).checked;
    await callCommand("set_protocol_capture_enabled", { enabled });
  });
  document.querySelector("#modal-export-proto-capture-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "settings" || modal.saving) return;
    modal.saving = true;
    modal.error = undefined;
    render();
    try {
      const res = await invoke<{
        filename: string;
        savedPath: string | null;
        appDataPath: string;
        entryCount: number;
        scriptHintCount: number;
      }>("export_protocol_capture");
      if (snapshot) {
        snapshot.notice = t("已导出抓包（{0} 条请求/帧，{1} 条脚本线索）：{2}", res.entryCount, res.scriptHintCount, res.savedPath || res.appDataPath);
      }
      await setModal({ kind: "none" });
    } catch (err) {
      if (modal.kind === "settings") {
        modal.error = String(err);
      }
    } finally {
      if (modal.kind === "settings") {
        modal.saving = false;
        render();
      }
    }
  });

  document.querySelector<HTMLInputElement>("#modal-max-warm-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings") {
      const parsed = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.maxWarmDesktopViews = Number.isFinite(parsed)
        ? Math.min(24, Math.max(2, parsed))
        : 10;
    }
  });

  document.querySelectorAll<HTMLElement>("[data-max-warm-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const parsed = Number.parseInt(btn.dataset.maxWarmPreset ?? "10", 10);
      modal.maxWarmDesktopViews = Number.isFinite(parsed)
        ? Math.min(24, Math.max(2, parsed))
        : 10;
      const input = document.querySelector<HTMLInputElement>("#modal-max-warm-input");
      if (input) input.value = String(modal.maxWarmDesktopViews);
    });
  });

  document.querySelector<HTMLInputElement>("#modal-idle-reclaim-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings") {
      const parsed = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.idleReclaimMins = Number.isFinite(parsed)
        ? Math.min(180, Math.max(0, parsed))
        : 30;
    }
  });

  document.querySelectorAll<HTMLElement>("[data-idle-reclaim-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const parsed = Number.parseInt(btn.dataset.idleReclaimPreset ?? "30", 10);
      modal.idleReclaimMins = Number.isFinite(parsed)
        ? Math.min(180, Math.max(0, parsed))
        : 30;
      const input = document.querySelector<HTMLInputElement>("#modal-idle-reclaim-input");
      if (input) input.value = String(modal.idleReclaimMins);
    });
  });

  document.querySelector("#modal-batch-lightweight-on-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "settings" || currentModal.saving) return;
    currentModal.saving = true;
    render();
    try {
      await callCommand("batch_set_lightweight_chat", { enabled: true });
    } finally {
      if (modal === currentModal) {
        currentModal.saving = false;
        render();
      }
    }
  });

  document.querySelector("#modal-batch-lightweight-off-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "settings" || currentModal.saving) return;
    currentModal.saving = true;
    render();
    try {
      await callCommand("batch_set_lightweight_chat", { enabled: false });
    } finally {
      if (modal === currentModal) {
        currentModal.saving = false;
        render();
      }
    }
  });

  document.querySelector<HTMLInputElement>("#modal-sync-interval-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings") {
      const parsed = Number.parseInt((ev.currentTarget as HTMLInputElement).value, 10);
      modal.silentSyncIntervalMins = Number.isFinite(parsed)
        ? Math.min(120, Math.max(0, parsed))
        : 0;
    }
  });

  document.querySelectorAll<HTMLElement>("[data-sync-interval-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || modal.saving) return;
      const parsed = Number.parseInt(btn.dataset.syncIntervalPreset ?? "15", 10);
      modal.silentSyncIntervalMins = Number.isFinite(parsed)
        ? Math.min(120, Math.max(0, parsed))
        : 15;
      const input = document.querySelector<HTMLInputElement>("#modal-sync-interval-input");
      if (input) input.value = String(modal.silentSyncIntervalMins);
    });
  });

  document.querySelector<HTMLTextAreaElement>("#modal-cookie-import-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "add" || modal.kind === "rename") {
      modal.cookieDraft = (ev.currentTarget as HTMLTextAreaElement).value;
      if (modal.error) {
        modal.error = undefined;
        document.querySelector("#modal-error-box")?.remove();
      }
    }
  });

  document.querySelector("#modal-import-cookie-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind !== "rename" || currentModal.saving || currentModal.cookieImporting) return;
    const raw = (currentModal.cookieDraft ?? "").trim();
    if (!raw) {
      currentModal.error = t("请先粘贴要导入的 Cookie 内容");
      render();
      return;
    }
    currentModal.error = undefined;
    currentModal.saving = true;
    currentModal.cookieImporting = true;
    render();
    let imported = false;
    try {
      imported = await callCommand("import_account_cookies", {
        providerId: currentModal.account.providerId,
        uuid: currentModal.account.uuid,
        rawCookies: raw,
      });
    } finally {
      currentModal.saving = false;
      currentModal.cookieImporting = false;
      if (modal === currentModal && !imported) {
        render();
      }
    }
    if (imported && modal === currentModal) {
      await setModal({ kind: "none" });
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-toggle-group-member]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "group" || modal.saving) return;
      const pid = btn.dataset.memberProvider;
      const uuid = btn.dataset.memberUuid;
      if (!pid || !uuid) return;
      const idx = modal.selectedMembers.findIndex(
        (m) => m.providerId === pid && m.uuid === uuid
      );
      let nowChecked = false;
      if (idx >= 0) {
        modal.selectedMembers.splice(idx, 1);
        nowChecked = false;
      } else {
        if (modal.selectedMembers.length >= 30) {
          modal.error = t("单个群聊最多支持 30 个成员");
          rerenderPreservingScroll();
          return;
        }
        modal.selectedMembers.push({ providerId: pid, uuid });
        nowChecked = true;
      }
      modal.error = undefined;
      btn.classList.toggle("selected", nowChecked);
      const checkBoxEl = btn.querySelector<HTMLElement>(".group-check-box");
      if (checkBoxEl) {
        checkBoxEl.textContent = nowChecked ? "✓" : "";
      }
      const subCheckEl = btn.querySelector<HTMLElement>(".cue-subrole-check");
      if (subCheckEl) {
        subCheckEl.textContent = nowChecked ? "✓" : "+";
      }
      const hintEl = document.querySelector<HTMLElement>("#modal-group-hint");
      if (hintEl) {
        const extCount = (state.externalAgents ?? []).length;
        const eligibleCount =
          state.accounts.filter((a) => isAccountGroupEligible(state, a)).length + extCount;
        const ineligibleCount = state.accounts.length + extCount - eligibleCount;
        hintEl.textContent = formatGroupPickerHint(
          eligibleCount,
          ineligibleCount,
          modal.selectedMembers.length,
          true
        );
      }
      const confirmBtn = document.querySelector<HTMLButtonElement>("#modal-confirm-btn");
      if (confirmBtn) {
        confirmBtn.disabled = modal.selectedMembers.length === 0;
      }
      document.querySelector("#modal-error-box")?.remove();
    });
  });

  const commitKnowledgeSkillDraft = (
    kModal: Extract<ModalMode, { kind: "group-knowledge" }>
  ): boolean => {
    const name = kModal.skillNameDraft.trim();
    const desc = kModal.skillDescDraft.trim();
    const content = kModal.skillContentDraft.trim();
    if (!name || !content) {
      kModal.error = !name ? t("请填写技能名称") : t("请填写技能指令内容");
      return false;
    }
    if (kModal.editingSkillId) {
      const idx = kModal.skillsDraft.findIndex((s) => s.id === kModal.editingSkillId);
      if (idx >= 0) {
        kModal.skillsDraft[idx] = {
          ...kModal.skillsDraft[idx],
          name,
          description: desc,
          content,
        };
      }
    } else {
      if (kModal.skillsDraft.length >= 30) {
        kModal.error = t("单个群聊最多支持 30 个共享技能");
        return false;
      }
      kModal.skillsDraft.push({
        id: `skill_${Date.now()}_${kModal.skillsDraft.length}`,
        name,
        description: desc,
        content,
        enabled: true,
      });
    }
    kModal.skillNameDraft = "";
    kModal.skillDescDraft = "";
    kModal.skillContentDraft = "";
    kModal.editingSkillId = null;
    kModal.error = undefined;
    return true;
  };

  document.querySelectorAll<HTMLButtonElement>("[data-knowledge-tab]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const nextTab = btn.dataset.knowledgeTab as
        | "context"
        | "skills"
        | "roles"
        | "adapters"
        | undefined;
      if (nextTab && modal.tab !== nextTab) {
        modal.tab = nextTab;
        modal.error = undefined;
        render();
        if (nextTab === "adapters" && !modal.adaptersLoaded) {
          const currentModal = modal;
          try {
            const snap = await invoke<SiteAdaptersSnapshot>("get_site_adapters");
            if (modal === currentModal) {
              currentModal.adaptersSnap = snap;
              currentModal.adaptersJsonDraft = snap.overrideJson ?? "";
              currentModal.adaptersLoaded = true;
              render();
            }
          } catch (err) {
            if (modal === currentModal) {
              currentModal.error = String(err);
              currentModal.adaptersLoaded = true;
              render();
            }
          }
        }
      }
    });
  });

  const contextInputEl = document.querySelector<HTMLTextAreaElement>("#modal-group-context-input");
  contextInputEl?.addEventListener("input", () => {
    if (modal.kind !== "group-knowledge") return;
    modal.contextDraft = contextInputEl.value;
    const countEl = document.querySelector<HTMLElement>("#modal-group-context-count");
    if (countEl) {
      countEl.textContent = String(contextInputEl.value.length);
    }
    if (modal.error) {
      modal.error = undefined;
      document.querySelector("#modal-error-box")?.remove();
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-add-skill-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const idx = Number(btn.dataset.addSkillPreset ?? "-1");
      const preset = GROUP_SKILL_PRESETS[idx];
      if (!preset) return;
      if (modal.skillsDraft.some((s) => s.name === preset.name)) return;
      if (modal.skillsDraft.length >= 30) {
        modal.error = t("单个群聊最多支持 30 个共享技能");
        render();
        return;
      }
      modal.skillsDraft.push({
        id: `skill_${Date.now()}_${idx}`,
        name: preset.name,
        description: preset.description,
        content: preset.content,
        enabled: true,
      });
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLInputElement>("[data-toggle-skill-id]").forEach((cb) => {
    cb.addEventListener("change", () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const sid = cb.dataset.toggleSkillId;
      const target = modal.skillsDraft.find((s) => s.id === sid);
      if (target) {
        target.enabled = cb.checked;
        modal.error = undefined;
        render();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-edit-skill-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const sid = btn.dataset.editSkillId;
      const target = modal.skillsDraft.find((s) => s.id === sid);
      if (!target) return;
      modal.editingSkillId = target.id;
      modal.skillNameDraft = target.name;
      modal.skillDescDraft = target.description;
      modal.skillContentDraft = target.content;
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-delete-skill-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const sid = btn.dataset.deleteSkillId;
      modal.skillsDraft = modal.skillsDraft.filter((s) => s.id !== sid);
      if (modal.editingSkillId === sid) {
        modal.editingSkillId = null;
        modal.skillNameDraft = "";
        modal.skillDescDraft = "";
        modal.skillContentDraft = "";
      }
      modal.error = undefined;
      render();
    });
  });

  document
    .querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(
      "#modal-skill-name-input, #modal-skill-desc-input, #modal-skill-content-input"
    )
    .forEach((el) => {
      el.addEventListener("input", () => {
        if (modal.kind !== "group-knowledge") return;
        if (el.id === "modal-skill-name-input") modal.skillNameDraft = el.value;
        else if (el.id === "modal-skill-desc-input") modal.skillDescDraft = el.value;
        else modal.skillContentDraft = el.value;
        if (modal.error) {
          modal.error = undefined;
          document.querySelector("#modal-error-box")?.remove();
        }
      });
    });

  document.querySelector("#modal-skill-save-btn")?.addEventListener("click", () => {
    if (modal.kind !== "group-knowledge" || modal.saving) return;
    commitKnowledgeSkillDraft(modal);
    render();
  });

  document.querySelector("#modal-skill-cancel-edit-btn")?.addEventListener("click", () => {
    if (modal.kind !== "group-knowledge" || modal.saving) return;
    modal.editingSkillId = null;
    modal.skillNameDraft = "";
    modal.skillDescDraft = "";
    modal.skillContentDraft = "";
    modal.error = undefined;
    render();
  });

  document.querySelectorAll<HTMLInputElement>("[data-role-provider]").forEach((input) => {
    input.addEventListener("input", () => {
      if (modal.kind !== "group-knowledge") return;
      const pid = input.dataset.roleProvider;
      const uuid = input.dataset.roleUuid;
      if (!pid || !uuid) return;
      const key: AccountKey = { providerId: pid, uuid };
      const existing = modal.rolesDraft.find((r) => sameAccountKey(r.member, key));
      if (existing) {
        existing.role = input.value;
      } else {
        modal.rolesDraft.push({ member: key, role: input.value, cueAgentUid: null });
      }
      if (modal.error) {
        modal.error = undefined;
        document.querySelector("#modal-error-box")?.remove();
      }
    });
  });

  document.querySelectorAll<HTMLSelectElement>("[data-role-cue-agent-provider]").forEach((sel) => {
    sel.addEventListener("change", () => {
      if (modal.kind !== "group-knowledge") return;
      const pid = sel.dataset.roleCueAgentProvider;
      const uuid = sel.dataset.roleCueAgentUuid;
      if (!pid || !uuid) return;
      const key: AccountKey = { providerId: pid, uuid };
      const nextUid = sel.value.trim() || null;
      const existing = modal.rolesDraft.find((r) => sameAccountKey(r.member, key));
      if (existing) {
        existing.cueAgentUid = nextUid;
      } else {
        modal.rolesDraft.push({ member: key, role: "", cueAgentUid: nextUid });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-reset-thread-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "group-knowledge" || modal.saving) return;
      const providerId = btn.dataset.resetThreadProvider;
      const uuid = btn.dataset.resetThreadUuid;
      if (!providerId || !uuid) return;
      const currentModal = modal;
      currentModal.saving = true;
      currentModal.error = undefined;
      render();
      try {
        await callCommand("reset_group_thread_binding", {
          groupId: currentModal.group.id,
          member: { providerId, uuid },
        });
      } finally {
        currentModal.saving = false;
        render();
      }
    });
  });

  const adaptersJsonEl = document.querySelector<HTMLTextAreaElement>("#modal-adapters-json-input");
  adaptersJsonEl?.addEventListener("input", () => {
    if (modal.kind !== "group-knowledge") return;
    modal.adaptersJsonDraft = adaptersJsonEl.value;
    if (modal.error) {
      modal.error = undefined;
      document.querySelector("#modal-error-box")?.remove();
    }
  });

  document.querySelector("#modal-adapters-reset-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "group-knowledge" || modal.saving) return;
    const currentModal = modal;
    currentModal.saving = true;
    currentModal.error = undefined;
    render();
    try {
      const snap = await invoke<SiteAdaptersSnapshot>("reset_site_adapter_overrides");
      if (modal === currentModal) {
        currentModal.adaptersSnap = snap;
        currentModal.adaptersJsonDraft = snap.overrideJson ?? "";
      }
    } catch (err) {
      if (modal === currentModal) {
        currentModal.error = String(err);
      }
    } finally {
      currentModal.saving = false;
      render();
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-ext-kind]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const nextKind = btn.dataset.extKind as ExternalAgentKind | undefined;
      if (nextKind && modal.formKind !== nextKind) {
        modal.formKind = nextKind;
        modal.error = undefined;
        render();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-brain-tab]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "brain" || modal.saving) return;
      const next = btn.dataset.brainTab as "model" | "computer" | "mcp" | undefined;
      if (next && modal.tab !== next) {
        modal.tab = next;
        modal.error = undefined;
        rerenderPreservingScroll();
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-brain-preset-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "brain" || modal.saving) return;
      const pid = btn.dataset.brainPresetId ?? "";
      const preset = BRAIN_MODEL_PRESETS.find((p) => p.presetId === pid);
      if (!preset) return;
      if (!modal.nameDraft.trim()) modal.nameDraft = preset.name;
      modal.baseUrlDraft = preset.baseUrl;
      modal.modelDraft = preset.model;
      modal.providerPresetDraft = preset.presetId;
      modal.supportsVisionDraft = preset.supportsVision;
      modal.fetchedModels = [];
      modal.error = undefined;
      rerenderPreservingScroll();
    });
  });

  document.querySelector<HTMLSelectElement>("#brain-local-pick-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "brain") return;
    const picked = (ev.currentTarget as HTMLSelectElement).value || MOBILE_BRAIN_AGENT_ID;
    modal.localBrainIdDraft = picked;
    const found = (snapshot?.externalAgents ?? []).find((a) => a.id === picked);
    if (found) {
      modal.nameDraft = found.name;
      modal.baseUrlDraft = found.baseUrl;
      modal.apiKeyDraft = found.apiKey;
      modal.modelDraft = found.model;
      modal.providerPresetDraft = found.providerPreset ?? "";
      modal.supportsVisionDraft = Boolean(found.supportsVision);
    } else {
      modal.nameDraft = t("本机内置大脑");
      modal.baseUrlDraft = "";
      modal.apiKeyDraft = "";
      modal.modelDraft = "";
      modal.providerPresetDraft = "";
      modal.supportsVisionDraft = true;
    }
    modal.fetchedModels = [];
    modal.error = undefined;
    rerenderPreservingScroll();
  });

  document
    .querySelectorAll<HTMLInputElement>(
      "#brain-name-input, #brain-url-input, #brain-key-input, #brain-model-input"
    )
    .forEach((input) => {
      input.addEventListener("input", () => {
        if (modal.kind !== "brain") return;
        if (input.id === "brain-name-input") modal.nameDraft = input.value;
        else if (input.id === "brain-url-input") modal.baseUrlDraft = input.value;
        else if (input.id === "brain-key-input") modal.apiKeyDraft = input.value;
        else if (input.id === "brain-model-input") modal.modelDraft = input.value;
        if (modal.error) {
          modal.error = undefined;
          document.querySelector("#modal-error-box")?.remove();
        }
      });
    });

  document.querySelector("#brain-fetch-models-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "brain" || cur.saving || cur.fetchingModels) return;
    cur.fetchingModels = true;
    cur.error = undefined;
    rerenderPreservingScroll();
    try {
      const models = await invoke<string[]>("fetch_openai_models", {
        baseUrl: cur.baseUrlDraft.trim(),
        apiKey: cur.apiKeyDraft.trim(),
      });
      if (modal === cur) {
        cur.fetchedModels = models;
        if (!cur.modelDraft.trim() && models.length > 0) {
          cur.modelDraft = models[0];
        }
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      cur.fetchingModels = false;
      if (modal === cur) rerenderPreservingScroll();
    }
  });

  document.querySelector<HTMLSelectElement>("#brain-model-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "brain") return;
    const picked = (ev.currentTarget as HTMLSelectElement).value.trim();
    if (picked) {
      modal.modelDraft = picked;
      const inp = document.querySelector<HTMLInputElement>("#brain-model-input");
      if (inp) inp.value = picked;
    }
  });

  document.querySelector<HTMLInputElement>("#brain-vision-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind !== "brain") return;
    modal.supportsVisionDraft = (ev.currentTarget as HTMLInputElement).checked;
  });

  document.querySelector("#brain-open-direct-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "brain" || modal.saving) return;
    const targetBrain = getConfiguredLocalBrainAgent(state);
    const targetUuid = targetBrain?.id ?? (isMobilePlatform(state.platform) ? MOBILE_BRAIN_AGENT_ID : BUILTIN_BRAIN_AGENT_ID);
    cueStageError = "";
    viewMode = "provider";
    await setModal({ kind: "none" });
    const ok = await callCommand("switch_account", { providerId: "api", uuid: targetUuid }, null);
    if (ok && isMobilePlatform(state.platform)) {
      await setModal({ kind: "cue-auth", providerId: "api", uuid: targetUuid });
    }
  });

  document.querySelector("#brain-open-external-btn")?.addEventListener("click", () => {
    if (modal.kind !== "brain" || modal.saving) return;
    void openExternalAgentsModal();
  });

  document.querySelector("#brain-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "brain" || cur.saving) return;
    const hasModelInput = Boolean(cur.baseUrlDraft.trim() || cur.modelDraft.trim());
    if (hasModelInput && (!cur.baseUrlDraft.trim() || !cur.modelDraft.trim())) {
      cur.tab = "model";
      cur.error = t("请填写完整的 Base URL 和模型名称");
      rerenderPreservingScroll();
      return;
    }
    cur.saving = true;
    cur.error = undefined;
    rerenderPreservingScroll();
    try {
      const isDesktop = !isMobilePlatform(state.platform);
      const targetBrainId =
        cur.localBrainIdDraft?.trim() || (isDesktop ? BUILTIN_BRAIN_AGENT_ID : MOBILE_BRAIN_AGENT_ID);
      if (hasModelInput) {
        const saved = await callCommand("upsert_external_agent", {
          id: targetBrainId,
          kind: "openai_api",
          name: cur.nameDraft.trim() || (isDesktop ? t("内置大脑") : t("本机内置大脑")),
          baseUrl: cur.baseUrlDraft.trim(),
          apiKey: cur.apiKeyDraft.trim(),
          model: cur.modelDraft.trim(),
          command: "",
          args: [],
          workdir: null,
          providerPreset: cur.providerPresetDraft || null,
          supportsVision: cur.supportsVisionDraft,
          enableComputerUse: isDesktop ? cur.cuEnabledDraft : false,
        });
        if (!saved) return;
      }
      if (isDesktop) {
        const blocklist = cur.cuBlocklistDraft
          .split(/\r?\n/)
          .map((s) => s.trim())
          .filter(Boolean);
        snapshot = await invoke<ManagerSnapshot>("update_computer_use_settings", {
          settings: {
            enabled: cur.cuEnabledDraft,
            approvalMode: cur.cuApprovalModeDraft,
            maxSteps: cur.cuMaxStepsDraft,
            appBlocklist: blocklist,
            appAllowlist: snapshot?.settings.computerUse?.appAllowlist ?? [],
            allowRemoteControl: cur.cuAllowRemoteControlDraft,
            localBrainAgentId: hasModelInput ? targetBrainId : (cur.localBrainIdDraft || null),
          },
        });
      } else {
        const prevCu = snapshot?.settings.computerUse;
        snapshot = await invoke<ManagerSnapshot>("update_computer_use_settings", {
          settings: {
            enabled: prevCu?.enabled ?? false,
            approvalMode: prevCu?.approvalMode ?? "auto_gui_ask_shell",
            maxSteps: prevCu?.maxSteps ?? 0,
            appBlocklist: prevCu?.appBlocklist ?? [],
            appAllowlist: prevCu?.appAllowlist ?? [],
            allowRemoteControl: prevCu?.allowRemoteControl ?? false,
            localBrainAgentId: hasModelInput ? targetBrainId : (cur.localBrainIdDraft || null),
          },
        });
      }
      if (modal === cur) {
        await setModal({ kind: "none" });
        showInlineNotice(t("内置大脑配置已保存"));
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      cur.saving = false;
      if (modal === cur) rerenderPreservingScroll();
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-ext-preset-idx]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const idx = Number(btn.dataset.extPresetIdx ?? "-1");
      const preset = EXTERNAL_AGENT_PRESETS[idx];
      if (!preset) return;
      modal.formKind = preset.kind;
      modal.nameDraft = preset.name;
      modal.baseUrlDraft = preset.baseUrl ?? "";
      modal.modelDraft = preset.model ?? "";
      modal.commandDraft = preset.command ?? "";
      modal.argsDraft = preset.args ?? "";
      modal.providerPresetDraft = preset.presetId;
      modal.supportsVisionDraft = preset.supportsVision;
      modal.fetchedModels = [];
      modal.error = undefined;
      render();
    });
  });

  document.querySelector("#ext-agent-fetch-models-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "external-agents" || cur.saving || cur.fetchingModels) return;
    cur.fetchingModels = true;
    cur.error = undefined;
    rerenderPreservingScroll();
    try {
      const models = await invoke<string[]>("fetch_openai_models", {
        baseUrl: cur.baseUrlDraft.trim(),
        apiKey: cur.apiKeyDraft.trim(),
      });
      if (modal === cur) {
        cur.fetchedModels = models;
        if (!cur.modelDraft.trim() && models.length > 0) {
          cur.modelDraft = models[0];
        }
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      cur.fetchingModels = false;
      if (modal === cur) rerenderPreservingScroll();
    }
  });

  document.querySelector<HTMLSelectElement>("#ext-agent-model-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "external-agents") return;
    const picked = (ev.currentTarget as HTMLSelectElement).value.trim();
    if (picked) {
      modal.modelDraft = picked;
      const inp = document.querySelector<HTMLInputElement>("#ext-agent-model-input");
      if (inp) inp.value = picked;
    }
  });

  document.querySelector<HTMLInputElement>("#ext-agent-vision-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind !== "external-agents") return;
    modal.supportsVisionDraft = (ev.currentTarget as HTMLInputElement).checked;
  });

  document.querySelector<HTMLInputElement>("#ext-agent-cu-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind !== "external-agents") return;
    modal.enableComputerUseDraft = (ev.currentTarget as HTMLInputElement).checked;
  });

  document.querySelector<HTMLInputElement>("#cu-enabled-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind !== "brain") return;
    modal.cuEnabledDraft = (ev.currentTarget as HTMLInputElement).checked;
  });

  document.querySelector<HTMLInputElement>("#cu-remote-control-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind !== "brain") return;
    modal.cuAllowRemoteControlDraft = (ev.currentTarget as HTMLInputElement).checked;
  });

  document.querySelector<HTMLSelectElement>("#cu-approval-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "brain") return;
    modal.cuApprovalModeDraft = (ev.currentTarget as HTMLSelectElement).value as ComputerUseApprovalMode;
  });

  document.querySelector<HTMLInputElement>("#cu-max-steps-input")?.addEventListener("input", (ev) => {
    if (modal.kind !== "brain") return;
    const raw = (ev.currentTarget as HTMLInputElement).value.trim();
    if (!raw) {
      modal.cuMaxStepsDraft = 0;
      return;
    }
    const val = Number(raw);
    if (Number.isFinite(val)) modal.cuMaxStepsDraft = Math.max(0, Math.min(100, Math.round(val)));
  });

  document.querySelector<HTMLTextAreaElement>("#cu-blocklist-input")?.addEventListener("input", (ev) => {
    if (modal.kind !== "brain") return;
    modal.cuBlocklistDraft = (ev.currentTarget as HTMLTextAreaElement).value;
  });

  document.querySelector("#cu-refresh-perms-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "brain") return;
    try {
      const perms = await invoke<DesktopPermissionStatus>("check_desktop_control_permissions");
      if (modal === cur) {
        cur.cuPerms = perms;
        rerenderPreservingScroll();
      }
    } catch (err) {
      if (modal === cur) {
        cur.error = String(err);
        rerenderPreservingScroll();
      }
    }
  });

  document.querySelector("#cu-open-screen-perm-btn")?.addEventListener("click", () => {
    void invoke("open_desktop_permission_settings", { kind: "screen_recording" }).catch(() => {});
  });

  document.querySelector("#cu-open-ax-perm-btn")?.addEventListener("click", () => {
    void invoke("open_desktop_permission_settings", { kind: "accessibility" }).catch(() => {});
  });

  document.querySelector("#desktop-control-stop-btn")?.addEventListener("click", () => {
    void invoke("stop_desktop_control").catch(() => {});
  });

  document.querySelector<HTMLInputElement>("#mcp-local-enabled")?.addEventListener("change", (ev) => {
    if (modal.kind !== "brain") return;
    modal.localMcpEnabledDraft = (ev.currentTarget as HTMLInputElement).checked;
  });
  document.querySelector<HTMLInputElement>("#mcp-local-port")?.addEventListener("input", (ev) => {
    if (modal.kind !== "brain") return;
    const val = Number((ev.currentTarget as HTMLInputElement).value);
    if (Number.isFinite(val)) modal.localMcpPortDraft = Math.round(val);
  });
  const saveLocalMcp = async (regenerateToken: boolean) => {
    const cur = modal;
    if (cur.kind !== "brain" || cur.saving) return;
    cur.saving = true;
    cur.error = undefined;
    rerenderPreservingScroll();
    try {
      const st = await invoke<LocalMcpStatus>("update_local_mcp_server", {
        enabled: cur.localMcpEnabledDraft,
        port: Math.max(1024, Math.min(65535, cur.localMcpPortDraft || 19732)),
        regenerateToken,
      });
      if (modal === cur) {
        cur.localMcpStatus = st;
        cur.localMcpEnabledDraft = st.enabled;
        cur.localMcpPortDraft = st.port;
        showInlineNotice(regenerateToken ? t("本地 MCP 密钥已重置") : t("本地 MCP 服务配置已保存"));
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      cur.saving = false;
      if (modal === cur) rerenderPreservingScroll();
    }
  };
  document.querySelector("#mcp-local-save-btn")?.addEventListener("click", () => {
    void saveLocalMcp(false);
  });
  document.querySelector("#mcp-local-regen-btn")?.addEventListener("click", () => {
    void saveLocalMcp(true);
  });
  document.querySelector("#mcp-local-copy-cfg-btn")?.addEventListener("click", (ev) => {
    if (modal.kind !== "brain") return;
    const st = modal.localMcpStatus;
    const endpoint = st?.endpoint || `http://127.0.0.1:${modal.localMcpPortDraft || 19732}/mcp`;
    const token = st?.token || "";
    const jsonSnippet = JSON.stringify(
      {
        mcpServers: {
          "diehao-desktop": {
            type: "http",
            url: endpoint,
            headers: token ? { Authorization: `Bearer ${token}` } : {},
          },
        },
      },
      null,
      2
    );
    void copyTextWithFlash(jsonSnippet, ev.currentTarget as HTMLButtonElement);
    showInlineNotice(t("已复制 MCP 配置 JSON"));
  });

  document.querySelectorAll<HTMLButtonElement>("[data-mcp-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "brain" || modal.saving) return;
      const kind = btn.dataset.mcpPreset;
      if (kind === "playwright") {
        modal.mcpNameDraft = "Playwright";
        modal.mcpTransportDraft = "stdio";
        modal.mcpCommandDraft = "npx";
        modal.mcpArgsDraft = "-y @playwright/mcp@latest";
      } else if (kind === "filesystem") {
        modal.mcpNameDraft = "Filesystem";
        modal.mcpTransportDraft = "stdio";
        modal.mcpCommandDraft = "npx";
        modal.mcpArgsDraft = "-y @modelcontextprotocol/server-filesystem ~/Desktop";
      } else if (kind === "http") {
        modal.mcpNameDraft = "HTTP MCP";
        modal.mcpTransportDraft = "http";
        modal.mcpUrlDraft = "http://127.0.0.1:8931/mcp";
        modal.mcpTokenDraft = "";
      }
      modal.error = undefined;
      rerenderPreservingScroll();
    });
  });

  document.querySelector<HTMLSelectElement>("#mcp-srv-transport")?.addEventListener("change", (ev) => {
    if (modal.kind !== "brain") return;
    modal.mcpTransportDraft = (ev.currentTarget as HTMLSelectElement).value as McpTransportKind;
    rerenderPreservingScroll();
  });
  document
    .querySelectorAll<HTMLInputElement>("#mcp-srv-name, #mcp-srv-cmd, #mcp-srv-args, #mcp-srv-url, #mcp-srv-token")
    .forEach((inp) => {
      inp.addEventListener("input", () => {
        if (modal.kind !== "brain") return;
        if (inp.id === "mcp-srv-name") modal.mcpNameDraft = inp.value;
        else if (inp.id === "mcp-srv-cmd") modal.mcpCommandDraft = inp.value;
        else if (inp.id === "mcp-srv-args") modal.mcpArgsDraft = inp.value;
        else if (inp.id === "mcp-srv-url") modal.mcpUrlDraft = inp.value;
        else if (inp.id === "mcp-srv-token") modal.mcpTokenDraft = inp.value;
      });
    });

  document.querySelector("#mcp-srv-add-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "brain" || cur.saving) return;
    cur.saving = true;
    cur.error = undefined;
    rerenderPreservingScroll();
    try {
      const cfg: McpServerConfig = {
        id: "",
        name: cur.mcpNameDraft.trim(),
        enabled: true,
        transport: cur.mcpTransportDraft,
        command: cur.mcpCommandDraft.trim(),
        args: cur.mcpArgsDraft.trim() ? cur.mcpArgsDraft.trim().split(/\s+/) : [],
        url: cur.mcpUrlDraft.trim(),
        bearerToken: cur.mcpTokenDraft.trim(),
      };
      snapshot = await invoke<ManagerSnapshot>("upsert_mcp_server", { config: cfg });
      if (modal === cur) {
        cur.mcpNameDraft = "";
        cur.mcpCommandDraft = "";
        cur.mcpArgsDraft = "";
        cur.mcpUrlDraft = "";
        cur.mcpTokenDraft = "";
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      cur.saving = false;
      if (modal === cur) rerenderPreservingScroll();
    }
  });

  document.querySelectorAll<HTMLInputElement>("[data-mcp-toggle-id]").forEach((cb) => {
    cb.addEventListener("change", async () => {
      const cur = modal;
      if (cur.kind !== "brain" || cur.saving) return;
      const id = cb.dataset.mcpToggleId;
      const srv = state.settings.mcpServers?.find((s) => s.id === id);
      if (!srv) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("upsert_mcp_server", {
          config: { ...srv, enabled: cb.checked },
        });
        if (modal === cur) rerenderPreservingScroll();
      } catch (err) {
        if (modal === cur) {
          cur.error = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-mcp-test-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "brain") return;
      const id = btn.dataset.mcpTestId;
      const srv = state.settings.mcpServers?.find((s) => s.id === id);
      if (!srv || cur.mcpTestingId) return;
      cur.mcpTestingId = srv.id;
      cur.error = undefined;
      rerenderPreservingScroll();
      try {
        const res = await invoke<McpToolTestResult>("test_mcp_server", { config: srv });
        if (modal === cur) cur.mcpTestResults[srv.id] = res;
      } catch (err) {
        if (modal === cur) {
          cur.mcpTestResults[srv.id] = { ok: false, tools: [], error: String(err) };
        }
      } finally {
        if (modal === cur) {
          cur.mcpTestingId = null;
          rerenderPreservingScroll();
        }
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-mcp-del-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "brain" || cur.saving) return;
      const id = btn.dataset.mcpDelId;
      if (!id) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("delete_mcp_server", { id });
        if (modal === cur) rerenderPreservingScroll();
      } catch (err) {
        if (modal === cur) {
          cur.error = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-ext-direct-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const eid = btn.dataset.extDirectId;
      const ext = (state.externalAgents ?? []).find((a) => a.id === eid);
      if (!ext) return;
      const pid: ProviderId = ext.kind === "openai_api" ? "api" : "cli";
      cueStageError = "";
      viewMode = "provider";
      await setModal({ kind: "none" });
      const ok = await callCommand("switch_account", { providerId: pid, uuid: ext.id }, null);
      if (ok && isMobilePlatform(state.platform)) {
        await setModal({ kind: "cue-auth", providerId: pid, uuid: ext.id });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-edit-ext-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const eid = btn.dataset.editExtId;
      const ext = (state.externalAgents ?? []).find((a) => a.id === eid);
      if (!ext) return;
      modal.editingId = ext.id;
      modal.formKind = ext.kind;
      modal.nameDraft = ext.name;
      modal.baseUrlDraft = ext.baseUrl;
      modal.apiKeyDraft = ext.apiKey;
      modal.modelDraft = ext.model;
      modal.commandDraft = ext.command;
      modal.argsDraft = ext.args.join(" ");
      modal.workdirDraft = ext.workdir ?? "";
      modal.providerPresetDraft = ext.providerPreset ?? "";
      modal.supportsVisionDraft = Boolean(ext.supportsVision);
      modal.enableComputerUseDraft = Boolean(ext.enableComputerUse);
      modal.fetchedModels = [];
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-delete-ext-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "external-agents" || modal.saving) return;
      const eid = btn.dataset.deleteExtId;
      if (!eid) return;
      const currentModal = modal;
      currentModal.saving = true;
      currentModal.error = undefined;
      render();
      try {
        const deleted = await callCommand("delete_external_agent", { id: eid });
        if (deleted && modal === currentModal && currentModal.editingId === eid) {
          currentModal.editingId = null;
          currentModal.nameDraft = "";
          currentModal.baseUrlDraft = "";
          currentModal.apiKeyDraft = "";
          currentModal.modelDraft = "";
          currentModal.commandDraft = "";
          currentModal.argsDraft = "";
          currentModal.workdirDraft = "";
        }
      } finally {
        currentModal.saving = false;
        render();
      }
    });
  });

  document.querySelector("#ext-agent-cancel-edit-btn")?.addEventListener("click", () => {
    if (modal.kind !== "external-agents" || modal.saving) return;
    modal.editingId = null;
    modal.nameDraft = "";
    modal.baseUrlDraft = "";
    modal.apiKeyDraft = "";
    modal.modelDraft = "";
    modal.commandDraft = "";
    modal.argsDraft = "";
    modal.workdirDraft = "";
    modal.error = undefined;
    render();
  });

  document
    .querySelector<HTMLInputElement>("#modal-lightweight-toggle")
    ?.addEventListener("change", (ev) => {
      if (modal.kind !== "rename") return;
      modal.lightweightChat = (ev.target as HTMLInputElement).checked;
    });

  document
    .querySelectorAll<HTMLInputElement>(
      "#ext-agent-name-input, #ext-agent-url-input, #ext-agent-key-input, #ext-agent-model-input, #ext-agent-cmd-input, #ext-agent-args-input, #ext-agent-workdir-input"
    )
    .forEach((input) => {
      input.addEventListener("input", () => {
        if (modal.kind !== "external-agents") return;
        if (input.id === "ext-agent-name-input") modal.nameDraft = input.value;
        else if (input.id === "ext-agent-url-input") modal.baseUrlDraft = input.value;
        else if (input.id === "ext-agent-key-input") modal.apiKeyDraft = input.value;
        else if (input.id === "ext-agent-model-input") modal.modelDraft = input.value;
        else if (input.id === "ext-agent-cmd-input") modal.commandDraft = input.value;
        else if (input.id === "ext-agent-args-input") modal.argsDraft = input.value;
        else if (input.id === "ext-agent-workdir-input") modal.workdirDraft = input.value;
        if (modal.error) {
          modal.error = undefined;
          document.querySelector("#modal-error-box")?.remove();
        }
      });
    });

  document.querySelector("#ext-agent-save-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "external-agents" || modal.saving) return;
    const currentModal = modal;
    currentModal.saving = true;
    currentModal.error = undefined;
    render();
    try {
      const args = currentModal.argsDraft.trim()
        ? currentModal.argsDraft.trim().split(/\s+/)
        : [];
      const saved = await callCommand("upsert_external_agent", {
        id: currentModal.editingId,
        kind: currentModal.formKind,
        name: currentModal.nameDraft.trim(),
        baseUrl: currentModal.baseUrlDraft.trim(),
        apiKey: currentModal.apiKeyDraft.trim(),
        model: currentModal.modelDraft.trim(),
        command: currentModal.commandDraft.trim(),
        args,
        workdir: currentModal.workdirDraft.trim() || null,
        providerPreset: currentModal.providerPresetDraft || null,
        supportsVision: currentModal.supportsVisionDraft,
        enableComputerUse: currentModal.enableComputerUseDraft,
      });
      if (saved && modal === currentModal) {
        currentModal.editingId = null;
        currentModal.nameDraft = "";
        currentModal.baseUrlDraft = "";
        currentModal.apiKeyDraft = "";
        currentModal.modelDraft = "";
        currentModal.commandDraft = "";
        currentModal.argsDraft = "";
        currentModal.workdirDraft = "";
        currentModal.providerPresetDraft = "";
        currentModal.supportsVisionDraft = false;
        currentModal.enableComputerUseDraft = false;
        currentModal.fetchedModels = [];
      }
    } finally {
      currentModal.saving = false;
      render();
    }
  });

  document
    .querySelectorAll<HTMLInputElement>(
      "#modal-alias-input, #modal-proxy-input, #modal-timezone-input, #modal-shortcut-input, #modal-group-name-input"
    )
    .forEach((input) => {
      input.addEventListener("input", () => {
        if (modal.kind === "add" || modal.kind === "rename") {
          if (input.id === "modal-proxy-input") {
            modal.proxyDraft = input.value;
            modal.proxyTestResult = null;
            document.querySelector("#proxy-test-result")?.remove();
          } else if (input.id === "modal-timezone-input") {
            modal.timezoneDraft = input.value;
          } else {
            modal.draft = input.value;
          }
          if (modal.error) {
            modal.error = undefined;
            document.querySelector("#modal-error-box")?.remove();
          }
        } else if (modal.kind === "group") {
          modal.nameDraft = input.value;
          if (modal.error) {
            modal.error = undefined;
            document.querySelector("#modal-error-box")?.remove();
          }
        } else if (modal.kind === "settings") {
          modal.globalShortcut = input.value;
          if (modal.error) {
            modal.error = undefined;
            document.querySelector("#modal-error-box")?.remove();
          }
        }
      });
      input.addEventListener("keydown", async (ev) => {
        if (ev.key === "Enter" && !isImeComposingKeyEvent(ev)) {
          ev.preventDefault();
          document.querySelector<HTMLButtonElement>("#modal-confirm-btn")?.click();
        } else if (ev.key === "Escape") {
          if (
            (modal.kind === "add" ||
              modal.kind === "rename" ||
              modal.kind === "group" ||
              modal.kind === "settings") &&
            modal.saving
          ) {
            return;
          }
          ev.preventDefault();
          ev.stopPropagation();
          await setModal({ kind: "none" });
        }
      });
    });

  document.querySelector("#modal-cancel-btn")?.addEventListener("click", async () => {
    if (isModalCloseBlocked(modal)) return;
    await closeCurrentModal();
  });

  document.querySelector("#modal-confirm-btn")?.addEventListener("click", async () => {
    const currentModal = modal;
    if (currentModal.kind === "add" || currentModal.kind === "rename") {
      if (currentModal.saving) return;
      const supportsProxy = supportsAccountProxy(state.platform);
      const alias = currentModal.draft.trim();
      const proxyPoolId = supportsProxy ? currentModal.proxyPoolIdDraft.trim() : undefined;
      const proxyPoolNodeId =
        supportsProxy && proxyPoolId ? currentModal.proxyPoolNodeIdDraft.trim() : undefined;
      const proxyUrl =
        supportsProxy && !proxyPoolId ? currentModal.proxyDraft.trim() : undefined;
      const timezone = currentModal.timezoneDraft.trim();
      currentModal.error = undefined;
      currentModal.saving = true;
      render();
      let saved = false;
      try {
        const rawCookies = (currentModal.cookieDraft ?? "").trim();
        const proxyViaRelay = supportsProxy && !proxyPoolId ? Boolean(currentModal.proxyViaRelayDraft) : undefined;
        saved = currentModal.kind === "add"
          ? await callCommand("add_account", {
            providerId: currentModal.providerId,
            alias,
            proxyUrl: proxyUrl ?? "",
            timezone,
            rawCookies: rawCookies || undefined,
            proxyPoolId: proxyPoolId || undefined,
            proxyPoolNodeId: proxyPoolNodeId || undefined,
            proxyViaRelay,
          })
          : await callCommand("rename_account", {
            providerId: currentModal.account.providerId,
            uuid: currentModal.account.uuid,
            alias,
            proxyUrl: proxyUrl ?? "",
            timezone,
            proxyPoolId: supportsProxy ? proxyPoolId ?? "" : undefined,
            proxyPoolNodeId: supportsProxy ? proxyPoolNodeId ?? "" : undefined,
            proxyViaRelay,
          });
        if (
          saved &&
          currentModal.kind === "rename" &&
          (currentModal.account.providerId === "hark" ||
            currentModal.account.providerId === "muse" ||
            currentModal.account.providerId === "dot") &&
          Boolean(currentModal.lightweightChat) !== Boolean(currentModal.account.lightweightChat)
        ) {
          saved = await callCommand("set_account_lightweight_chat", {
            providerId: currentModal.account.providerId,
            uuid: currentModal.account.uuid,
            enabled: Boolean(currentModal.lightweightChat),
          });
        }
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
      }
    } else if (currentModal.kind === "settings") {
      if (currentModal.saving || currentModal.pickingDownloadDirectory) return;
      currentModal.error = undefined;
      currentModal.saving = true;
      render();
      let saved = false;
      try {
        const curBridge = snapshot?.settings.browserBridge;
        const bridgeChanged =
          Boolean(snapshot) &&
          !isMobilePlatform(snapshot!.platform) &&
          (Boolean(curBridge?.enabled) !== currentModal.bridgeEnabled ||
            (curBridge?.port ?? 17865) !== currentModal.bridgePort ||
            (curBridge?.maxAgentSteps ?? 12) !== currentModal.bridgeMaxSteps ||
            (curBridge?.requireApprovalForSensitive ?? true) !==
              currentModal.bridgeRequireApproval);
        saved = await callCommand("update_app_settings", {
          minimizeToTray: currentModal.minimizeToTray,
          globalShortcut: currentModal.globalShortcut.trim(),
          autoApprove: currentModal.autoApprove,
          isolateSameProxyKeepAlive: currentModal.isolateSameProxyKeepAlive,
          maxWarmDesktopViews: currentModal.maxWarmDesktopViews,
          idleReclaimMins: currentModal.idleReclaimMins,
          silentSyncIntervalMins: currentModal.silentSyncIntervalMins,
          enableProtocolTransport: currentModal.enableProtocolTransport,
          uiZoomPercent: currentModal.uiZoomPercent,
          replyNotificationEnabled: currentModal.replyNotificationEnabled,
          replySoundEnabled: currentModal.replySoundEnabled,
          replySoundPreset: currentModal.replySoundPreset,
          replySoundVolume: currentModal.replySoundVolume,
          replySoundCustomName: currentModal.clearReplySoundCustom
            ? null
            : currentModal.replySoundCustomName,
          replySoundCustomDataUrl: currentModal.clearReplySoundCustom
            ? null
            : currentModal.replySoundCustomDataUrl,
          clearReplySoundCustom: currentModal.clearReplySoundCustom,
          notifyOnlyWhenBackground: currentModal.notifyOnlyWhenBackground,
          downloadDirectory: !isMobilePlatform(state.platform) &&
            currentModal.downloadDirectory !== (snapshot?.settings.downloadDirectory ?? "")
            ? currentModal.downloadDirectory
            : undefined,
        });
        if (saved && bridgeChanged) {
          try {
            const bridgeRes = await invoke<BrowserBridgeUpdateResponse>(
              "update_browser_bridge_config",
              {
                enabled: currentModal.bridgeEnabled,
                port: currentModal.bridgePort,
                maxAgentSteps: currentModal.bridgeMaxSteps,
                requireApprovalForSensitive: currentModal.bridgeRequireApproval,
                regenerateToken: false,
              }
            );
            snapshot = bridgeRes.snapshot;
            currentModal.bridgeStatus = bridgeRes.status;
          } catch (bridgeErr) {
            currentModal.error = String(bridgeErr);
            saved = false;
          }
        }
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
      }
    } else if (currentModal.kind === "group") {
      if (currentModal.saving) return;
      currentModal.error = undefined;
      currentModal.saving = true;
      render();
      let saved = false;
      try {
        if (currentModal.group) {
          saved = await callCommand("update_group_chat", {
            groupId: currentModal.group.id,
            name: currentModal.nameDraft.trim(),
            members: currentModal.selectedMembers,
          });
        } else {
          viewMode = "groups";
          saved = await callCommand("create_group_chat", {
            name: currentModal.nameDraft.trim(),
            members: currentModal.selectedMembers,
          });
        }
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
      }
    } else if (currentModal.kind === "group-knowledge") {
      if (currentModal.saving) return;
      if (currentModal.tab === "adapters") {
        currentModal.saving = true;
        currentModal.error = undefined;
        render();
        let saved = false;
        try {
          const snap = await invoke<SiteAdaptersSnapshot>("save_site_adapter_overrides", {
            rawJson: currentModal.adaptersJsonDraft,
          });
          if (modal === currentModal) {
            currentModal.adaptersSnap = snap;
            currentModal.adaptersJsonDraft = snap.overrideJson ?? "";
            saved = true;
          }
        } catch (err) {
          if (modal === currentModal) {
            currentModal.error = String(err);
          }
        } finally {
          currentModal.saving = false;
          if (modal === currentModal && !saved) {
            render();
          }
        }
        if (saved && modal === currentModal) {
          await setModal({ kind: "none" });
        }
        return;
      }
      if (currentModal.skillNameDraft.trim() || currentModal.skillContentDraft.trim()) {
        if (!commitKnowledgeSkillDraft(currentModal)) {
          render();
          return;
        }
      }
      currentModal.saving = true;
      currentModal.error = undefined;
      render();
      let saved = false;
      try {
        saved = await callCommand("update_group_knowledge", {
          groupId: currentModal.group.id,
          sharedContext: currentModal.contextDraft.trim(),
          sharedSkills: currentModal.skillsDraft,
          memberRoles: currentModal.rolesDraft
            .map((r) => ({
              member: r.member,
              role: r.role.trim(),
              cueAgentUid: r.cueAgentUid || null,
            }))
            .filter((r) => r.role.length > 0 || Boolean(r.cueAgentUid)),
        });
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
      }
    } else if (currentModal.kind === "delete-group") {
      await setModal({ kind: "none" });
      await callCommand("delete_group_chat", { groupId: currentModal.group.id });
    } else if (currentModal.kind === "proxy-pool") {
      if (currentModal.saving) return;
      const lines = currentModal.proxiesDraft
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean);
      currentModal.error = undefined;
      currentModal.saving = true;
      render();
      let saved = false;
      try {
        saved = await callCommand("save_proxy_pool", {
          id: currentModal.poolId,
          name: currentModal.nameDraft.trim(),
          rawProxies: lines,
          timezone: currentModal.timezoneDraft.trim() || null,
          accountKeys: currentModal.selectedAccounts,
          subscriptionUrl: currentModal.subUrlDraft.trim() || null,
          nodeFilter: currentModal.subFilterDraft.trim() || null,
          subscriptionNodes:
            currentModal.subNodes.length > 0 ? currentModal.subNodes : null,
          bypassTun: currentModal.bypassTunDraft,
          dynamicRotating: currentModal.dynamicRotatingDraft,
          enableIpv6: currentModal.relayEnableIpv6Draft,
        });
      } finally {
        currentModal.saving = false;
        if (modal === currentModal && !saved) {
          render();
          document.querySelector("#modal-error-box")?.scrollIntoView({ block: "nearest" });
        }
      }
      if (saved && modal === currentModal) {
        await setModal({ kind: "none" });
        void refreshProxyHealth(provider.id);
      }
    } else if (currentModal.kind === "remove") {
      await setModal({ kind: "none" });
      await callCommand("remove_account", {
        providerId: currentModal.account.providerId,
        uuid: currentModal.account.uuid,
      });
    }
  });

  const openDashboardModal = async () => {
    if (modal.kind !== "none") return;
    await setModal({
      kind: "dashboard",
      providerFilter: dashboardProviderFilter,
      statusFilter: dashboardStatusFilter,
      refreshingAll: dashboardRefreshingAll,
    });
  };

  const openCustomProviderModal = async () => {
    if (modal.kind !== "none") return;
    await setModal({
      kind: "custom-provider",
      nameDraft: "",
      shortNameDraft: "",
      entryUrlDraft: "",
      allowedHostsDraft: "",
    });
  };

  const openPromptTemplatesModal = async () => {
    if (modal.kind !== "none") return;
    await setModal({
      kind: "prompt-templates",
      editingId: null,
      shortcutDraft: "",
      titleDraft: "",
      contentDraft: "",
    });
  };

  document.querySelector("#open-dashboard-btn")?.addEventListener("click", () => {
    void openDashboardModal();
  });
  document.querySelector("#open-custom-provider-btn")?.addEventListener("click", () => {
    void openCustomProviderModal();
  });
  document.querySelector("#open-prompt-templates-btn")?.addEventListener("click", () => {
    void openPromptTemplatesModal();
  });
  document.querySelector("#direct-template-btn")?.addEventListener("click", () => {
    void openPromptTemplatesModal();
  });
  document.querySelector("#group-template-btn")?.addEventListener("click", () => {
    void openPromptTemplatesModal();
  });
  document.querySelector("#direct-note-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none") return;
    void setModal({ kind: "note-picker", target: "direct", query: "" });
  });
  document.querySelector("#group-note-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none") return;
    void setModal({ kind: "note-picker", target: "group", query: "" });
  });
  document.querySelector("#open-notes-mobile-btn")?.addEventListener("click", () => {
    if (modal.kind !== "none") return;
    void setModal({ kind: "notes-mobile", query: "" });
  });
  document.querySelector("#notes-new-btn")?.addEventListener("click", () => {
    void setModal({
      kind: "note-editor",
      noteId: null,
      titleDraft: "",
      contentDraft: "",
      tagsDraft: "",
      pinnedDraft: false,
      sourceLabelDraft: null,
      previewMode: false,
    });
  });
  document.querySelectorAll<HTMLElement>("[data-open-note-id]").forEach((el) => {
    el.addEventListener("click", () => {
      const nid = el.dataset.openNoteId;
      const note = (state.notes ?? []).find((n) => n.id === nid);
      if (!note) return;
      void setModal({
        kind: "note-editor",
        noteId: note.id,
        titleDraft: note.title,
        contentDraft: note.content,
        tagsDraft: (note.tags ?? []).join(", "),
        pinnedDraft: note.pinned,
        sourceLabelDraft: note.sourceLabel ?? null,
        previewMode: true,
      });
    });
  });
  document.querySelector<HTMLInputElement>("#notes-mobile-search-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "notes-mobile") {
      modal.query = (ev.currentTarget as HTMLInputElement).value;
      render();
    }
  });
  document.querySelector<HTMLInputElement>("#note-picker-search-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "note-picker") {
      modal.query = (ev.currentTarget as HTMLInputElement).value;
      render();
    }
  });
  document.querySelectorAll<HTMLButtonElement>("[data-pick-note-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (modal.kind !== "note-picker") return;
      const note = (state.notes ?? []).find((n) => n.id === btn.dataset.pickNoteId);
      if (!note) return;
      const snippet = `[${t("笔记")}: ${note.title}]\n${note.content}`;
      if (modal.target === "group" && state.activeGroupId) {
        const cur = groupDrafts[state.activeGroupId] ?? "";
        groupDrafts[state.activeGroupId] = cur.trim() ? `${cur}\n\n${snippet}` : snippet;
      } else if (state.activeAccount) {
        const key = `${state.activeAccount.providerId}:${state.activeAccount.uuid}`;
        const cur = cueDirectDrafts[key] ?? "";
        cueDirectDrafts[key] = cur.trim() ? `${cur}\n\n${snippet}` : snippet;
      }
      await setModal({ kind: "none" });
    });
  });
  document.querySelector<HTMLInputElement>("#note-title-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "note-editor") modal.titleDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#note-tags-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "note-editor") modal.tagsDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLTextAreaElement>("#note-content-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "note-editor") {
      const val = (ev.currentTarget as HTMLTextAreaElement).value;
      modal.contentDraft = val;
      const isEmpty = !val.trim();
      const copyBtn = document.querySelector<HTMLButtonElement>("#note-copy-btn");
      if (copyBtn) copyBtn.disabled = isEmpty;
      const insertBtn = document.querySelector<HTMLButtonElement>("#note-insert-chat-btn");
      if (insertBtn) insertBtn.disabled = isEmpty;
      const pushBtn = document.querySelector<HTMLButtonElement>("#note-push-group-ctx-btn");
      if (pushBtn) pushBtn.disabled = Boolean(modal.saving) || isEmpty;
    }
  });
  document.querySelector("#note-pin-toggle-btn")?.addEventListener("click", () => {
    if (modal.kind !== "note-editor" || modal.saving) return;
    modal.pinnedDraft = !modal.pinnedDraft;
    render();
  });
  document.querySelector("#note-preview-toggle-btn")?.addEventListener("click", () => {
    if (modal.kind !== "note-editor") return;
    modal.previewMode = !modal.previewMode;
    render();
  });
  document.querySelector("#note-copy-btn")?.addEventListener("click", (ev) => {
    if (modal.kind !== "note-editor") return;
    void copyTextWithFlash(modal.contentDraft, ev.currentTarget as HTMLElement);
  });
  document.querySelector("#note-export-md-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "note-editor" || cur.saving || !cur.noteId) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      const res = await invoke<{ savedPath: string | null }>("export_note_markdown", { noteId: cur.noteId });
      if (res.savedPath) showInlineNotice(t("已导出至：{0}", res.savedPath));
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });
  document.querySelectorAll<HTMLInputElement>("[data-ai-note-access-toggle]").forEach((cb) => {
    cb.addEventListener("change", async () => {
      const enabled = cb.checked;
      try {
        snapshot = await invoke<ManagerSnapshot>("set_ai_note_access", { enabled });
        snapshot.notice = enabled
          ? t("已开启 AI 读写全局笔记本")
          : t("已关闭 AI 读写全局笔记本");
        rerenderPreservingScroll();
      } catch (err) {
        cb.checked = !enabled;
        if (snapshot) {
          snapshot.notice = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-ai-note-open]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const nid = btn.dataset.aiNoteOpen;
      if (!nid) return;
      const note = (state.notes ?? []).find((n) => n.id === nid);
      if (!note) {
        if (snapshot) {
          snapshot.notice = t("该笔记已被移除");
          rerenderPreservingScroll();
        }
        return;
      }
      void setModal({
        kind: "note-editor",
        noteId: note.id,
        titleDraft: note.title,
        contentDraft: note.content,
        tagsDraft: (note.tags ?? []).join(", "),
        pinnedDraft: note.pinned,
        sourceLabelDraft: note.sourceLabel ?? null,
        previewMode: true,
      });
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-ai-note-approve], [data-ai-note-reject]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const approve = Boolean(btn.dataset.aiNoteApprove);
      const actionId = btn.dataset.aiNoteApprove || btn.dataset.aiNoteReject;
      const scope = btn.dataset.aiNoteScope;
      const targetId = btn.dataset.aiNoteTarget;
      const msgId = btn.dataset.aiNoteMsg;
      if (!actionId || !scope || !targetId || !msgId) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("resolve_ai_note_action", {
          scope,
          targetId,
          msgId,
          actionId,
          approve,
        });
        rerenderPreservingScroll();
      } catch (err) {
        if (snapshot) {
          snapshot.notice = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-ai-note-undo]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const actionId = btn.dataset.aiNoteUndo;
      const scope = btn.dataset.aiNoteScope;
      const targetId = btn.dataset.aiNoteTarget;
      const msgId = btn.dataset.aiNoteMsg;
      if (!actionId || !scope || !targetId || !msgId) return;
      try {
        snapshot = await invoke<ManagerSnapshot>("undo_ai_note_action", {
          scope,
          targetId,
          msgId,
          actionId,
        });
        snapshot.notice = t("已撤销 AI 笔记修改");
        rerenderPreservingScroll();
      } catch (err) {
        if (snapshot) {
          snapshot.notice = String(err);
          rerenderPreservingScroll();
        }
      }
    });
  });
  document.querySelector("#note-insert-chat-btn")?.addEventListener("click", async () => {
    if (modal.kind !== "note-editor") return;
    const title = modal.titleDraft.trim() || t("笔记");
    const snippet = `[${title}]\n${modal.contentDraft.trim()}`;
    if (viewMode === "groups" && state.activeGroupId) {
      const cur = groupDrafts[state.activeGroupId] ?? "";
      groupDrafts[state.activeGroupId] = cur.trim() ? `${cur}\n\n${snippet}` : snippet;
    } else if (state.activeAccount) {
      const key = `${state.activeAccount.providerId}:${state.activeAccount.uuid}`;
      const cur = cueDirectDrafts[key] ?? "";
      cueDirectDrafts[key] = cur.trim() ? `${cur}\n\n${snippet}` : snippet;
    }
    await setModal({ kind: "none" });
  });
  document.querySelector("#note-push-group-ctx-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "note-editor" || cur.saving || !state.activeGroupId) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      const title = cur.titleDraft.trim() || t("笔记");
      const snippet = `【${title}】\n${cur.contentDraft.trim()}`.slice(0, 1800);
      snapshot = await invoke<ManagerSnapshot>("append_group_shared_context", {
        groupId: state.activeGroupId,
        snippet,
      });
      snapshot.notice = t("已写入当前群共享上下文");
      await setModal({ kind: "none" });
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });
  document.querySelector("#note-delete-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "note-editor" || cur.saving || !cur.noteId) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("delete_note", { noteId: cur.noteId });
      await setModal({ kind: "none" });
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });
  document.querySelector("#note-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "note-editor" || cur.saving) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      const tags = cur.tagsDraft
        .split(/[,，、\n]+/)
        .map((s) => s.trim())
        .filter(Boolean);
      snapshot = await invoke<ManagerSnapshot>("upsert_note", {
        id: cur.noteId,
        title: cur.titleDraft,
        content: cur.contentDraft,
        tags,
        pinned: cur.pinnedDraft,
        sourceLabel: cur.sourceLabelDraft,
      });
      await setModal({ kind: "none" });
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });

  document.querySelectorAll<HTMLElement>("[data-delete-custom-provider]").forEach((btn) => {
    btn.addEventListener("click", async (ev) => {
      ev.stopPropagation();
      const providerId = btn.dataset.deleteCustomProvider;
      if (!providerId) return;
      if (modal.kind === "custom-provider") {
        if (modal.saving) return;
        modal.saving = true;
        modal.error = undefined;
        render();
        try {
          snapshot = await invoke<ManagerSnapshot>("delete_custom_provider", { providerId });
          syncViewModeFromSnapshot(snapshot);
        } catch (err) {
          if (modal.kind === "custom-provider") modal.error = String(err);
        } finally {
          if (modal.kind === "custom-provider") {
            modal.saving = false;
            render();
          }
        }
      } else {
        await callCommand("delete_custom_provider", { providerId });
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-custom-site-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "custom-provider" || modal.saving) return;
      const idx = Number(btn.dataset.customSitePreset ?? "-1");
      const preset = CUSTOM_SITE_PRESETS[idx];
      if (!preset) return;
      modal.nameDraft = preset.name;
      modal.shortNameDraft = preset.shortName;
      modal.entryUrlDraft = preset.entryUrl;
      modal.allowedHostsDraft = preset.allowedHosts;
      modal.error = undefined;
      render();
    });
  });
  document.querySelector<HTMLInputElement>("#custom-site-name")?.addEventListener("input", (ev) => {
    if (modal.kind === "custom-provider") modal.nameDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#custom-site-short")?.addEventListener("input", (ev) => {
    if (modal.kind === "custom-provider") modal.shortNameDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#custom-site-url")?.addEventListener("input", (ev) => {
    if (modal.kind === "custom-provider") modal.entryUrlDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#custom-site-hosts")?.addEventListener("input", (ev) => {
    if (modal.kind === "custom-provider") modal.allowedHostsDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector("#custom-site-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "custom-provider" || cur.saving) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      const hosts = cur.allowedHostsDraft
        .split(/[\s,，]+/)
        .map((s) => s.trim())
        .filter(Boolean);
      snapshot = await invoke<ManagerSnapshot>("add_custom_provider", {
        name: cur.nameDraft.trim(),
        shortName: cur.shortNameDraft.trim(),
        entryUrl: cur.entryUrlDraft.trim(),
        allowedHosts: hosts,
      });
      syncViewModeFromSnapshot(snapshot);
      if (modal === cur) {
        cur.nameDraft = "";
        cur.shortNameDraft = "";
        cur.entryUrlDraft = "";
        cur.allowedHostsDraft = "";
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });

  document.querySelector<HTMLInputElement>("#tpl-shortcut-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "prompt-templates") modal.shortcutDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLInputElement>("#tpl-title-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "prompt-templates") modal.titleDraft = (ev.currentTarget as HTMLInputElement).value;
  });
  document.querySelector<HTMLTextAreaElement>("#tpl-content-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "prompt-templates") modal.contentDraft = (ev.currentTarget as HTMLTextAreaElement).value;
  });
  document.querySelector("#tpl-cancel-edit-btn")?.addEventListener("click", () => {
    if (modal.kind !== "prompt-templates" || modal.saving) return;
    modal.editingId = null;
    modal.shortcutDraft = "";
    modal.titleDraft = "";
    modal.contentDraft = "";
    modal.error = undefined;
    render();
  });
  document.querySelectorAll<HTMLButtonElement>("[data-edit-tpl-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "prompt-templates" || modal.saving) return;
      const tpl = (state.promptTemplates ?? []).find((t) => t.id === btn.dataset.editTplId);
      if (!tpl) return;
      modal.editingId = tpl.id;
      modal.shortcutDraft = tpl.shortcut;
      modal.titleDraft = tpl.title;
      modal.contentDraft = tpl.content;
      modal.error = undefined;
      render();
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-delete-tpl-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "prompt-templates" || cur.saving) return;
      const id = btn.dataset.deleteTplId;
      if (!id) return;
      cur.saving = true;
      cur.error = undefined;
      render();
      try {
        snapshot = await invoke<ManagerSnapshot>("delete_prompt_template", { id });
        if (cur.editingId === id) {
          cur.editingId = null;
          cur.shortcutDraft = "";
          cur.titleDraft = "";
          cur.contentDraft = "";
        }
      } catch (err) {
        if (modal === cur) cur.error = String(err);
      } finally {
        if (modal === cur) {
          cur.saving = false;
          render();
        }
      }
    });
  });
  document.querySelector("#tpl-save-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "prompt-templates" || cur.saving) return;
    cur.saving = true;
    cur.error = undefined;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("save_prompt_template", {
        id: cur.editingId,
        shortcut: cur.shortcutDraft.trim(),
        title: cur.titleDraft.trim(),
        content: cur.contentDraft.trim(),
      });
      if (modal === cur) {
        cur.editingId = null;
        cur.shortcutDraft = "";
        cur.titleDraft = "";
        cur.contentDraft = "";
      }
    } catch (err) {
      if (modal === cur) cur.error = String(err);
    } finally {
      if (modal === cur) {
        cur.saving = false;
        render();
      }
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-dash-status]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "dashboard") return;
      const next = btn.dataset.dashStatus as "all" | "alerts" | "available" | undefined;
      if (!next) return;
      dashboardStatusFilter = next;
      modal.statusFilter = next;
      render();
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-dash-provider]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "dashboard") return;
      const next = btn.dataset.dashProvider ?? "all";
      dashboardProviderFilter = next;
      modal.providerFilter = next;
      render();
    });
  });
  document.querySelector("#dash-refresh-all-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "dashboard" || cur.refreshingAll) return;
    dashboardRefreshingAll = true;
    cur.refreshingAll = true;
    render();
    try {
      snapshot = await invoke<ManagerSnapshot>("trigger_quota_sync");
    } catch {
    } finally {
      dashboardRefreshingAll = false;
      if (modal === cur) {
        cur.refreshingAll = false;
        render();
      }
    }
  });
  document.querySelectorAll<HTMLElement>("[data-dash-switch-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const pid = btn.dataset.dashSwitchProvider as ProviderId | undefined;
      const uuid = btn.dataset.dashSwitchUuid;
      if (!pid || !uuid) return;
      await setModal({ kind: "none" });
      viewMode = "provider";
      clearUnreadForTarget(unreadKeyForAccount(pid, uuid));
      const ok = await callCommand("switch_account", { providerId: pid, uuid });
      if (ok && isMobilePlatform(state.platform)) {
        const refreshed = snapshot?.accounts.find((a) => a.providerId === pid && a.uuid === uuid);
        if (usesNativeDirectStage(refreshed)) {
          await setModal({ kind: "cue-auth", providerId: pid, uuid });
        }
      }
    });
  });

  document.querySelectorAll<HTMLElement>("[data-jump-hit-group]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const gid = btn.dataset.jumpHitGroup;
      const msgId = btn.dataset.jumpMsgId;
      if (!gid || !msgId) return;
      pendingScrollMessageId = msgId;
      desktopSearchQuery = "";
      mobileMessagesQuery = "";
      clearUnreadForTarget(unreadKeyForGroup(gid));
      if (isMobilePlatform(state.platform)) {
        viewMode = "groups";
        mobileGroupListOpen = false;
      }
      await callCommand("select_group_chat", { groupId: gid });
    });
  });
  document.querySelectorAll<HTMLElement>("[data-jump-hit-provider]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const pid = btn.dataset.jumpHitProvider as ProviderId | undefined;
      const uuid = btn.dataset.jumpHitUuid;
      const topicId = btn.dataset.jumpHitTopic;
      const msgId = btn.dataset.jumpMsgId;
      if (!pid || !uuid || !msgId) return;
      pendingScrollMessageId = msgId;
      desktopSearchQuery = "";
      mobileMessagesQuery = "";
      clearUnreadForTarget(unreadKeyForAccount(pid, uuid));
      directTopicsOpen = false;
      if (topicId) {
        try {
          snapshot = await invoke<ManagerSnapshot>("switch_direct_chat_topic", {
            providerId: pid,
            uuid,
            topicId,
          });
        } catch {
        }
      }
      await callCommand("switch_account", { providerId: pid, uuid });
      if (isMobilePlatform(state.platform)) {
        const refreshed = snapshot?.accounts.find((a) => a.providerId === pid && a.uuid === uuid);
        const ext = (snapshot?.externalAgents ?? []).find((e) => e.id === uuid);
        if (usesNativeDirectStage(refreshed) || ext) {
          await setModal({ kind: "cue-auth", providerId: pid, uuid });
        }
      }
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-appearance-theme]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const m = btn.dataset.appearanceTheme as ThemeMode | undefined;
      if (!m || themeMode === m) return;
      themeMode = m;
      try {
        localStorage.setItem(THEME_STORAGE_KEY, themeMode);
      } catch {}
      applyTheme();
      rerenderPreservingScroll();
    });
  });
  document.querySelectorAll<HTMLButtonElement>("[data-appearance-accent]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const accent = btn.dataset.appearanceAccent;
      if (accent) updateAppearanceConfig({ accent });
    });
  });
  document.querySelector<HTMLInputElement>("#appearance-custom-accent")?.addEventListener("input", (ev) => {
    const val = (ev.currentTarget as HTMLInputElement).value;
    if (/^#[0-9a-fA-F]{6}$/.test(val)) {
      updateAppearanceConfig({ accent: val }, false);
      document.querySelectorAll<HTMLElement>("[data-appearance-accent]").forEach((el) => {
        el.classList.remove("active");
        el.textContent = "";
      });
    }
  });
  document.querySelectorAll<HTMLButtonElement>("[data-appearance-density]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const d = btn.dataset.appearanceDensity as AppearanceDensity | undefined;
      if (d) updateAppearanceConfig({ density: d });
    });
  });
  document.querySelector<HTMLInputElement>("#appearance-blur-slider")?.addEventListener("input", (ev) => {
    const val = Number((ev.currentTarget as HTMLInputElement).value);
    const valEl = document.querySelector("#appearance-blur-val");
    if (valEl) valEl.textContent = `${val}px`;
    updateAppearanceConfig({ glassBlurPx: val }, false);
  });
  document.querySelector<HTMLInputElement>("#appearance-reduce-motion")?.addEventListener("change", (ev) => {
    updateAppearanceConfig({ reduceMotion: Boolean((ev.currentTarget as HTMLInputElement).checked) }, false);
  });
  document.querySelector<HTMLInputElement>("#appearance-perf-mode")?.addEventListener("change", (ev) => {
    updateAppearanceConfig({ performanceMode: Boolean((ev.currentTarget as HTMLInputElement).checked) }, false);
  });

  document.querySelectorAll<HTMLElement>("[data-open-external]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const url = btn.dataset.openExternal;
      if (!url) return;
      await invoke("open_external_url", { url }).catch(() => {});
    });
  });

  document.querySelector<HTMLInputElement>("#cmd-palette-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "command-palette") {
      modal.query = (ev.currentTarget as HTMLInputElement).value;
      render();
    }
  });

  document.querySelectorAll<HTMLButtonElement>("[data-cmd-action]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const act = btn.dataset.cmdAction;
      const payload = btn.dataset.cmdPayload || "";
      await setModal({ kind: "none" });
      if (act === "switch-account") {
        const [pid, uuid] = payload.split("::");
        if (pid && uuid) {
          desktopTab = "chats";
          viewMode = "provider";
          syncDesktopOverlayActive();
          await callCommand("switch_account", { providerId: pid, uuid });
        }
      } else if (act === "select-group" && payload) {
        desktopTab = "chats";
        viewMode = "groups";
        syncDesktopOverlayActive();
        await callCommand("select_group_chat", { groupId: payload });
      } else if (act === "open-appearance") {
        await openSettingsModal("appearance");
      } else if (act === "cycle-theme") {
        cycleThemeMode();
      } else if (act === "open-community") {
        await openCommunityModal(false);
      } else if (act === "open-sponsor") {
        await setModal({ kind: "sponsor" });
      } else if (act && snapshot && !isMobilePlatform(snapshot.platform)) {
        const extCtx = buildDesktopExtensionContext(snapshot);
        for (const ext of getDesktopExtensions()) {
          if (await ext.handleCommandAction?.(act, payload, extCtx)) {
            break;
          }
        }
      }
    });
  });

  if (!isMobilePlatform(state.platform)) {
    const extCtx = buildDesktopExtensionContext(state);
    for (const ext of getDesktopExtensions()) {
      ext.bindEvents?.(extCtx);
    }
  }

  bindChatMessageScrollTracking();
}

function groupModalVisualSignature(s: ManagerSnapshot): string {
  return JSON.stringify({
    selectedProviderId: s.selectedProviderId,
    activeGroupId: s.activeGroupId,
    notice: s.notice,
    conflicts: s.conflicts,
    providers: s.providers.map((p) => [p.id, p.enabled, p.shortName]),
    accounts: s.accounts.map((a) => [
      a.providerId,
      a.uuid,
      a.alias,
      a.authState,
      a.avatarUrl,
      a.cookieExpiresAtMs,
      a.cookieSessionOnly,
    ]),
    accountErrors: s.accountErrors,
    externalAgents: (s.externalAgents ?? []).map((e) => [
      e.id,
      e.kind,
      e.name,
      e.model,
      e.command,
    ]),
    groupChats: s.groupChats.map((g) => {
      const lastMsg = g.messages[g.messages.length - 1];
      return [
        g.id,
        g.name,
        g.members.length,
        g.messages.length,
        lastMsg ? [lastMsg.id, lastMsg.status, lastMsg.content.length] : null,
      ];
    }),
  });
}

async function bootstrap(): Promise<void> {
  document.addEventListener(
    "compositionstart",
    () => {
      imeComposing = true;
    },
    true
  );
  const finishComposition = (): void => {
    if (!imeComposing) return;
    imeComposing = false;
    lastCompositionEndMs = Date.now();
    if (pendingRenderAfterComposition) {
      pendingRenderAfterComposition = false;
      queueMicrotask(() => render());
    }
  };
  document.addEventListener("compositionend", finishComposition, true);
  document.addEventListener("focusout", finishComposition, true);

  await listen<[string, string, string]>("manager-stream-text", ({ payload: [key, id, content] }) => {
    if (!snapshot) return;
    const group = snapshot.groupChats.find((entry) => `group:${entry.id}` === key);
    const chat = group ? undefined : snapshot.cueDirectChats?.find(
      (entry) => `direct:${entry.providerId ?? "cue"}:${entry.accountUuid}` === key
    );
    const message = (group ?? chat)?.messages.find((entry) => entry.id === id)
      ?? chat?.archivedTopics?.flatMap((topic) => topic.messages).find((entry) => entry.id === id);
    if (!message || message.status !== "streaming") return;
    message.content = content;
    const container = document.querySelector<HTMLElement>(`.group-messages[data-chat-scroll-key="${CSS.escape(key)}"]`);
    if (!container) return;
    const body = container.querySelector<HTMLElement>(`.group-msg[data-msg-id="${CSS.escape(id)}"] .group-msg-text`);
    if (!body || (group ? groupSearchQuery : directSearchQuery)) {
      if (imeComposing) pendingRenderAfterComposition = true;
      else rerenderPreservingScroll();
      return;
    }
    const atBottom = chatScrollStates[key]?.atBottom ?? true;
    body.innerHTML = renderMessageTextWithMentions(content, group ? computeGroupMemberAliasesForRender(snapshot, group) : []);
    if (atBottom) setChatScrollTopProgrammatically(container, container.scrollHeight, true);
  }, { target: "manager" });

  await listen<ManagerSnapshot>("manager-state-changed", (event) => {
    const prevSnapshot = snapshot;
    const nextSnapshot = event.payload;
    if (imeComposing) {
      const ae = document.activeElement;
      if (!ae || (ae.tagName !== "INPUT" && ae.tagName !== "TEXTAREA")) {
        imeComposing = false;
        pendingRenderAfterComposition = false;
      }
    }
    if (
      modal.kind === "group" &&
      !modal.saving &&
      prevSnapshot &&
      groupModalVisualSignature(prevSnapshot) === groupModalVisualSignature(nextSnapshot)
    ) {
      snapshot = nextSnapshot;
      syncViewModeFromSnapshot(snapshot);
      if (snapshot.activeAccount || !snapshot.switchingAccount) {
        optimisticSwitching = null;
      }
      return;
    }
    if (imeComposing) {
      snapshot = nextSnapshot;
      syncViewModeFromSnapshot(snapshot);
      if (snapshot.activeAccount || !snapshot.switchingAccount) {
        optimisticSwitching = null;
      }
      pendingRenderAfterComposition = true;
      return;
    }
    if (
      modal.kind === "none" &&
      document.activeElement?.id === "group-chat-input" &&
      viewMode === "groups" &&
      prevSnapshot &&
      prevSnapshot.activeGroupId &&
      prevSnapshot.activeGroupId === nextSnapshot.activeGroupId
    ) {
      const prevGroup = prevSnapshot.groupChats.find((g) => g.id === prevSnapshot.activeGroupId);
      const nextGroup = nextSnapshot.groupChats.find((g) => g.id === nextSnapshot.activeGroupId);
      const groupMetaSame =
        prevGroup &&
        nextGroup &&
        prevGroup.name === nextGroup.name &&
        prevGroup.members.length === nextGroup.members.length &&
        (prevGroup.workflowMode ?? "parallel") === (nextGroup.workflowMode ?? "parallel") &&
        (prevGroup.maxRelayHops ?? 2) === (nextGroup.maxRelayHops ?? 2) &&
        (prevGroup.crossMemberContext !== false) === (nextGroup.crossMemberContext !== false);
      const msgContainer = nextGroup
        ? document.querySelector<HTMLElement>(
            `.group-messages[data-chat-scroll-key="group:${CSS.escape(nextGroup.id)}"]`
          )
        : null;
      if (groupMetaSame && nextGroup && msgContainer) {
        saveScrollPosition();
        snapshot = nextSnapshot;
        syncViewModeFromSnapshot(snapshot);
        if (snapshot.activeAccount || !snapshot.switchingAccount) {
          optimisticSwitching = null;
        }
        const memberAliases = computeGroupMemberAliasesForRender(snapshot, nextGroup);
        msgContainer.innerHTML = renderGroupMessagesHtml(snapshot, nextGroup, memberAliases);
        bindGroupMessageRegionEvents(snapshot, msgContainer);
        bindChatMessageScrollTracking();
        restoreScrollPosition();
        pendingFullRenderAfterBlur = true;
        return;
      }
    }
    saveScrollPosition();
    snapshot = nextSnapshot;
    syncAndroidDocumentZoom(clampUiZoomPercent(snapshot.settings.uiZoomPercent));
    syncViewModeFromSnapshot(snapshot);
    if (snapshot.activeAccount || !snapshot.switchingAccount) {
      optimisticSwitching = null;
    }
    render();
    restoreScrollPosition();
  });

  await listen<DownloadNoticeEvent>("download-event", (event) => {
    downloadToast = event.payload;
    clearDownloadToastTimer();
    rerenderPreservingScroll();
    scheduleDownloadToastDismiss();
  });

  const navigateNotificationTarget = async (target: NotificationClickTarget) => {
    if (!target) return;
    if (modal.kind !== "none") {
      await setModal({ kind: "none" });
    }
    if (target.kind === "group" && target.groupId) {
      clearUnreadForTarget(unreadKeyForGroup(target.groupId));
      viewMode = "groups";
      if (snapshot && isMobilePlatform(snapshot.platform)) {
        mobileTab = "messages";
        mobileGroupListOpen = false;
      } else {
        desktopTab = "chats";
      }
      forceChatScrollBottomKeys.add(`group:${target.groupId}`);
      await callCommand("select_group_chat", { groupId: target.groupId });
      return;
    }
    if ((target.kind === "direct" || target.kind === "alert") && target.providerId && target.accountUuid) {
      const pid = target.providerId as ProviderId;
      clearUnreadForTarget(unreadKeyForAccount(pid, target.accountUuid));
      viewMode = "provider";
      directTopicsOpen = false;
      if (snapshot && !isMobilePlatform(snapshot.platform)) {
        desktopTab = "chats";
        syncDesktopOverlayActive();
      }
      const ok = await callCommand("switch_account", {
        providerId: pid,
        uuid: target.accountUuid,
      });
      if (ok && snapshot && isMobilePlatform(snapshot.platform)) {
        const refreshed = snapshot.accounts.find(
          (a) => a.providerId === pid && a.uuid === target.accountUuid
        );
        const ext = (snapshot.externalAgents ?? []).find((e) => e.id === target.accountUuid);
        if (usesNativeDirectStage(refreshed) || ext) {
          await setModal({ kind: "cue-auth", providerId: pid, uuid: target.accountUuid });
        }
      }
    }
  };

  await listen<NotificationClickTarget>("notification-open-target", (event) => {
    void navigateNotificationTarget(event.payload);
  });

  await listen<AiReplyNotificationPayload>("ai-reply-notify", (event) => {
    const p = event.payload;
    const isFocused = Boolean(p.windowFocused) || document.hasFocus();
    const viewingSameGroup = Boolean(
      snapshot &&
        p.kind === "group" &&
        p.groupId &&
        viewMode === "groups" &&
        snapshot.activeGroupId === p.groupId &&
        (!isMobilePlatform(snapshot.platform) || !mobileGroupListOpen)
    );
    const viewingSameDirect = Boolean(
      snapshot &&
        p.kind === "direct" &&
        p.providerId &&
        p.accountUuid &&
        viewMode === "provider" &&
        snapshot.activeAccount?.providerId === p.providerId &&
        snapshot.activeAccount?.uuid === p.accountUuid &&
        (!isMobilePlatform(snapshot.platform) || modal.kind === "cue-auth")
    );
    if (p.kind !== "test") {
      const shouldAddUnread =
        p.kind === "group"
          ? !(isFocused && viewingSameGroup)
          : p.kind === "direct"
            ? !(isFocused && viewingSameDirect)
            : false;
      if (shouldAddUnread) {
        if (p.kind === "group" && p.groupId) {
          incrementUnreadForTarget(unreadKeyForGroup(p.groupId));
          rerenderPreservingScroll();
        } else if (p.kind === "direct" && p.providerId && p.accountUuid) {
          incrementUnreadForTarget(unreadKeyForAccount(p.providerId, p.accountUuid));
          rerenderPreservingScroll();
        }
      }
    }
    if (p.kind !== "test" && p.onlyWhenBackground && isFocused && (viewingSameGroup || viewingSameDirect)) {
      return;
    }
    if (p.playSound) {
      playReplyNotificationSound(p.kind === "test");
    }
  });

  await listen<DesktopControlProgressPayload>("desktop-control-progress", (event) => {
    const evt = event.payload;
    desktopControlProgress = evt.active ? evt : null;
    const existing = document.querySelector<HTMLElement>("#desktop-control-bar");
    if (evt.active) {
      if (existing) {
        const textEl = existing.querySelector<HTMLElement>(".desktop-control-text");
        if (textEl) {
          const label = formatDesktopControlLabel(evt);
          textEl.textContent = label;
          textEl.title = label;
        }
      } else {
        rerenderPreservingScroll();
      }
    } else if (existing) {
      existing.remove();
    }
  });

  await listen<UpdateProgressEvent>("update-progress", (event) => {
    const evt = event.payload;
    updateState.progress = evt;
    if (evt.stage === "error") {
      updateState.error = evt.message;
    }
    if (modal.kind !== "update") {
      return;
    }
    const barEl = document.querySelector<HTMLElement>("#update-progress-bar");
    const textEl = document.querySelector<HTMLElement>("#update-progress-text");
    const pctEl = document.querySelector<HTMLElement>("#update-progress-pct");
    if (barEl && textEl && pctEl && lastRenderedUpdateStage === evt.stage && evt.stage !== "error") {
      textEl.textContent = tBackend(evt.message);
      pctEl.textContent = formatProgressSummary(evt);
      if (evt.percent === null) {
        barEl.classList.add("indeterminate");
        barEl.style.width = "";
      } else {
        barEl.classList.remove("indeterminate");
        barEl.style.width = `${Math.max(0, Math.min(100, evt.percent))}%`;
      }
      return;
    }
    lastRenderedUpdateStage = evt.stage;
    rerenderPreservingScroll();
  });

  document.addEventListener("click", (ev) => {
    const target = ev.target as HTMLElement | null;
    const historyButton = target?.closest<HTMLButtonElement>("button[data-history-owner]");
    if (historyButton) {
      void loadHistory(historyButton);
      return;
    }
    const anchor = target?.closest<HTMLAnchorElement>("a.md-link[href], a.group-media-file[href], a.group-media-img-link[href], .group-media-doc-ops a[href], .modal-footer a.btn[href]");
    if (!anchor) return;
    const href = anchor.getAttribute("href") ?? "";
    if (/^https?:\/\//i.test(href)) {
      ev.preventDefault();
      void invoke("open_external_url", { url: href });
    }
  });

  window.addEventListener("keydown", async (ev) => {
    if (
      snapshot &&
      !isMobilePlatform(snapshot.platform) &&
      (ev.metaKey || ev.ctrlKey) &&
      !ev.altKey
    ) {
      if (!ev.shiftKey && ev.key.toLowerCase() === "k") {
        ev.preventDefault();
        if (modal.kind === "command-palette") {
          await setModal({ kind: "none" });
        } else {
          await setModal({ kind: "command-palette", query: "" });
          document.querySelector<HTMLInputElement>("#cmd-palette-input")?.focus();
        }
        return;
      }
      const isZoomIn =
        ev.key === "=" || ev.key === "+" || ev.code === "Equal" || ev.code === "NumpadAdd";
      const isZoomOut =
        ev.key === "-" || ev.key === "_" || ev.code === "Minus" || ev.code === "NumpadSubtract";
      const isZoomReset = ev.key === "0" || ev.code === "Digit0" || ev.code === "Numpad0";
      if ((isZoomIn || isZoomOut || isZoomReset) && (!ev.shiftKey || isZoomIn)) {
        ev.preventDefault();
        const baseZoom =
          modal.kind === "settings"
            ? modal.uiZoomPercent
            : clampUiZoomPercent(snapshot.settings.uiZoomPercent);
        const nextZoom = isZoomReset
          ? 100
          : clampUiZoomPercent(baseZoom + (isZoomIn ? UI_ZOOM_STEP : -UI_ZOOM_STEP));
        if (modal.kind === "settings") {
          modal.uiZoomPercent = nextZoom;
          const slider = document.querySelector<HTMLInputElement>("#modal-ui-zoom-slider");
          if (slider) slider.value = String(nextZoom);
          const pctEl = document.querySelector("#modal-ui-zoom-pct");
          if (pctEl) pctEl.textContent = `${nextZoom}%`;
          document.querySelectorAll<HTMLButtonElement>("[data-ui-zoom-preset]").forEach((btn) => {
            btn.classList.toggle("active", Number(btn.dataset.uiZoomPreset) === nextZoom);
          });
        }
        void applyFrontendUiZoom(nextZoom, true);
        return;
      }
    }
    if (modal.kind !== "none") {
      if (
        ev.key === "Escape" &&
        !(modal.kind === "add" && modal.saving) &&
        !(modal.kind === "rename" && modal.saving) &&
        !(modal.kind === "group" && modal.saving) &&
        !(modal.kind === "group-knowledge" && modal.saving) &&
        !(modal.kind === "brain" && modal.saving) &&
        !(modal.kind === "external-agents" && modal.saving) &&
        !(modal.kind === "custom-provider" && modal.saving) &&
        !(modal.kind === "prompt-templates" && modal.saving) &&
        !(modal.kind === "note-editor" && modal.saving) &&
        !(
          modal.kind === "settings" &&
          (modal.saving || modal.bridgeSaving || modal.imSaving)
        ) &&
        !(
          modal.kind === "sync" &&
          (modal.lanShareBusy ||
            modal.lanPullBusy ||
            modal.lanScanBusy ||
            modal.webdavAutoSaving ||
            modal.fileExportBusy ||
            modal.fileImportBusy)
        ) &&
        !(modal.kind === "update" && updateState.installing)
      ) {
        ev.preventDefault();
        await closeCurrentModal();
      }
      return;
    }
    if (ev.key === "Escape" && closeActiveExtensionModal()) {
      ev.preventDefault();
      syncDesktopOverlayActive();
      rerenderPreservingScroll();
      return;
    }
    const target = ev.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.isContentEditable)
    ) {
      return;
    }
    if ((ev.metaKey || ev.ctrlKey) && !ev.shiftKey && !ev.altKey) {
      const digit = parseInt(ev.key, 10);
      if (!isNaN(digit) && digit >= 1 && digit <= 9) {
        ev.preventDefault();
        if (!snapshot) return;
        const providerAccounts = snapshot.accounts.filter(
          (a) => a.providerId === snapshot!.selectedProviderId
        );
        const targetAcc = providerAccounts[digit - 1];
        if (targetAcc && !isSameKey(snapshot.activeAccount, targetAcc)) {
          const alreadyWarm = snapshot.warmAccounts.some(
            (k) =>
              k.providerId === targetAcc.providerId && k.uuid === targetAcc.uuid
          );
          await callCommand(
            "switch_account",
            { providerId: targetAcc.providerId, uuid: targetAcc.uuid },
            alreadyWarm ? null : { providerId: targetAcc.providerId, uuid: targetAcc.uuid }
          );
        }
        return;
      }
      if (
        ev.key === "ArrowUp" ||
        ev.key === "ArrowDown" ||
        ev.key === "[" ||
        ev.key === "]"
      ) {
        ev.preventDefault();
        if (!snapshot) return;
        const providerAccounts = snapshot.accounts.filter(
          (a) => a.providerId === snapshot!.selectedProviderId
        );
        if (providerAccounts.length <= 1) return;
        const curIdx = providerAccounts.findIndex((a) =>
          isSameKey(snapshot!.activeAccount, a)
        );
        const delta = ev.key === "ArrowUp" || ev.key === "[" ? -1 : 1;
        const nextIdx =
          (curIdx + delta + providerAccounts.length) % providerAccounts.length;
        const targetAcc = providerAccounts[nextIdx];
        if (targetAcc && !isSameKey(snapshot.activeAccount, targetAcc)) {
          const alreadyWarm = snapshot.warmAccounts.some(
            (k) =>
              k.providerId === targetAcc.providerId && k.uuid === targetAcc.uuid
          );
          await callCommand(
            "switch_account",
            { providerId: targetAcc.providerId, uuid: targetAcc.uuid },
            alreadyWarm ? null : { providerId: targetAcc.providerId, uuid: targetAcc.uuid }
          );
        }
      }
    }
  });

  try {
    snapshot = await invoke<ManagerSnapshot>("get_manager_state");
  } catch (error) {
    const root = document.getElementById("app");
    const errText = String(error);
    if (root) {
      root.innerHTML = `
        <div style="min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px;box-sizing:border-box;">
          <div style="max-width:520px;width:100%;background:var(--wx-panel-bg,#fff);border:1px solid var(--wx-border,rgba(0,0,0,0.12));border-radius:14px;padding:22px 24px;box-shadow:0 12px 32px rgba(0,0,0,0.08);">
            <div style="font-size:16px;font-weight:700;margin-bottom:8px;">${tHtml("本地账号数据加载失败")}</div>
            <div style="font-size:12.5px;color:var(--wx-text-sub,#666);line-height:1.55;margin-bottom:12px;">
              ${tHtml("为防止数据被覆盖，应用已停止写入并保留原有 accounts.db / accounts.json.bak 文件。请确认没有其他进程占用或检查磁盘权限后重试。")}
            </div>
            <pre style="margin:0 0 14px;padding:10px 12px;border-radius:8px;background:rgba(220,38,38,0.08);color:#b91c1c;font-size:12px;white-space:pre-wrap;word-break:break-word;">${escapeHtml(errText)}</pre>
            <div style="display:flex;gap:8px;justify-content:flex-end;">
              <button id="boot-copy-err-btn" class="btn" type="button">${tHtml("复制错误信息")}</button>
              <button id="boot-retry-btn" class="btn primary" type="button">${tHtml("重试加载")}</button>
            </div>
          </div>
        </div>
      `;
      document.getElementById("boot-retry-btn")?.addEventListener("click", () => {
        window.location.reload();
      });
      document.getElementById("boot-copy-err-btn")?.addEventListener("click", () => {
        void navigator.clipboard?.writeText(errText);
      });
    }
    return;
  }
  document.documentElement.dataset.platform = snapshot.platform;
  syncAndroidDocumentZoom(clampUiZoomPercent(snapshot.settings.uiZoomPercent));
  applyTheme();
  applyAppearance();
  await syncNativeLanguage();
  syncViewModeFromSnapshot(snapshot);
  if (isMobilePlatform(snapshot.platform)) {
    const syncIosViewport = () => {
      const vv = window.visualViewport;
      if (!vv) return;
      const activeEl = document.activeElement as HTMLElement | null;
      const hasEditableFocus = Boolean(
        activeEl &&
          (activeEl.tagName === "INPUT" ||
            activeEl.tagName === "TEXTAREA" ||
            activeEl.isContentEditable)
      );
      const keyboardVisible = hasEditableFocus && vv.height < window.innerHeight - 150;
      if (keyboardVisible) {
        document.documentElement.classList.add("ios-kb-open");
        document.documentElement.style.setProperty("--ios-vv-height", `${Math.round(vv.height)}px`);
        document.documentElement.style.setProperty(
          "--ios-vv-top",
          `${Math.max(0, Math.round(vv.offsetTop))}px`
        );
      } else {
        document.documentElement.classList.remove("ios-kb-open");
        document.documentElement.style.removeProperty("--ios-vv-height");
        document.documentElement.style.removeProperty("--ios-vv-top");
      }
    };
    const handleRotateOrResize = () => {
      window.scrollTo(0, 0);
      syncIosViewport();
    };
    syncIosViewport();
    window.visualViewport?.addEventListener("resize", syncIosViewport);
    window.visualViewport?.addEventListener("scroll", syncIosViewport);
    window.addEventListener("resize", handleRotateOrResize);
    window.addEventListener("pageshow", handleRotateOrResize);
    window.addEventListener("orientationchange", () => {
      handleRotateOrResize();
      window.setTimeout(handleRotateOrResize, 120);
      window.setTimeout(handleRotateOrResize, 350);
    });
    document.addEventListener("focusin", () => {
      window.setTimeout(syncIosViewport, 80);
    });
    document.addEventListener("focusout", () => {
      window.setTimeout(handleRotateOrResize, 60);
    });
  }
  clearUnreadForActiveSelection(snapshot);
  if (!isMobilePlatform(snapshot.platform)) {
    for (const ext of getDesktopExtensions()) {
      ext.init?.({
        rerender: rerenderPreservingScroll,
        syncOverlay: syncDesktopOverlayActive,
      });
    }
  }
  render();
  syncDesktopLeftPaneWidthToBackend(true);
  scheduleDesktopLayoutSyncAfterZoom();
  let lastDesktopDrawerEligible = canShowDesktopDrawer();
  let lastDockCapacity = Math.floor((computeDockNavAvailableHeight() + 6) / 48);
  const handleDesktopLayoutChange = () => {
    if (!snapshot || isMobilePlatform(snapshot.platform)) return;
    const nextEligible = canShowDesktopDrawer();
    const nextDockCapacity = Math.floor((computeDockNavAvailableHeight() + 6) / 48);
    if (nextEligible !== lastDesktopDrawerEligible || nextDockCapacity !== lastDockCapacity) {
      lastDesktopDrawerEligible = nextEligible;
      lastDockCapacity = nextDockCapacity;
      rerenderPreservingScroll();
    } else {
      applyDesktopSidebarDom(false);
    }
    syncDesktopLeftPaneWidthToBackend(false);
  };
  window.addEventListener("resize", handleDesktopLayoutChange);
  window.visualViewport?.addEventListener("resize", handleDesktopLayoutChange);
  requestAnimationFrame(handleDesktopLayoutChange);
  void refreshProxyHealth(snapshot.selectedProviderId);
  setTimeout(() => {
    void runCheckForUpdates(true);
  }, 3000);
  window.setInterval(() => {
    void maybeAutoCheckForUpdates();
  }, 30 * 60 * 1000);
  window.addEventListener("focus", () => {
    if (clearUnreadForActiveSelection(snapshot)) {
      rerenderPreservingScroll();
    }
    void maybeAutoCheckForUpdates();
  });
  window.addEventListener("blur", () => {
    hideQuotaHoverPopover();
  });
  document.addEventListener("mousedown", () => {
    hideQuotaHoverPopover();
  });
  document.addEventListener(
    "scroll",
    (ev) => {
      if (!activeQuotaHoverKey || Date.now() < suppressQuotaScrollHideUntil) return;
      const target = ev.target as HTMLElement | null;
      if (target && target.closest?.(".wx-list-scroll, .account-list")) {
        hideQuotaHoverPopover();
      }
    },
    true
  );
  document.addEventListener("mouseover", (ev) => {
    if (!snapshot || isMobilePlatform(snapshot.platform)) return;
    const strip = (ev.target as HTMLElement | null)?.closest<HTMLElement>(
      "[data-quota-hover-provider][data-quota-hover-uuid]"
    );
    if (!strip) return;
    showQuotaHoverPopover(strip);
  });
  document.addEventListener("mouseout", (ev) => {
    if (!activeQuotaHoverKey) return;
    const strip = (ev.target as HTMLElement | null)?.closest<HTMLElement>(
      "[data-quota-hover-provider][data-quota-hover-uuid]"
    );
    if (!strip || !strip.isConnected) return;
    const rel = ev.relatedTarget as HTMLElement | null;
    if (rel && strip.contains(rel)) return;
    hideQuotaHoverPopover();
  });

  window.addEventListener("online", () => {
    void maybeAutoCheckForUpdates();
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") {
      if (clearUnreadForActiveSelection(snapshot)) {
        rerenderPreservingScroll();
      }
      void maybeAutoCheckForUpdates();
    }
  });
}

let imQrPollSeq = 0;
let imStatusPollTimer: number | null = null;

function stopImStatusPolling(): void {
  if (imStatusPollTimer !== null) {
    window.clearInterval(imStatusPollTimer);
    imStatusPollTimer = null;
  }
}

function startImStatusPolling(targetModal: Extract<ModalMode, { kind: "settings" }>): void {
  stopImStatusPolling();
  imStatusPollTimer = window.setInterval(() => {
    if (modal !== targetModal || modal.kind !== "settings" || isMobilePlatform(snapshot?.platform ?? "")) {
      stopImStatusPolling();
      return;
    }
    if (modal.tab !== "integrations") return;
    void invoke<ImChannelRuntimeStatus[]>("get_im_channel_statuses")
      .then((list) => {
        if (modal !== targetModal || modal.kind !== "settings" || modal.tab !== "integrations") return;
        if (JSON.stringify(list) !== JSON.stringify(targetModal.imStatuses ?? [])) {
          targetModal.imStatuses = list;
          render();
        }
      })
      .catch(() => {});
    void invoke<DispatchBridgeStatus>("get_dispatch_status")
      .then((st) => {
        if (modal !== targetModal || modal.kind !== "settings" || modal.tab !== "integrations") return;
        const strip = (v: DispatchBridgeStatus | null | undefined) =>
          JSON.stringify(v ? { ...v, lastPollAtMs: null } : null);
        if (strip(st) !== strip(targetModal.dispatchStatus)) {
          targetModal.dispatchStatus = st;
          render();
        }
      })
      .catch(() => {});
  }, 2000);
}

function parseWhitelistInput(raw: string): string[] {
  return Array.from(
    new Set(
      raw
        .split(/[\n,，]+/)
        .map((s) => s.trim())
        .filter(Boolean)
    )
  );
}

function createDraftImChannel(kind: ImChannelKind, state: ManagerSnapshot): ImChannelConfig {
  const firstGroup = state.groupChats[0];
  const firstAcc = state.accounts.find((a) => a.authState === "authenticated") ?? state.accounts[0];
  const firstExt = state.externalAgents[0];
  const fallbackAcc: AccountKey | null = firstAcc
    ? { providerId: firstAcc.providerId, uuid: firstAcc.uuid }
    : firstExt
    ? { providerId: firstExt.kind === "openai_api" ? "api" : "cli", uuid: firstExt.id }
    : null;
  return {
    id: "",
    name: kind === "wechat_ilink" ? t("微信 iLink 助手") : t("QQ 机器人"),
    kind,
    enabled: false,
    targetKind: firstGroup ? "group" : "direct",
    targetGroupId: firstGroup?.id ?? null,
    targetAccount: fallbackAcc,
    replyMode: "summary",
    allowAllSenders: false,
    allowedSenders: [],
    wechatBaseUrl: "https://ilinkai.weixin.qq.com",
    wechatBotToken: "",
    wechatBotId: "",
    wechatUserId: "",
    wechatUpdatesBuf: "",
    qqAppId: "",
    qqClientSecret: "",
    qqSandbox: false,
  };
}

function renderImChannelsSettingsCard(
  m: Extract<ModalMode, { kind: "settings" }>,
  state: ManagerSnapshot
): string {
  const channels = state.settings.imChannels ?? [];
  const statusMap = new Map<string, ImChannelRuntimeStatus>();
  for (const st of m.imStatuses ?? []) {
    statusMap.set(st.id, st);
  }
  const saving = Boolean(m.saving) || Boolean(m.imSaving);

  const directOptions: { val: string; label: string }[] = [];
  for (const acc of state.accounts) {
    const prov = state.providers.find((p) => p.id === acc.providerId);
    const pname = prov ? localizeProviderShortName(prov) : acc.providerId;
    directOptions.push({
      val: `${acc.providerId}::${acc.uuid}`,
      label: `${pname} · ${localizeAccountAlias(acc.alias)}`,
    });
  }
  for (const ext of state.externalAgents) {
    const pid = ext.kind === "openai_api" ? "api" : "cli";
    directOptions.push({
      val: `${pid}::${ext.id}`,
      label: `${ext.kind === "openai_api" ? "API" : "CLI"} · ${ext.name}`,
    });
  }

  const listHtml = channels.length
    ? `<div class="im-channel-list">
        ${channels
          .map((ch) => {
            const st = statusMap.get(ch.id);
            const pillCls = st?.connected ? "ok" : st?.lastError ? "err" : "";
            const pillTxt = st?.stateLabel || (ch.enabled ? t("正在运行") : t("已停用"));
            const kindLbl = ch.kind === "wechat_ilink" ? t("微信 iLink") : t("QQ 机器人");
            let targetDesc = t("绑定：未选择目标");
            if (ch.targetKind === "group" && ch.targetGroupId) {
              const g = state.groupChats.find((x) => x.id === ch.targetGroupId);
              targetDesc = g ? t("绑定：群聊「{0}」", g.name) : t("绑定：未选择目标");
            } else if (ch.targetKind === "direct" && ch.targetAccount) {
              const k = `${ch.targetAccount.providerId}::${ch.targetAccount.uuid}`;
              const matched = directOptions.find((d) => d.val === k);
              targetDesc = t("绑定：单聊「{0}」", matched ? matched.label : k);
            }
            const lastSender = st?.lastSenderId ?? "";
            const canQuickAllow =
              Boolean(lastSender) &&
              !ch.allowAllSenders &&
              !ch.allowedSenders.includes(lastSender);
            return `
              <div class="im-channel-item">
                <div class="im-channel-item-head">
                  <div class="im-channel-item-meta">
                    <strong>${escapeHtml(ch.name)}</strong>
                    <span class="shortcut-status-pill">${escapeHtml(kindLbl)}</span>
                    <span class="shortcut-status-pill ${pillCls}" title="${escapeHtml(st?.lastError ?? "")}">${escapeHtml(pillTxt)}</span>
                  </div>
                  <div class="bridge-actions-row">
                    <button class="btn mini-test-btn" data-im-toggle-id="${escapeHtml(ch.id)}" type="button" ${saving ? "disabled" : ""}>${ch.enabled ? t("停用") : t("启用")}</button>
                    <button class="btn mini-test-btn" data-im-edit-id="${escapeHtml(ch.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("编辑")}</button>
                    <button class="btn mini-test-btn danger" data-im-del-id="${escapeHtml(ch.id)}" type="button" ${saving ? "disabled" : ""}>${tHtml("删除")}</button>
                  </div>
                </div>
                <div class="im-channel-item-meta">
                  <span>${escapeHtml(targetDesc)}</span>
                  <span>·</span>
                  <span>${tHtml("已处理 {0} 条", st?.handledCount ?? 0)}</span>
                  ${
                    lastSender
                      ? `<span>·</span><span>${tHtml("最近访客：{0}", escapeHtml(lastSender))}</span>`
                      : ""
                  }
                  ${
                    canQuickAllow
                      ? `<button class="btn mini-test-btn" data-im-allow-id="${escapeHtml(ch.id)}" data-im-allow-sender="${escapeHtml(lastSender)}" type="button" ${saving ? "disabled" : ""}>${tHtml("加入白名单")}</button>`
                      : ""
                  }
                </div>
                ${st?.lastError ? `<div class="modal-hint error-hint">${escapeHtml(st.lastError)}</div>` : ""}
              </div>
            `;
          })
          .join("")}
      </div>`
    : `<div class="modal-hint">${tHtml("暂未配置外部消息通道。接入后可在微信或 QQ 里直接给叠号群聊或单聊账号发指令并接收回复。")}</div>`;

  const ed = m.imEditing;
  const editorHtml = ed
    ? (() => {
        const isWx = ed.kind === "wechat_ilink";
        const edTitle = ed.id
          ? t("编辑通道：{0}", ed.name)
          : t("新建通道：{0}", isWx ? t("微信 iLink") : t("QQ 机器人"));
        const targetSelectHtml =
          ed.targetKind === "group"
            ? `<select id="modal-im-target-select" class="modal-input" ${saving ? "disabled" : ""}>
                ${
                  state.groupChats.length
                    ? state.groupChats
                        .map(
                          (g) =>
                            `<option value="${escapeHtml(g.id)}" ${ed.targetGroupId === g.id ? "selected" : ""}>${escapeHtml(g.name)}</option>`
                        )
                        .join("")
                    : `<option value="">${tHtml("未发现可用群聊")}</option>`
                }
              </select>`
            : `<select id="modal-im-target-select" class="modal-input" ${saving ? "disabled" : ""}>
                ${
                  directOptions.length
                    ? directOptions
                        .map((d) => {
                          const cur = ed.targetAccount
                            ? `${ed.targetAccount.providerId}::${ed.targetAccount.uuid}`
                            : "";
                          return `<option value="${escapeHtml(d.val)}" ${cur === d.val ? "selected" : ""}>${escapeHtml(d.label)}</option>`;
                        })
                        .join("")
                    : `<option value="">${tHtml("未发现可用账号")}</option>`
                }
              </select>`;

        const wxHtml = `
          <div class="bridge-actions-row">
            <button id="modal-im-wx-qr-btn" class="btn mini-test-btn" type="button" ${saving || m.imWechatQrPolling ? "disabled" : ""}>${
              m.imWechatQrPolling
                ? t("正在获取二维码...")
                : ed.wechatBotToken
                ? t("重新扫码")
                : t("微信扫码绑定")
            }</button>
            <span class="shortcut-status-pill ${ed.wechatBotToken ? "ok" : ""}">${
              ed.wechatBotToken ? tHtml("微信已登录") : tHtml("尚未扫码绑定")
            }</span>
            ${ed.wechatUserId ? `<span class="modal-hint">${escapeHtml(ed.wechatUserId)}</span>` : ""}
          </div>
          ${
            m.imWechatQr
              ? `<div class="im-qr-box">
                  <img src="${escapeHtml(m.imWechatQr.qrSvgDataUrl)}" alt="WeChat QR" />
                  <div>
                    <div class="modal-hint">${escapeHtml(m.imWechatQrStatus || t("请使用微信扫描上方二维码"))}</div>
                  </div>
                </div>`
              : m.imWechatQrStatus
              ? `<div class="modal-hint ok-hint">${escapeHtml(m.imWechatQrStatus)}</div>`
              : ""
          }
          <div>
            <label class="bridge-sub-label" for="modal-im-wx-url-input">${tHtml("iLink 服务地址（默认官方）")}</label>
            <input id="modal-im-wx-url-input" class="modal-input" type="text" value="${escapeHtml(ed.wechatBaseUrl)}" ${saving ? "disabled" : ""} />
          </div>
        `;

        const qqHtml = `
          <div class="bridge-grid">
            <div>
              <label class="bridge-sub-label" for="modal-im-qq-appid-input">${tHtml("AppID")}</label>
              <input id="modal-im-qq-appid-input" class="modal-input" type="text" value="${escapeHtml(ed.qqAppId)}" ${saving ? "disabled" : ""} />
            </div>
            <div>
              <label class="bridge-sub-label" for="modal-im-qq-secret-input">${tHtml("AppSecret")}</label>
              <input id="modal-im-qq-secret-input" class="modal-input" type="password" value="${escapeHtml(ed.qqClientSecret)}" ${saving ? "disabled" : ""} />
            </div>
          </div>
          <label class="setting-row" for="modal-im-qq-sandbox-checkbox">
            <span class="setting-label">${tHtml("使用 QQ 沙箱环境")}</span>
            <input id="modal-im-qq-sandbox-checkbox" class="setting-checkbox" type="checkbox" ${ed.qqSandbox ? "checked" : ""} ${saving ? "disabled" : ""} />
          </label>
        `;

        return `
          <div class="im-channel-editor">
            <div class="setting-field-head">
              <strong>${escapeHtml(edTitle)}</strong>
              <button id="modal-im-cancel-edit-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("收起")}</button>
            </div>
            <div class="bridge-grid">
              <div>
                <label class="bridge-sub-label" for="modal-im-name-input">${tHtml("通道名称")}</label>
                <input id="modal-im-name-input" class="modal-input" type="text" value="${escapeHtml(ed.name)}" ${saving ? "disabled" : ""} />
              </div>
              <div>
                <label class="bridge-sub-label" for="modal-im-reply-mode-select">${tHtml("回复回推模式")}</label>
                <select id="modal-im-reply-mode-select" class="modal-input" ${saving ? "disabled" : ""}>
                  <option value="summary" ${ed.replyMode === "summary" ? "selected" : ""}>${tHtml("智能汇总（推荐）")}</option>
                  <option value="all" ${ed.replyMode === "all" ? "selected" : ""}>${tHtml("全部成员回复")}</option>
                </select>
              </div>
            </div>
            <div class="bridge-grid">
              <div>
                <label class="bridge-sub-label" for="modal-im-target-kind-select">${tHtml("转发目标类型")}</label>
                <select id="modal-im-target-kind-select" class="modal-input" ${saving ? "disabled" : ""}>
                  <option value="group" ${ed.targetKind === "group" ? "selected" : ""}>${tHtml("群聊")}</option>
                  <option value="direct" ${ed.targetKind === "direct" ? "selected" : ""}>${tHtml("单聊账号")}</option>
                </select>
              </div>
              <div>
                <label class="bridge-sub-label" for="modal-im-target-select">${ed.targetKind === "group" ? tHtml("目标群聊") : tHtml("目标账号")}</label>
                ${targetSelectHtml}
              </div>
            </div>
            <label class="setting-row" for="modal-im-enabled-checkbox">
              <span class="setting-label">${tHtml("启用该外部消息通道")}</span>
              <input id="modal-im-enabled-checkbox" class="setting-checkbox" type="checkbox" ${ed.enabled ? "checked" : ""} ${saving ? "disabled" : ""} />
            </label>
            ${isWx ? wxHtml : qqHtml}
            <label class="setting-row" for="modal-im-allow-all-checkbox">
              <span class="setting-label">${tHtml("放行所有发送者（关闭则仅限白名单，建议仅测试开启）")}</span>
              <input id="modal-im-allow-all-checkbox" class="setting-checkbox" type="checkbox" ${ed.allowAllSenders ? "checked" : ""} ${saving ? "disabled" : ""} />
            </label>
            <div>
              <label class="bridge-sub-label" for="modal-im-whitelist-input">${tHtml("发送者白名单（每行一个或逗号分隔 openid / wxid）")}</label>
              <textarea id="modal-im-whitelist-input" class="modal-input" rows="2" ${saving ? "disabled" : ""}>${escapeHtml(ed.allowedSenders.join("\n"))}</textarea>
            </div>
            <div class="bridge-actions-row">
              <button id="modal-im-save-btn" class="btn mini-test-btn primary" type="button" ${saving ? "disabled" : ""}>${m.imSaving ? t("保存中...") : t("保存通道")}</button>
            </div>
          </div>
        `;
      })()
    : "";

  const dispatchCfg: DispatchBridgeConfig = m.dispatchDraft ??
    state.settings.dispatchBridge ?? {
      enabled: false,
      serverUrl: "",
      token: "",
      pollIntervalSecs: 5,
    };
  const dispatchSt = m.dispatchStatus;
  const dispatchSaving = saving || Boolean(m.dispatchSaving);
  const dispatchHtml = `
    <div class="im-channel-editor">
      <div class="setting-field-head">
        <strong>${tHtml("三天直调派活")}</strong>
        <span class="shortcut-status-pill ${dispatchSt?.connected ? "ok" : dispatchSt?.lastError ? "err" : ""}" title="${escapeHtml(dispatchSt?.lastError ?? "")}">${escapeHtml(dispatchSt?.stateLabel || (dispatchCfg.enabled ? t("正在运行") : t("未启用")))}</span>
      </div>
      <div class="modal-hint">${tHtml("桌面端主动轮询自建派活服务器领取任务，本地执行后回传结果。不开入站端口，不启用电脑操控。桌面派活口令只许领任务/回传，不能建任务或读历史；与助手口令分开设置。")}</div>
      <label class="setting-row" for="modal-dispatch-enabled-checkbox">
        <span class="setting-label">${tHtml("启用直调派活")}</span>
        <input id="modal-dispatch-enabled-checkbox" class="setting-checkbox" type="checkbox" ${dispatchCfg.enabled ? "checked" : ""} ${dispatchSaving ? "disabled" : ""} />
      </label>
      <div class="bridge-grid">
        <div>
          <label class="bridge-sub-label" for="modal-dispatch-url-input">${tHtml("派活服务器地址（https）")}</label>
          <input id="modal-dispatch-url-input" class="modal-input" type="text" placeholder="https://…" value="${escapeHtml(dispatchCfg.serverUrl)}" ${dispatchSaving ? "disabled" : ""} />
        </div>
        <div>
          <label class="bridge-sub-label" for="modal-dispatch-token-input">${tHtml("桌面派活口令（至少 24 位，与助手口令是不同一串）")}</label>
          <input id="modal-dispatch-token-input" class="modal-input" type="password" autocomplete="off" placeholder="${dispatchCfg.tokenSet ? tHtml("已保存，留空不修改") : tHtml("填桌面派活口令")}" value="${escapeHtml(dispatchCfg.token)}" ${dispatchSaving ? "disabled" : ""} />
        </div>
      </div>
      <div class="bridge-grid">
        <div>
          <label class="bridge-sub-label" for="modal-dispatch-poll-input">${tHtml("轮询间隔（秒，3–60）")}</label>
          <input id="modal-dispatch-poll-input" class="modal-input" type="number" min="3" max="60" step="1" value="${dispatchCfg.pollIntervalSecs}" ${dispatchSaving ? "disabled" : ""} />
        </div>
        <div>
          <label class="bridge-sub-label">${tHtml("已处理任务")}</label>
          <div class="modal-hint">${dispatchSt?.handledCount ?? 0}</div>
        </div>
      </div>
      ${dispatchSt?.lastError ? `<div class="modal-hint error-hint">${escapeHtml(dispatchSt.lastError)}</div>` : ""}
      ${m.dispatchMessage ? `<div class="modal-hint ok-hint">${escapeHtml(m.dispatchMessage)}</div>` : ""}
      <div class="bridge-actions-row">
        <button id="modal-dispatch-save-btn" class="btn mini-test-btn primary" type="button" ${dispatchSaving ? "disabled" : ""}>${m.dispatchSaving ? t("保存中...") : t("保存直调派活")}</button>
      </div>
    </div>
  `;

  return `
    <div class="setting-field bridge-settings-card">
      <div class="setting-field-head">
        <span class="modal-desc">${tHtml("外部消息通道（微信 iLink / QQ 机器人）")}</span>
        <div class="bridge-actions-row">
          <button id="modal-im-add-wx-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("+ 添加微信 iLink")}</button>
          <button id="modal-im-add-qq-btn" class="btn mini-test-btn" type="button" ${saving ? "disabled" : ""}>${tHtml("+ 添加 QQ 机器人")}</button>
        </div>
      </div>
      ${listHtml}
      ${editorHtml}
      ${m.imMessage ? `<div class="modal-hint ok-hint">${escapeHtml(m.imMessage)}</div>` : ""}
      ${dispatchHtml}
    </div>
  `;
}

async function saveImChannelFromSettings(
  cur: Extract<ModalMode, { kind: "settings" }>,
  cfg: ImChannelConfig,
  noticeMsg: string,
  closeEditor: boolean
): Promise<void> {
  cur.imSaving = true;
  cur.error = undefined;
  cur.imMessage = null;
  render();
  try {
    const res = await invoke<ImChannelSaveResponse>("save_im_channel", { channel: cfg });
    snapshot = res.snapshot;
    if (modal === cur) {
      cur.imStatuses = res.statuses;
      cur.imMessage = noticeMsg;
      if (closeEditor) {
        imQrPollSeq += 1;
        cur.imEditing = null;
        cur.imWechatQr = null;
        cur.imWechatQrStatus = null;
        cur.imWechatQrPolling = false;
      }
      window.setTimeout(() => {
        if (modal !== cur || modal.kind !== "settings") return;
        void invoke<ImChannelRuntimeStatus[]>("get_im_channel_statuses")
          .then((list) => {
            if (modal === cur && modal.kind === "settings" && JSON.stringify(list) !== JSON.stringify(cur.imStatuses ?? [])) {
              cur.imStatuses = list;
              render();
            }
          })
          .catch(() => {});
      }, 500);
    }
  } catch (err) {
    if (modal === cur) {
      cur.error = String(err);
    }
  } finally {
    if (modal === cur) {
      cur.imSaving = false;
      render();
    }
  }
}

function bindImChannelEvents(): void {
  const openEditorForKind = (kind: ImChannelKind) => {
    if (modal.kind !== "settings" || !snapshot) return;
    imQrPollSeq += 1;
    modal.imEditing = createDraftImChannel(kind, snapshot);
    modal.imWechatQr = null;
    modal.imWechatQrStatus = null;
    modal.imWechatQrPolling = false;
    modal.error = undefined;
    render();
  };

  document.querySelector("#modal-im-add-wx-btn")?.addEventListener("click", () => {
    openEditorForKind("wechat_ilink");
  });
  document.querySelector("#modal-im-add-qq-btn")?.addEventListener("click", () => {
    openEditorForKind("qq_bot");
  });

  const readDispatchDraft = (): DispatchBridgeConfig | null => {
    if (modal.kind !== "settings" || !snapshot) return null;
    const base: DispatchBridgeConfig = modal.dispatchDraft ??
      snapshot.settings.dispatchBridge ?? {
        enabled: false,
        serverUrl: "",
        token: "",
        pollIntervalSecs: 5,
      };
    const enabledEl = document.querySelector<HTMLInputElement>("#modal-dispatch-enabled-checkbox");
    const urlEl = document.querySelector<HTMLInputElement>("#modal-dispatch-url-input");
    const tokenEl = document.querySelector<HTMLInputElement>("#modal-dispatch-token-input");
    const pollEl = document.querySelector<HTMLInputElement>("#modal-dispatch-poll-input");
    const poll = Number.parseInt(pollEl?.value ?? "", 10);
    return {
      enabled: enabledEl ? enabledEl.checked : base.enabled,
      serverUrl: urlEl ? urlEl.value : base.serverUrl,
      token: tokenEl ? tokenEl.value : base.token,
      pollIntervalSecs: Number.isFinite(poll) ? poll : base.pollIntervalSecs,
    };
  };
  const stashDispatchDraft = () => {
    if (modal.kind !== "settings") return;
    const draft = readDispatchDraft();
    if (draft) modal.dispatchDraft = draft;
  };
  for (const sel of [
    "#modal-dispatch-enabled-checkbox",
    "#modal-dispatch-url-input",
    "#modal-dispatch-token-input",
    "#modal-dispatch-poll-input",
  ]) {
    document.querySelector(sel)?.addEventListener("input", stashDispatchDraft);
    document.querySelector(sel)?.addEventListener("change", stashDispatchDraft);
  }
  document.querySelector("#modal-dispatch-save-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || !snapshot || modal.dispatchSaving) return;
    const cur = modal;
    const cfg = readDispatchDraft();
    if (!cfg) return;
    cur.dispatchDraft = cfg;
    cur.dispatchSaving = true;
    cur.dispatchMessage = null;
    cur.error = undefined;
    render();
    void invoke<DispatchSaveResponse>("save_dispatch_config", { config: cfg })
      .then((res) => {
        snapshot = res.snapshot;
        if (modal === cur) {
          cur.dispatchStatus = res.status;
          cur.dispatchDraft = res.snapshot.settings.dispatchBridge ?? cfg;
          cur.dispatchMessage = t("已保存直调派活配置");
        }
      })
      .catch((err) => {
        if (modal === cur) {
          cur.error = String(err);
        }
      })
      .finally(() => {
        if (modal === cur) {
          cur.dispatchSaving = false;
          render();
        }
      });
  });

  document.querySelectorAll<HTMLElement>("[data-im-edit-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || !snapshot) return;
      const found = (snapshot.settings.imChannels ?? []).find((c) => c.id === btn.dataset.imEditId);
      if (!found) return;
      imQrPollSeq += 1;
      modal.imEditing = { ...found, allowedSenders: [...found.allowedSenders] };
      modal.imWechatQr = null;
      modal.imWechatQrStatus = null;
      modal.imWechatQrPolling = false;
      modal.error = undefined;
      render();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-im-toggle-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || !snapshot || modal.imSaving) return;
      const found = (snapshot.settings.imChannels ?? []).find((c) => c.id === btn.dataset.imToggleId);
      if (!found) return;
      const next = { ...found, enabled: !found.enabled, allowedSenders: [...found.allowedSenders] };
      void saveImChannelFromSettings(modal, next, t("已保存通道「{0}」", next.name), false);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-im-allow-id]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (modal.kind !== "settings" || !snapshot || modal.imSaving) return;
      const found = (snapshot.settings.imChannels ?? []).find((c) => c.id === btn.dataset.imAllowId);
      const sid = btn.dataset.imAllowSender ?? "";
      if (!found || !sid) return;
      const nextList = Array.from(new Set([...found.allowedSenders, sid]));
      const next = { ...found, allowedSenders: nextList };
      void saveImChannelFromSettings(modal, next, t("已将 {0} 加入白名单并保存", sid), false);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-im-del-id]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const cur = modal;
      if (cur.kind !== "settings" || cur.imSaving) return;
      const cid = btn.dataset.imDelId ?? "";
      if (!cid) return;
      cur.imSaving = true;
      cur.error = undefined;
      render();
      try {
        const res = await invoke<ImChannelSaveResponse>("delete_im_channel", { channelId: cid });
        snapshot = res.snapshot;
        if (modal === cur) {
          cur.imStatuses = res.statuses;
          if (cur.imEditing?.id === cid) cur.imEditing = null;
          cur.imMessage = t("已删除通道");
        }
      } catch (err) {
        if (modal === cur) cur.error = String(err);
      } finally {
        if (modal === cur) {
          cur.imSaving = false;
          render();
        }
      }
    });
  });

  document.querySelector("#modal-im-cancel-edit-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings") return;
    imQrPollSeq += 1;
    modal.imEditing = null;
    modal.imWechatQr = null;
    modal.imWechatQrStatus = null;
    modal.imWechatQrPolling = false;
    render();
  });

  document.querySelector<HTMLInputElement>("#modal-im-name-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.name = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLSelectElement>("#modal-im-reply-mode-select")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.replyMode = (ev.currentTarget as HTMLSelectElement).value as ImChannelReplyMode;
    }
  });
  document.querySelector<HTMLSelectElement>("#modal-im-target-kind-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "settings" || !modal.imEditing || !snapshot) return;
    const tk = (ev.currentTarget as HTMLSelectElement).value as ImChannelTargetKind;
    modal.imEditing.targetKind = tk;
    if (tk === "group" && !modal.imEditing.targetGroupId && snapshot.groupChats[0]) {
      modal.imEditing.targetGroupId = snapshot.groupChats[0].id;
    }
    if (tk === "direct" && !modal.imEditing.targetAccount) {
      const firstAcc = snapshot.accounts[0];
      const firstExt = snapshot.externalAgents[0];
      if (firstAcc) {
        modal.imEditing.targetAccount = { providerId: firstAcc.providerId, uuid: firstAcc.uuid };
      } else if (firstExt) {
        modal.imEditing.targetAccount = {
          providerId: firstExt.kind === "openai_api" ? "api" : "cli",
          uuid: firstExt.id,
        };
      }
    }
    render();
  });
  document.querySelector<HTMLSelectElement>("#modal-im-target-select")?.addEventListener("change", (ev) => {
    if (modal.kind !== "settings" || !modal.imEditing) return;
    const val = (ev.currentTarget as HTMLSelectElement).value;
    if (modal.imEditing.targetKind === "group") {
      modal.imEditing.targetGroupId = val || null;
    } else if (val.includes("::")) {
      const idx = val.indexOf("::");
      modal.imEditing.targetAccount = {
        providerId: val.slice(0, idx),
        uuid: val.slice(idx + 2),
      };
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-enabled-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.enabled = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-allow-all-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.allowAllSenders = (ev.currentTarget as HTMLInputElement).checked;
    }
  });
  document.querySelector<HTMLTextAreaElement>("#modal-im-whitelist-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.allowedSenders = parseWhitelistInput(
        (ev.currentTarget as HTMLTextAreaElement).value
      );
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-wx-url-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.wechatBaseUrl = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-qq-appid-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.qqAppId = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-qq-secret-input")?.addEventListener("input", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.qqClientSecret = (ev.currentTarget as HTMLInputElement).value;
    }
  });
  document.querySelector<HTMLInputElement>("#modal-im-qq-sandbox-checkbox")?.addEventListener("change", (ev) => {
    if (modal.kind === "settings" && modal.imEditing) {
      modal.imEditing.qqSandbox = (ev.currentTarget as HTMLInputElement).checked;
    }
  });

  document.querySelector("#modal-im-wx-qr-btn")?.addEventListener("click", async () => {
    const cur = modal;
    if (cur.kind !== "settings" || !cur.imEditing || cur.imWechatQrPolling) return;
    const seq = ++imQrPollSeq;
    cur.imWechatQrPolling = true;
    cur.error = undefined;
    cur.imWechatQrStatus = t("正在获取二维码...");
    render();
    try {
      const start = await invoke<ImWechatQrStartResult>("start_wechat_ilink_qr_login", {
        baseUrl: cur.imEditing.wechatBaseUrl || "https://ilinkai.weixin.qq.com",
      });
      if (modal !== cur || imQrPollSeq !== seq || !cur.imEditing) return;
      cur.imWechatQr = start;
      cur.imWechatQrPolling = false;
      cur.imWechatQrStatus = t("请使用微信扫描上方二维码");
      render();

      for (let i = 0; i < 45; i++) {
        if (modal !== cur || imQrPollSeq !== seq || !cur.imEditing) return;
        const poll = await invoke<ImWechatQrPollResult>("poll_wechat_ilink_qr_login", {
          baseUrl: start.baseUrl,
          qrcode: start.qrcode,
        });
        if (modal !== cur || imQrPollSeq !== seq || !cur.imEditing) return;
        const prevStatusMsg: string | null | undefined = cur.imWechatQrStatus;
        if (poll.message) cur.imWechatQrStatus = poll.message;
        if (poll.status === "confirmed" && poll.botToken) {
          cur.imEditing.wechatBotToken = poll.botToken;
          if (poll.botId) cur.imEditing.wechatBotId = poll.botId;
          if (poll.userId) {
            cur.imEditing.wechatUserId = poll.userId;
            if (!cur.imEditing.allowedSenders.includes(poll.userId)) {
              cur.imEditing.allowedSenders.push(poll.userId);
            }
          }
          if (poll.baseUrl) cur.imEditing.wechatBaseUrl = poll.baseUrl;
          cur.imEditing.enabled = true;
          cur.imWechatQr = null;
          render();
          return;
        }
        if (poll.status === "expired") {
          cur.imWechatQr = null;
          render();
          return;
        }
        if (cur.imWechatQrStatus !== prevStatusMsg) {
          render();
        }
        await new Promise((r) => setTimeout(r, 800));
      }
      if (modal === cur && imQrPollSeq === seq) {
        cur.imWechatQr = null;
        cur.imWechatQrStatus = t("二维码已过期，请重新生成");
        render();
      }
    } catch (err) {
      if (modal === cur && imQrPollSeq === seq) {
        cur.imWechatQrPolling = false;
        cur.error = String(err);
        render();
      }
    }
  });

  document.querySelector("#modal-im-save-btn")?.addEventListener("click", () => {
    if (modal.kind !== "settings" || !modal.imEditing || modal.imSaving) return;
    const wlEl = document.querySelector<HTMLTextAreaElement>("#modal-im-whitelist-input");
    if (wlEl) {
      modal.imEditing.allowedSenders = parseWhitelistInput(wlEl.value);
    }
    const ed = { ...modal.imEditing, allowedSenders: [...modal.imEditing.allowedSenders] };
    if (ed.enabled && ed.kind === "wechat_ilink" && !ed.wechatBotToken.trim()) {
      modal.error = t("请先扫描微信二维码完成绑定");
      render();
      return;
    }
    void saveImChannelFromSettings(modal, ed, t("已保存通道「{0}」", ed.name), true);
  });
}

(window as unknown as { __maamHandleAndroidBack?: () => boolean }).__maamHandleAndroidBack =
  (): boolean => {
    if (mobileQuickMenuOpen) {
      mobileQuickMenuOpen = false;
      render();
      return true;
    }
    if (modal.kind === "cue-auth") {
      if (directTopicsOpen) {
        directTopicsOpen = false;
        rerenderPreservingScroll();
        return true;
      }
      if (directSearchOpen) {
        directSearchOpen = false;
        directSearchQuery = "";
        rerenderPreservingScroll();
        return true;
      }
    }
    if (modal.kind !== "none") {
      if (isModalCloseBlocked(modal)) {
        return true;
      }
      void closeCurrentModal();
      return true;
    }
    if (snapshot && isMobilePlatform(snapshot.platform)) {
      const showGroupStage =
        viewMode === "groups" &&
        !mobileGroupListOpen &&
        Boolean(
          snapshot.activeGroupId &&
            snapshot.groupChats.some((g) => g.id === snapshot!.activeGroupId)
        );
      if (showGroupStage) {
        if (mobileGroupToolsOpen) {
          mobileGroupToolsOpen = false;
          rerenderPreservingScroll();
          return true;
        }
        if (groupSearchOpen) {
          groupSearchOpen = false;
          groupSearchQuery = "";
          rerenderPreservingScroll();
          return true;
        }
        mobileGroupToolsOpen = false;
        groupSearchOpen = false;
        mobileGroupListOpen = true;
        render();
        return true;
      }
      if (mobileTab !== "messages") {
        if (mobileTab === "contacts" && mobileContactQuery.trim().length > 0) {
          mobileContactQuery = "";
          render();
          return true;
        }
        mobileTab = "messages";
        mobileQuickMenuOpen = false;
        render();
        return true;
      }
      if (mobileMessagesQuery.trim().length > 0) {
        mobileMessagesQuery = "";
        render();
        return true;
      }
    }
    return false;
  };

void bootstrap();
