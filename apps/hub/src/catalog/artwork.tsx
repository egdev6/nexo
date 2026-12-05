import { useState } from 'react';
import { AppIcon } from '@egdev/ui';
import type { HubApp } from '../model';
import { isCatalogId } from './format';
import { privateImageUrl } from './private-sources';

type Artwork = Pick<HubApp, 'id' | 'source' | 'artUrl' | 'iconUrl' | 'name'>;

export function catalogBannerUrl({ id, source, artUrl }: Pick<Artwork, 'id' | 'source' | 'artUrl'>): string | undefined {
  if (source === 'private') return privateImageUrl(artUrl);
  return isCatalogId(id) ? `https://egdev6.github.io/nexo-catalog/banners/${id}.webp` : undefined;
}

/** Private artwork never falls back to a network request. */
export function CatalogArtwork({ app }: { app: Artwork }) {
  const banner = catalogBannerUrl(app);
  const [failedUrl, setFailedUrl] = useState<string>();
  return banner && banner !== failedUrl ? (
    <img src={banner} alt="" onError={() => setFailedUrl(banner)} />
  ) : (
    <AppIcon size="lg" monogram={app.name.trim().charAt(0).toUpperCase()} src={app.source === 'private' ? privateImageUrl(app.iconUrl) : app.iconUrl} />
  );
}
