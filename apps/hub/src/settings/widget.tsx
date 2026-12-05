import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
  Field,
  FieldMessage,
  Heading,
  Notice,
  Panel,
  PanelBody,
  PanelHeader,
  Slider,
  Spinner,
  Stack,
  Surface,
  Switch,
} from '@egdev/ui';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { useEffect, useId, useState } from 'react';
import { formatNumber, intlLocale, t } from '../i18n';
import { useLocale } from '../i18n/use-locale';
import type { HubSettings, Language, QuickActionsApp, QuickActionsAppSetting } from '../model';
import { QuickActionsSettings } from './quick-actions';

const MIN_SCALE = 75;
const MAX_SCALE = 150;

function WidgetScale({ scale, onChange }: { scale: number; onChange: (value: number) => void }) {
  const id = useId();
  const locale = useLocale();
  const label = t(locale, 'settings.scaleLabel');
  const percent = (value: number) => `${formatNumber(locale, value)} %`;
  return (
    <section className="settings__group" aria-labelledby={id}>
      <Panel variant="banded">
        <PanelHeader>
          <Heading level={2} variant="compact" foreground="default" id={id}>
            {t(locale, 'settings.scale')}
          </Heading>
        </PanelHeader>
        <PanelBody>
          <div className="settings__widget-scale">
            <div>
              <Field label={label} readout={percent(scale)}>
                <Slider label={label} min={MIN_SCALE} max={MAX_SCALE} step={5} value={scale} valueText={percent} onValueChange={onChange} />
              </Field>
              <div className="settings__widget-scale-ends" aria-hidden="true">
                <FieldMessage>{percent(MIN_SCALE)}</FieldMessage>
                <FieldMessage>{percent(MAX_SCALE)}</FieldMessage>
              </div>
            </div>
            <Surface tone="well" radius="md" padding="none">
              <div className="settings__widget-preview">
                <svg className="settings__widget-ring" role="img" viewBox="0 0 64 64" style={{ transform: `scale(${scale / 100})` }}>
                  <title>{t(locale, 'settings.scalePreviewAria')}</title>
                  <circle cx="32" cy="32" r="24" fill="none" stroke="var(--color-border-control)" strokeWidth="var(--icon-stroke)" />
                  <circle cx="32" cy="32" r="8" fill="var(--color-surface-2)" />
                  <path d="M32 32h24" stroke="var(--color-fg-brand-default)" strokeWidth="var(--icon-stroke)" />
                  <circle cx="32" cy="8" r="5" fill="var(--color-fg-muted)" />
                  <circle cx="20" cy="53" r="5" fill="var(--color-fg-muted)" />
                  <circle cx="56" cy="32" r="5" fill="var(--color-fg-brand-default)" />
                </svg>
              </div>
            </Surface>
          </div>
        </PanelBody>
      </Panel>
    </section>
  );
}

const sourceKeys = {
  catalog: 'settings.widgetSourceCatalog',
  private: 'settings.widgetSourcePrivate',
  local: 'settings.widgetSourceLocal',
  connected: 'settings.widgetSourceConnected',
} as const;

function lastSeen(locale: Language, seenAt: string | undefined) {
  if (!seenAt) return undefined;
  const elapsed = Math.max(0, Math.floor((Date.now() - Date.parse(seenAt)) / 1000));
  if (!Number.isFinite(elapsed)) return undefined;
  const relative = new Intl.RelativeTimeFormat(intlLocale(locale));
  if (elapsed >= 86400) return relative.format(-Math.floor(elapsed / 86400), 'day');
  if (elapsed >= 3600) return relative.format(-Math.floor(elapsed / 3600), 'hour');
  if (elapsed >= 60) return relative.format(-Math.floor(elapsed / 60), 'minute');
  return relative.format(-elapsed, 'second');
}

function WidgetAppRow({
  app,
  setting,
  onChange,
}: {
  app: QuickActionsApp;
  setting: QuickActionsAppSetting | undefined;
  onChange: (entry: QuickActionsAppSetting) => void;
}) {
  const locale = useLocale();
  const stateKey = app.connected
    ? app.responsive
      ? 'settings.widgetStateConnected'
      : 'settings.widgetStateUnresponsive'
    : app.actions === null
      ? 'settings.widgetStateNeverOpened'
      : 'settings.widgetStateClosed';
  const menuLabel = t(locale, 'app.reportedMenu');
  const when = lastSeen(locale, app.seenAt);

  function toggleAction(id: string, enabled: boolean) {
    if (!setting?.enabled) return;
    const disabledActions = enabled ? setting.disabledActions.filter((actionId) => actionId !== id) : [...setting.disabledActions, id];
    onChange({ ...setting, disabledActions });
  }

  const source = app.source === 'private' && app.sourceLabel ? t(locale, 'sources.attribution', { name: app.sourceLabel }) : t(locale, sourceKeys[app.source]);
  return (
    <li>
      <Field layout="choice-trailing" label={app.name} hint={`${source} · ${t(locale, stateKey)}`}>
        <Switch
          aria-label={t(locale, 'settings.widgetToggleApp', { app: app.name })}
          checked={setting?.enabled ?? false}
          onCheckedChange={(enabled) => onChange({ id: app.id, enabled, disabledActions: setting?.disabledActions ?? [] })}
        />
      </Field>
      {setting?.enabled && (
        <Collapsible defaultOpen>
          <CollapsibleTrigger aria-label={`${menuLabel} · ${app.name}`}>{menuLabel}</CollapsibleTrigger>
          <CollapsibleContent padding="sm">
            <Stack gap={2}>
              {when !== undefined && <FieldMessage>{t(locale, 'settings.widgetActionsSeen', { when })}</FieldMessage>}
              {app.actions === null ? (
                <FieldMessage>{t(locale, 'settings.widgetActionsUnknown')}</FieldMessage>
              ) : app.actions.length === 0 ? (
                <FieldMessage>{t(locale, 'settings.widgetActionsNone')}</FieldMessage>
              ) : (
                app.actions.map((action) => (
                  <Field key={action.id} layout="choice-trailing" label={action.label}>
                    <Switch
                      aria-label={t(locale, 'settings.widgetToggleAction', { action: action.label })}
                      checked={!setting.disabledActions.includes(action.id)}
                      onCheckedChange={(enabled) => toggleAction(action.id, enabled)}
                    />
                  </Field>
                ))
              )}
            </Stack>
          </CollapsibleContent>
        </Collapsible>
      )}
    </li>
  );
}

