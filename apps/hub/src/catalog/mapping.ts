import type { HubApp, NewsItem } from '../model';
import type { Catalog, CatalogApp, CatalogNews } from './format';
import type { PrivateCatalogSource } from './private-sources';
import { imageKey, type PrivateImages } from './use-private-catalog';
import { t } from '../i18n';

/** Installation observations must come from the app-management owner, not catalog metadata. */
export interface OfficialInstallation {
  installed: boolean;
  running: boolean;
  version?: string;
  update?: string;
}

type Observations = Readonly<Record<string, OfficialInstallation>>;
type Attribution = Pick<HubApp, 'source'> & ({ source: 'official' } | { source: 'private'; sourceId: string; sourceLabel: string });

function projectApp(
  app: Pick<CatalogApp, 'id' | 'name' | 'description' | 'tagline' | 'tags' | 'links' | 'integrationLevel' | 'version' | 'releasedAt' | 'featured'>,
  source: Attribution,
  installations: Observations,
  images: Pick<HubApp, 'iconUrl' | 'artUrl'>,
): HubApp {
  const integrations = { full: 'complete', update: 'updates', launch: 'local' } as const;
  const observed = Object.hasOwn(installations, app.id) ? installations[app.id] : undefined;
  return {
    id: app.id,
    name: app.name,
    description: app.description,
    tagline: app.tagline,
    tags: app.tags,
    links: app.links,
    ...images,
    ...source,
    catalogIntegration: app.integrationLevel,
    catalogVersion: app.version,
    releasedAt: app.releasedAt,
    featured: app.featured,
    // Required legacy booleans are placeholders when there is no observation.
    installed: observed?.installed ?? false,
    running: observed?.running ?? false,
    statusKnown: observed !== undefined,
    integration: observed?.installed ? integrations[app.integrationLevel] : 'catalog',
    version: observed?.installed ? observed.version : undefined,
    update: source.source === 'official' && observed?.installed ? observed.update : undefined,
  };
}

export function projectNews(appId: string, item: CatalogNews): NewsItem {
  const badges = { new: 'news.new', featured: 'news.featured', update: 'news.update' } as const;
  return {
    id: `${appId}:${item.id}`,
    appId,
    title: item.title,
    text: item.text,
    badge: t('es', badges[item.kind]) as NewsItem['badge'],
    cta: t('es', 'news.viewCatalog'),
    publishedAt: item.publishedAt,
  };
}

/** Call only with a validated official catalog; callers explicitly associate any observations by ID. */
export function projectCatalog(catalog: Catalog, installations: Observations = {}): { apps: HubApp[]; news: NewsItem[] } {
  const apps = catalog.apps.map((app) => projectApp(app, { source: 'official' }, installations, { iconUrl: app.iconUrl, artUrl: app.artUrl }));
  const news = catalog.apps.flatMap((app) => app.news.map((item) => projectNews(app.id, item)));
  return { apps, news };
}

export function projectPrivateCatalog(sources: PrivateCatalogSource[], installations: Observations, images: PrivateImages): HubApp[] {
  return sources.flatMap(({ sourceId, label, apps }) =>
    apps.map((app) =>
      projectApp(app, { source: 'private', sourceId, sourceLabel: label }, installations, {
        iconUrl: app.hasIcon ? images.get(imageKey(sourceId, app.id, 'icon')) : undefined,
        artUrl: app.hasArt ? images.get(imageKey(sourceId, app.id, 'art')) : undefined,
      }),
    ),
  );
}
