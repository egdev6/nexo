import { Icon, IconButton } from '@egdev/ui';
import { localizeAppReason } from './index';
import { t } from '../i18n';
import { useLocale } from '../i18n/use-locale';
import { isCatalogApp, type HubApp } from '../model';

export function OpenAction({ app, onOpen, busy, stale = false }: { app: HubApp; onOpen?: (id: string) => void; busy: boolean; stale?: boolean }) {
  const locale = useLocale();
  const outdated = app.source === 'official' && stale;
  const enabled = !!onOpen && isCatalogApp(app) && app.installationState === 'installed' && app.canOpen === true && !busy && !outdated;
  const title = outdated
    ? t(locale, 'appControl.staleTitle')
    : app.openReason
      ? localizeAppReason(locale, app.openReason)
      : t(locale, enabled ? 'appControl.requestOpen' : 'appControl.openUnavailable');
  return (
    <IconButton
      variant="ghost"
      size="md"
      type="button"
      icon={<Icon name="external-link" />}
      label={t(locale, 'appControl.openFor', { name: app.name })}
      title={title}
      disabled={!enabled}
      onClick={() => onOpen?.(app.id)}
    />
  );
}