type AppsState = { status: 'loading' | 'error' } | { status: 'ready'; apps: QuickActionsApp[] };

function WidgetApps({
  preferences,
  registryRevision,
  onChange,
}: {
  preferences: QuickActionsAppSetting[];
  registryRevision?: number;
  onChange: (entries: QuickActionsAppSetting[]) => void;
}) {
  const id = useId();
  const locale = useLocale();
  const native = isTauri();
  const [state, setState] = useState<AppsState>(native ? { status: 'loading' } : { status: 'ready', apps: [] });
  // biome-ignore lint/correctness/useExhaustiveDependencies: The existing registry subscription's revision invalidates this argumentless query.
  useEffect(() => {
    if (!native) return;
    let current = true;
    void invoke<QuickActionsApp[]>('quick_actions_apps')
      .then((apps) => {
        if (current) setState({ status: 'ready', apps });
      })
      .catch(() => {
        if (current) setState({ status: 'error' });
      });
    return () => {
      current = false;
    };
  }, [native, registryRevision]);

  const configured = new Map(preferences.map((entry) => [entry.id, entry]));
  function changeApp(next: QuickActionsAppSetting) {
    onChange(configured.has(next.id) ? preferences.map((entry) => (entry.id === next.id ? next : entry)) : [...preferences, next]);
  }

  return (
    <section className="settings__group" aria-labelledby={id} aria-busy={state.status === 'loading'}>
      <Panel variant="banded">
        <PanelHeader>
          <Heading level={2} variant="compact" foreground="default" id={id}>
            {t(locale, 'settings.widgetApps')}
          </Heading>
          {state.status === 'ready' && (
            <FieldMessage role="status">
              {t(locale, 'settings.widgetAppsCount', {
                enabled: state.apps.filter((app) => configured.get(app.id)?.enabled).length,
                total: state.apps.length,
              })}
            </FieldMessage>
          )}
        </PanelHeader>
        <PanelBody>
          {state.status === 'loading' && <Spinner size="sm" />}
          {state.status === 'error' && <Notice tone="danger" size="sm" summary={t(locale, 'settings.widgetAppsError')} />}
          {state.status === 'ready' &&
            (state.apps.length === 0 ? (
              <FieldMessage>{t(locale, 'settings.widgetAppsEmpty')}</FieldMessage>
            ) : (
              <Stack gap={2}>
                <FieldMessage>{t(locale, 'settings.widgetAppsHint')}</FieldMessage>
                <ul className="settings__widget-apps">
                  {state.apps.map((app) => (
                    <WidgetAppRow key={app.id} app={app} setting={configured.get(app.id)} onChange={changeApp} />
                  ))}
                </ul>
              </Stack>
            ))}
        </PanelBody>
      </Panel>
    </section>
  );
}

type Preferences = Pick<HubSettings, 'quickActionsShortcut' | 'quickActionsMode' | 'quickActionsScale' | 'quickActionsApps'>;

export function WidgetSettings({
  settings,
  update,
  registryRevision,
}: {
  settings: Preferences;
  update: <K extends keyof Preferences>(key: K, value: HubSettings[K]) => void;
  registryRevision?: number;
}) {
  const locale = useLocale();
  return (
    <>
      <div className="settings__group">
        <Notice tone="info" size="sm" summary={t(locale, 'settings.widgetDefaultNote')} />
      </div>
      <QuickActionsSettings
        shortcut={settings.quickActionsShortcut}
        mode={settings.quickActionsMode}
        onShortcutChange={(shortcut) => update('quickActionsShortcut', shortcut)}
        onModeChange={(mode) => update('quickActionsMode', mode)}
      />
      <WidgetScale scale={settings.quickActionsScale} onChange={(scale) => update('quickActionsScale', scale)} />
      <WidgetApps preferences={settings.quickActionsApps} registryRevision={registryRevision} onChange={(apps) => update('quickActionsApps', apps)} />
    </>
  );
}
