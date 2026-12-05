import { invoke } from '@tauri-apps/api/core';
import type { CatalogNews, CatalogAction } from './format';
import type { DiscoveryLinks } from '../model';

export type Provider = { kind: 'official' } | { kind: 'source'; id: string; label: string };
export type SourceWarning = { kind: 'noEntryForThisOs' | 'installFieldsUnused'; appId: string } | { kind: 'duplicateId'; appId: string; winner: Provider };

export type SourceState =
  | { kind: 'neverLoaded' | 'verified' | 'offline' | 'unreachable' }
  | { kind: 'keyChanged'; foundKeyId: string }
  | { kind: 'invalidSignature'; problem: 'missing' | 'malformed' | 'legacy' | 'mismatch' }
  | { kind: 'invalidCatalog'; error: string }
  | { kind: 'olderRejected'; received: string; current: string };

type SourceLocation = { type: 'url' | 'file'; value: string };
interface PreviewApp {
  id: string;
  name: string;
  version: string | null;
  actions: number;
  ignored: Provider | null;
}
export interface SourceRow {
  id: string;
  label: string;
  location: SourceLocation;
  keyId: string;
  publicKey: string;
  addedAt: string;
  state: SourceState;
  checkedAt: string | null;
  copy: { generatedAt: string; verifiedAt: string } | null;
  apps: (PreviewApp & { version: string })[];
  warnings: SourceWarning[];
}
export interface PrivateCatalogApp {
  id: string;
  name: string;
  tagline: string;
  description: string;
  tags: string[];
  integrationLevel: 'full' | 'update' | 'launch';
  version: string;
  releasedAt: string;
  featured: boolean;
  links?: DiscoveryLinks;
  news: CatalogNews[];
  actions: CatalogAction[];
  hasIcon: boolean;
  hasArt: boolean;
}
export interface PrivateCatalogSource {
  sourceId: string;
  label: string;
  state: SourceState;
  apps: PrivateCatalogApp[];
}

export type SourceKeyInput = { type: 'text'; value: string } | { type: 'file'; token: string };
export type CheckRequest = {
  key: SourceKeyInput;
} & ({ location: { type: 'url'; value: string } | { type: 'file'; token: string } } | { sourceId: string });
export interface SourcePreview {
  status: 'preview';
  token: string;
  location: SourceLocation;
  keyId: string;
  publicKey: string;
  previousKeyId: string | null;
  sourceId: string | null;
  label: string | null;
  generatedAt: string;
  apps: PreviewApp[];
  warnings: SourceWarning[];
}
type CheckOutcome = SourcePreview | { status: 'failed'; state: SourceState };

export interface SourcePick {
  token: string;
  name: string;
  keyId: string | null;
}

export const pickSourceFile = (kind: 'catalog' | 'key') => invoke<SourcePick | null>('private_source_pick_file', { kind });

// Native keeps just one preview token. A cancelled check can still finish, so serialize native
// checks even across dialogs and skip any cancelled request before it reaches the bridge.
let lastCheck: Promise<unknown> = Promise.resolve();
export function checkSource(request: CheckRequest, cancelled: () => boolean) {
  const next = lastCheck.then(() => (cancelled() ? null : invoke<CheckOutcome>('private_source_check', { request })));
  lastCheck = next.then(
    () => {},
    () => {},
  );
  return next;
}

export const confirmSource = (token: string, label?: string) => invoke<SourceRow>('private_source_confirm', label === undefined ? { token } : { token, label });
export const removeSource = (id: string) => invoke<void>('private_source_remove', { id });

export const listSources = () => invoke<SourceRow[]>('private_source_list');
export const listPrivateCatalog = () => invoke<PrivateCatalogSource[]>('private_catalog_apps');
export const refreshSources = (id?: string) =>
  id === undefined ? invoke<SourceRow[]>('private_source_refresh') : invoke<SourceRow[]>('private_source_refresh', { id });

export function privateImageUrl(value: unknown): string | undefined {
  return typeof value === 'string' && /^data:image\/(?:png|jpeg|webp);base64,[A-Za-z0-9+/]+={0,2}(?![\s\S])/.test(value) ? value : undefined;
}

export async function readPrivateImage(appId: string, kind: 'icon' | 'art'): Promise<string | undefined> {
  return privateImageUrl(await invoke<string | null>('private_app_image', { appId, kind }));
}
