import { invoke } from '@tauri-apps/api/core';
import {
  isHttpsUrl,
  parseCatalogDocument,
  parseCatalogV4,
  parseCatalogV5,
  projectCatalogDocument,
  projectCatalogV4,
  projectCatalogV5,
  type Catalog,
} from './format';

/** Preferred endpoint: catalog v5, which is v4 plus the widget actions. */
export const OFFICIAL_CATALOG_URL: string | undefined = 'https://egdev6.github.io/nexo-catalog/v5/catalog.json';
/** Frozen v4 endpoint that installed Nexo 0.3.x reads and the fallback while v5 is missing or invalid. Never publish v5 here. */
export const OFFICIAL_CATALOG_V4_URL = 'https://egdev6.github.io/nexo-catalog/v4/catalog.json';
/** One budget for the whole load, including the v4 fallback. */
export const CATALOG_TIMEOUT_MS = 8000;

export interface CatalogCache {
  read(): Promise<string | null>;
  write(text: string): Promise<void>;
}
export interface CatalogResponse {
  ok: boolean;
  url: string;
  redirected: boolean;
  text(): Promise<string>;
}
export type CatalogFetcher = (url: string, options: { signal: AbortSignal; redirect: 'error'; cache: 'no-cache' }) => Promise<CatalogResponse>;
export interface CatalogState {
  status: 'loading' | 'ready' | 'empty' | 'offline' | 'error';
  catalog?: Catalog;
  stale?: boolean;
  reason?: 'unconfigured' | 'response' | 'cache';
}

export const diskCache: CatalogCache = {
  read: () => invoke<string | null>('read_catalog_v4_cache'),
  write: (text) => invoke<void>('write_catalog_cache', { input: text }),
};
export const webFetcher: CatalogFetcher = (url, options) => fetch(url, options);

class InvalidResponse extends Error {}
function endpointIsHttps(endpoint: string): boolean {
  return isHttpsUrl(endpoint);
}

type CacheTransaction = { generation: number; writes: Promise<void> };
const cacheTransactions = new WeakMap<CatalogCache, CacheTransaction>();
function beginCacheTransaction(cache: CatalogCache): [CacheTransaction, number] {
  let transaction = cacheTransactions.get(cache);
  if (!transaction) {
    transaction = { generation: 0, writes: Promise.resolve() };
    cacheTransactions.set(cache, transaction);
  }
  return [transaction, ++transaction.generation];
}
async function writeCurrent(cache: CatalogCache, transaction: CacheTransaction, generation: number, text: string): Promise<void> {
  const write = transaction.writes.then(async () => {
    if (generation === transaction.generation) await cache.write(text);
  });
  transaction.writes = write.catch(() => {});
  await write;
}

/** Read one endpoint, which must serve a valid document of exactly `version` from its own origin. */
async function fetchCatalog(
  url: string,
  version: 4 | 5,
  fetcher: CatalogFetcher,
  signal: AbortSignal,
  platformKey: string | null,
): Promise<{ text: string; catalog: Catalog }> {
  // Revalidate with the server every time: GitHub Pages sends max-age=600, so a cached copy would hide catalog updates for up to 10 minutes.
  const response = await fetcher(url, { signal, redirect: 'error', cache: 'no-cache' });
  if (!response.ok || response.redirected || !endpointIsHttps(response.url) || new URL(response.url).origin !== new URL(url).origin)
    throw new InvalidResponse();
  const text = await response.text();
  try {
    const catalog =
      version === 5 ? projectCatalogV5(parseCatalogV5(JSON.parse(text)), platformKey) : projectCatalogV4(parseCatalogV4(JSON.parse(text)), platformKey);
    return { text, catalog };
  } catch {
    throw new InvalidResponse();
  }
}

/**
 * Startup/retry transaction. A failed response never replaces the last valid cache.
 *
 * `endpoint` serves v5. When v5 answers but is unusable (an HTTP error such as 404, a redirect or an
 * invalid document), `fallbackEndpoint` is read instead and must serve the frozen v4 document. No
 * answer at all (offline, timeout) does not fall back, and both reads share one time budget. The
 * official v5 endpoint falls back to the official v4 one unless another fallback is given.
 */
export async function loadCatalog(
  endpoint: string | undefined,
  cache: CatalogCache,
  fetcher: CatalogFetcher,
  platformKey: string | null,
  timeoutMs = CATALOG_TIMEOUT_MS,
  fallbackEndpoint: string | undefined = endpoint === OFFICIAL_CATALOG_URL ? OFFICIAL_CATALOG_V4_URL : undefined,
): Promise<CatalogState> {
  const [transaction, generation] = beginCacheTransaction(cache);
  let previous: Catalog | undefined;
  try {
    const text = await cache.read();
    if (text !== null) {
      previous = projectCatalogDocument(parseCatalogDocument(JSON.parse(text)), platformKey);
    }
  } catch {
    /* Missing, corrupt or unavailable caches are not authoritative. */
  }
  if (!endpoint || !endpointIsHttps(endpoint)) return { status: 'error', catalog: previous, stale: !!previous, reason: 'unconfigured' };
  const controller = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    const request = (async () => {
      try {
        return await fetchCatalog(endpoint, 5, fetcher, controller.signal, platformKey);
      } catch (error) {
        if (!(error instanceof InvalidResponse) || !fallbackEndpoint || !endpointIsHttps(fallbackEndpoint)) throw error;
        return fetchCatalog(fallbackEndpoint, 4, fetcher, controller.signal, platformKey);
      }
    })();
    const timeout = new Promise<never>((_, reject) => {
      timer = setTimeout(() => {
        controller.abort();
        reject(new Error('timeout'));
      }, timeoutMs);
    });
    const { text, catalog } = await Promise.race([request, timeout]);
    try {
      await writeCurrent(cache, transaction, generation, text);
    } catch {
      return { status: 'error', catalog, reason: 'cache' };
    }
    return { status: catalog.apps.length ? 'ready' : 'empty', catalog };
  } catch (error) {
    return {
      status: error instanceof InvalidResponse ? 'error' : 'offline',
      catalog: previous,
      stale: !!previous,
      reason: error instanceof InvalidResponse ? 'response' : undefined,
    };
  } finally {
    if (timer !== undefined) clearTimeout(timer);
  }
}
