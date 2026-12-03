import {
  AppIcon,
  Button,
  Cluster,
  EmptyState,
  Heading,
  Kbd,
  Notice,
  Panel,
  PanelBody,
  PanelFooter,
  PanelHeader,
  Stack,
  StatusDot,
  Surface,
  Text,
  VisuallyHidden,
} from '@egdev/ui';
import { type CSSProperties, type Ref, useLayoutEffect } from 'react';
import nexoLogo from '../../src-tauri/app-icon.svg';
import { t } from '../i18n';
import type { Language } from '../model';
import { accentVariables } from '../settings/palette';
import type { RegistryApp } from '../shell/registry';
import { actionsOf, angleOf, canShow, useQuickActions } from './use-quick-actions';
import './quick-actions.css';

const listId = 'quick-actions-items';
const tileId = (index: number) => `quick-actions-app-${index}`;
const itemId = (index: number) => `quick-actions-item-${index}`;
const angleStyle = (angle: number) => ({ '--qa-angle': `${angle}rad` }) as CSSProperties;
const monogram = (app: RegistryApp) => app.app.name.trim().charAt(0).toUpperCase();
const status = (language: Language, app: RegistryApp) => t(language, app.responsive ? 'quickActions.statusConnected' : 'quickActions.statusUnresponsive');

function AppStatus({ app }: { app: RegistryApp }) {
  return <StatusDot state={app.responsive ? 'running' : 'warning'} />;
}

interface AppActionsProps {
  app: RegistryApp;
  language: Language;
  list: Ref<HTMLDivElement>;
  highlighted: number | undefined;
  failed: boolean;
  pending: boolean;
  onHover: (app: RegistryApp, index: number, entering: boolean) => void;
  onRun: (app: RegistryApp, index: number) => void;
  onShow: (app: RegistryApp) => void;
}

function AppActions({ app, language, list, highlighted, failed, pending, onHover, onRun, onShow }: AppActionsProps) {
  const name = app.app.name;
  const items = actionsOf(app);
  const open = t(language, 'quickActions.open', { app: name });
  return (
    <Panel tone="overlay">
      <PanelHeader>
        <Cluster alignItems="center" gap={2}>
          <AppIcon size="md" monogram={monogram(app)} />
          <Stack gap={0}>
            <Heading level={2} variant="compact">
              {name}
            </Heading>
            <Cluster alignItems="center" gap={1}>
              <AppStatus app={app} />
              <Text asChild variant="body" foreground="secondary">
                <span>{status(language, app)}</span>
              </Text>
            </Cluster>
          </Stack>
        </Cluster>
      </PanelHeader>
      <PanelBody>
        {failed && <Notice tone="danger" size="sm" summary={t(language, 'quickActions.failed')} />}
        {items.length ? (
          <div
            className="quick-actions-list"
            id={listId}
            ref={list}
            role="menu"
            tabIndex={0}
            aria-label={t(language, 'quickActions.actionsOf', { app: name })}
            aria-activedescendant={highlighted === undefined ? undefined : itemId(highlighted)}
            aria-busy={pending}
          >
            {items.map((item, index) => {
              const shortcut = index < 9 ? String(index + 1) : undefined;
              return (
                <Button
                  // biome-ignore lint/suspicious/noArrayIndexKey: An app can report duplicate item IDs within a menu revision.
                  key={`${item.id}-${index}`}
                  className="quick-actions-control"
                  id={itemId(index)}
                  type="button"
                  size="sm"
                  variant={index === highlighted ? 'primary' : 'neutral'}
                  role="menuitem"
                  tabIndex={-1}
                  labelWrap
                  aria-label={item.label}
                  aria-current={index === highlighted || undefined}
                  disabled={!app.responsive || !item.enabled || pending}
                  aria-keyshortcuts={shortcut}
                  onPointerEnter={() => onHover(app, index, true)}
                  onPointerLeave={() => onHover(app, index, false)}
                  onClick={() => onRun(app, index)}
                >
                  <span className="quick-actions-row">
                    <span>{item.label}</span>
                    {shortcut && (
                      <span aria-hidden="true">
                        <Kbd>{shortcut}</Kbd>
                      </span>
                    )}
                  </span>
                </Button>
              );
            })}
          </div>
        ) : (
          <Text variant="body" foreground="secondary">
            {t(language, 'quickActions.noActions')}
          </Text>
        )}
      </PanelBody>
      {app.capabilities.includes('show') && (
        <PanelFooter>
          <Button
            type="button"
            size="sm"
            variant="neutral"
            labelWrap
            aria-label={open}
            aria-keyshortcuts="Shift+Enter"
            disabled={!canShow(app) || pending}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && !event.shiftKey) event.stopPropagation();
            }}
            onClick={() => onShow(app)}
          >
            {open} ·{' '}
            <span className="quick-actions-keys" aria-hidden="true">
              <Kbd>Shift</Kbd> <Kbd>Enter</Kbd>
            </span>
          </Button>
        </PanelFooter>
      )}
    </Panel>
  );
}

