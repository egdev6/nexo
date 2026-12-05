// Shared hub UI contracts (issue #13). Areas own their folders; App.tsx wires them together.
// Real data arrives with the catalog (#5), hub IPC (#4) and persisted settings (#16).

export type Integration = 'complete' | 'updates' | 'local' | 'catalog';

export interface DiscoveryLinks {
  github?: string;
  youtube?: string;
}

interface HubAppFields {
  id: string;
  name: string;
  installed: boolean;
  running: boolean;
  integration: Integration;
  description: string;
  version?: string;
  update?: string;
  /** Catalog visuals (#5 revision): short pitch and tags. */
  tagline?: string;
  tags?: string[];
  links?: DiscoveryLinks;
  catalogIntegration?: 'full' | 'update' | 'launch';
  /** Compatibility flag for installation; running evidence is represented independently. */
  statusKnown?: boolean;
  installationState?: 'installed' | 'notInstalled' | 'unknown';
  installationReason?: string;
  runningState?: 'connected' | 'running' | 'notRunning' | 'unknown';
  canOpen?: boolean;
  openReason?: string;
  iconUrl?: string;
  artUrl?: string;
  catalogVersion?: string;
  releasedAt?: string;
  featured?: boolean;
}

export type HubApp = HubAppFields &
  ({ source: 'private'; sourceId: string; sourceLabel: string } | { source?: 'official' | 'local'; sourceId?: never; sourceLabel?: never });

export const isCatalogApp = (app: HubApp) => app.source === 'official' || app.source === 'private';

export interface NewsItem {
  id: string;
  appId: string;
  appName?: string;
  privateSource?: { id: string; label: string };
  badge: 'Nuevo' | 'Destacada' | 'Actualización';
  title: string;
  text: string;
  cta: string;
  publishedAt?: string;
}

export type Language = 'es' | 'en';

export interface HubSettings {
  language: Language;
  startWithWindows: boolean;
  showNewsOnOpen: boolean;
  hideLocalApps: boolean;
  /** Accent base color as #rrggbb (Quorb-style picker). */
  accent: string;
  compact: boolean;
  /** Panel background opacity, 0-100 (%). */
  opacity: number;
  /** Panel background blur, 0-40 (px). */
  blur: number;
  /** Global shortcut for the quick-actions widget as a Tauri accelerator; '' = none. */
  quickActionsShortcut: string;
  quickActionsMode: QuickActionsMode;
  /** Widget scale in percent, 75-150 in steps of 5. */
  quickActionsScale: number;
  /** Apps added to the widget, in display order; absent apps are not shown. */
  quickActionsApps: QuickActionsAppSetting[];
}

export interface QuickActionsAppSetting {
  /** Protocol app id. */
  id: string;
  enabled: boolean;
  /** Menu item ids hidden from the widget; new items stay visible. */
  disabledActions: string[];
}

/** One app included in Nexo, as listed by the native `quick_actions_apps` command. */
export interface QuickActionsApp {
  id: string;
  name: string;
  source: 'catalog' | 'private' | 'local' | 'connected';
  sourceId?: string;
  sourceLabel?: string;
  connected: boolean;
  responsive: boolean;
  launchable: boolean;
  /** Official HTTPS icon URL, or a validated private or local data URL. */
  iconUrl?: string;
  /** Live menu, then catalog declarations, then cached actions; null if unknown. */
  actions: { id: string; label: string; icon?: string; group?: string }[] | null;
  /** RFC 3339 time the cached actions were last seen; only present for cached actions. */
  seenAt?: string;
}

export type QuickActionsMode = 'press' | 'hold';

// Stored descriptors refer to the official catalog only.
export interface CatalogSource {
  id: string;
  label: string;
  kind: 'official';
  location?: string;
}

export interface NewsVisit {
  lastVisitAt: string;
  seenKeys: string[];
}

export interface StoredSettings extends HubSettings {
  firstRunComplete: boolean;
  sources: CatalogSource[];
  newsVisit?: NewsVisit | null;
}

export interface AutostartViewState {
  confirmed: boolean | null;
  busy: boolean;
  error: string | null;
  change: (value: boolean) => void;
  retry: () => void;
}

export interface CatalogViewProps {
  apps: HubApp[];
  state?: 'loading' | 'ready' | 'empty' | 'offline' | 'error';
  stale?: boolean;
  reason?: 'unconfigured' | 'response' | 'cache';
  installationKnown?: boolean;
  onRetry?: () => void;
  targetAppId?: string | null;
}

export interface NewsPopupProps {
  items: NewsItem[];
  open: boolean;
  onClose: () => void;
  /** "No mostrar al abrir" toggled. */
  onDontShowChange: (dontShow: boolean) => void;
  dontShow: boolean;
  stale?: boolean;
  onShown?: (item: NewsItem) => void;
  onCatalog?: (appId: string) => void;
}

export interface SettingsViewProps {
  settings: HubSettings;
  onChange: (next: HubSettings) => void;
  onClose: () => void;
  sources?: CatalogSource[];
  autostart?: AutostartViewState;
  languagePending?: boolean;
}

export interface FirstRunProps {
  onChoose: (language: Language) => void;
  onPreview?: (language: Language) => void;
}