export function QuickActions() {
  const { view, app, stage, wheel, list, aim, selectApp, hover, run, show } = useQuickActions();
  const { opening, highlight, phase } = view;
  const { apps } = view.registry;
  const hasApp = !!app;
  useLayoutEffect(() => {
    if (opening) (hasApp ? wheel.current : stage.current)?.focus({ preventScroll: true });
  }, [opening, hasApp, stage, wheel]);

  if (!opening) return null;
  const { language, side, accent } = opening;
  const selected = app ? apps.indexOf(app) : -1;
  const highlighted = highlight?.index;
  const activeItem = app && highlighted !== undefined ? actionsOf(app)[highlighted] : undefined;
  const announcement = activeItem?.label ?? (app ? `${app.app.name}, ${status(language, app)}` : t(language, 'quickActions.empty'));

  return (
    <div className="quick-actions" ref={stage} tabIndex={-1} lang={language} style={accentVariables(accent)}>
      {app && <div className="quick-actions-halo" aria-hidden="true" />}
      {app && <div className="quick-actions-track" aria-hidden="true" />}
      <div className="quick-actions-core">
        <img src={nexoLogo} alt="Nexo" />
        {app && (
          <svg className="quick-actions-beam" style={angleStyle(angleOf(selected, apps.length))} viewBox="0 0 100 100" aria-hidden="true">
            <circle className="quick-actions-beam-base" cx="50" cy="50" r="45" fill="none" strokeWidth="1" />
            <path className="quick-actions-beam-tip" d="M89 28 A45 45 0 0 1 89 72" fill="none" strokeWidth="4" strokeLinecap="round" />
          </svg>
        )}
      </div>
      {app && (
        <div
          className="quick-actions-wheel"
          ref={wheel}
          role="menu"
          tabIndex={0}
          aria-label={t(language, 'quickActions.aria')}
          aria-activedescendant={tileId(selected)}
          onPointerMove={({ clientX, clientY }) => aim(clientX, clientY)}
        >
          {apps.map((entry, index) => {
            const current = index === selected;
            const hasActions = actionsOf(entry).length > 0;
            const label = `${entry.app.name}, ${status(language, entry)}`;
            return (
              <div
                className="quick-actions-tile"
                key={entry.app.id}
                role="presentation"
                data-selected={current || undefined}
                style={angleStyle(angleOf(index, apps.length))}
              >
                <Button
                  className="quick-actions-control"
                  id={tileId(index)}
                  type="button"
                  size="sm"
                  variant="neutral"
                  role="menuitem"
                  tabIndex={-1}
                  aria-label={label}
                  title={label}
                  aria-current={current || undefined}
                  aria-haspopup={hasActions ? 'menu' : undefined}
                  aria-expanded={hasActions ? current : undefined}
                  aria-controls={current && hasActions ? listId : undefined}
                  onClick={() => {
                    selectApp(entry.app.id);
                    wheel.current?.focus({ preventScroll: true });
                  }}
                >
                  <AppIcon size="sm" monogram={monogram(entry)} />
                </Button>
                <span className="quick-actions-dot">
                  <AppStatus app={entry} />
                </span>
              </div>
            );
          })}
        </div>
      )}
      <div className="quick-actions-panel" data-side={side}>
        {app ? (
          <AppActions
            app={app}
            language={language}
            list={list}
            highlighted={highlighted}
            pending={phase === 'pending'}
            failed={phase === 'failed'}
            onRun={run}
            onHover={hover}
            onShow={show}
          />
        ) : (
          <Surface tone="overlay" radius="xl">
            <EmptyState title={t(language, 'quickActions.empty')} description={t(language, 'quickActions.emptyHint')} />
          </Surface>
        )}
      </div>
      <VisuallyHidden role="status" aria-live="polite" aria-atomic="true">
        {announcement}
      </VisuallyHidden>
    </div>
  );
}
