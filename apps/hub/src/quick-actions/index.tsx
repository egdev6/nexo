import {
  AppIcon,
  Button,
  Cluster,
  EmptyState,
  Heading,
  Icon,
  IconButton,
  type IconName,
  Kbd,
  Notice,
  Panel,
  PanelBody,
  PanelFooter,
  PanelHeader,
  Spinner,
  Stack,
  StatusDot,
  Text,
  VisuallyHidden,
} from '@egdev/ui';
import { type CSSProperties, type KeyboardEvent, type Ref, useLayoutEffect, useRef, useState } from 'react';
import nexoLogo from '../../src-tauri/app-icon.svg';
import { t } from '../i18n';
import type { Language } from '../model';
import { accentVariables } from '../settings/palette';
import { useCoreBackdrop } from './use-core-backdrop';
import {
  actionBusy,
  actionElementId,
  type ActionState,
  angleOf,
  canRun,
  canShow,
  type LaunchPhase,
  useQuickActions,
  type WidgetApp,
} from './use-quick-actions';
import './quick-actions.css';

const listId = 'quick-actions-items';
const tileId = (index: number) => `quick-actions-app-${index}`;
const menuIcons = new Map<string, IconName>([
  ['play', 'play'],
  ['pause', 'pause'],
  ['note', 'pencil'],
  ['idea', 'lightbulb'],
  ['open', 'external-link'],
  ['settings', 'settings'],
  ['upload', 'upload'],
  ['download', 'download'],
]);
const angleStyle = (angle: number) => ({ '--qa-angle': `${angle}rad` }) as CSSProperties;
const monogram = (app: WidgetApp) => app.name.trim().charAt(0).toUpperCase();

function status(language: Language, app: WidgetApp, launchPhase?: LaunchPhase) {
  if (launchPhase === 'opening') return t(language, 'quickActions.opening', { app: app.name });
  if (app.connection) return t(language, app.connection.responsive ? 'quickActions.statusConnected' : 'quickActions.statusUnresponsive');
  return t(language, 'quickActions.statusClosed');
}

function AppStatus({ app, launchPhase }: { app: WidgetApp; launchPhase?: LaunchPhase }) {
  if (launchPhase === 'opening') return <StatusDot state="warning" />;
  if (!app.connection) return <StatusDot state="stopped" />;
  return <StatusDot state={app.connection.responsive ? 'running' : 'warning'} />;
}

function AppTile({
  app,
  index,
  angle,
  selected,
  language,
  launchPhase,
  onClick,
}: {
  app: WidgetApp;
  index: number;
  angle: number;
  selected: boolean;
  language: Language;
  launchPhase?: LaunchPhase;
  onClick: () => void;
}) {
  const [failedUrl, setFailedUrl] = useState<string>();
  const iconUrl = app.iconUrl === failedUrl ? undefined : app.iconUrl;
  const hasActions = app.actions.length > 0;
  const label = `${app.name}, ${status(language, app, launchPhase)}`;
  return (
    <div className="quick-actions-tile" role="presentation" data-selected={selected || undefined} style={angleStyle(angle)}>
      <IconButton
        id={tileId(index)}
        type="button"
        size="lg"
        variant="secondary"
        role="menuitem"
        tabIndex={-1}
        label={label}
        aria-label={label}
        title={label}
        icon={
          <svg className={iconUrl ? 'quick-actions-image' : 'quick-actions-monogram'} viewBox="0 0 16 16" aria-hidden="true">
            {iconUrl ? (
              <image href={iconUrl} width="16" height="16" preserveAspectRatio="xMidYMid slice" onError={() => setFailedUrl(iconUrl)} />
            ) : (
              <text x="8" y="8" textAnchor="middle" dominantBaseline="central">
                {monogram(app)}
              </text>
            )}
          </svg>
        }
        aria-current={selected || undefined}
        aria-haspopup={hasActions ? 'menu' : undefined}
        aria-expanded={hasActions ? selected : undefined}
        aria-controls={selected && hasActions ? listId : undefined}
        onClick={onClick}
      />
      <span className="quick-actions-dot">
        <AppStatus app={app} launchPhase={launchPhase} />
      </span>
    </div>
  );
}

function letButtonHandleEnter(event: KeyboardEvent<HTMLButtonElement>) {
  if (event.key === 'Enter' && !event.shiftKey) event.stopPropagation();
}

function ClosedAppMessage({ language, name, launchPhase }: { language: Language; name: string; launchPhase?: LaunchPhase }) {
  if (launchPhase === 'opening') {
    return (
      <Cluster gap={2} alignItems="center">
        <div role="progressbar" aria-label={t(language, 'quickActions.opening', { app: name })}>
          <Spinner />
        </div>
        <Text variant="body" foreground="secondary">
          {t(language, 'quickActions.openingHint')}
        </Text>
      </Cluster>
    );
  }
  if (launchPhase) {
    return <Notice tone="danger" size="sm" summary={t(language, `quickActions.${launchPhase}`, { app: name })} />;
  }
  return (
    <Text variant="body" foreground="secondary">
      {t(language, 'quickActions.closedHint')}
    </Text>
  );
}

function groupActions(items: WidgetApp['actions']) {
  const groups: { label?: string; start: number; items: WidgetApp['actions'] }[] = [];
  for (const [index, item] of items.entries()) {
    const group = groups.at(-1);
    const label = item.group?.trim() || undefined;
    if (group && group.label === label) group.items.push(item);
    else groups.push({ label, start: index, items: [item] });
  }
  return groups;
}

function ActionFeedback({ language, action }: { language: Language; action: ActionState | null }) {
  if (action?.phase === 'confirming') {
    const label = t(language, 'quickActions.resultPending');
    return (
      <Cluster gap={2} alignItems="center">
        <div role="progressbar" aria-label={label}>
          <Spinner />
        </div>
        <Text variant="body" foreground="secondary">
          {label}
        </Text>
      </Cluster>
    );
  }
  if (action?.phase === 'resultTimeout') return <Notice tone="warning" size="sm" summary={t(language, 'quickActions.resultTimeout')} />;
  if (action?.phase === 'result') {
    return (
      <Notice tone={action.ok ? 'success' : 'danger'} size="sm" summary={t(language, action.ok ? 'quickActions.resultOk' : 'quickActions.resultError')}>
        {action.message}
      </Notice>
    );
  }
  return null;
}

interface AppActionsProps {
  app: WidgetApp;
  language: Language;
  list: Ref<HTMLDivElement>;
  highlighted: number | undefined;
  failed: boolean;
  pending: boolean;
  launchPhase: LaunchPhase | undefined;
  action: ActionState | null;
  onHover: (app: WidgetApp, index: number, entering: boolean) => void;
  onRun: (app: WidgetApp, index: number) => void;
  onShow: (app: WidgetApp) => void;
  onLaunch: (app: WidgetApp) => void;
  onRetry: (app: WidgetApp) => void;
}

function AppActions({ app, language, list, highlighted, failed, pending, launchPhase, action, onHover, onRun, onShow, onLaunch, onRetry }: AppActionsProps) {
  const { name, connection, actions: items } = app;
  const open = t(language, 'quickActions.open', { app: name });
  const retryAction = action?.phase === 'connectFailed';
  return (
    <Panel tone="inherit">
      <PanelHeader>
        <Cluster alignItems="center" gap={2}>
          <AppIcon size="md" monogram={monogram(app)} src={app.iconUrl} />
          <Stack gap={0}>
            <Heading level={2} variant="compact">
              {name}
            </Heading>
            <Cluster alignItems="center" gap={1}>
              <AppStatus app={app} launchPhase={launchPhase} />
              <Text asChild variant="body" foreground="secondary">
                <span>{status(language, app, launchPhase)}</span>
              </Text>
            </Cluster>
          </Stack>
        </Cluster>
      </PanelHeader>
      <PanelBody>
        {failed && <Notice tone="danger" size="sm" summary={t(language, 'quickActions.failed')} />}
        <ActionFeedback language={language} action={action} />
        {(launchPhase || (!connection && !items.length && !action)) && <ClosedAppMessage language={language} name={name} launchPhase={launchPhase} />}
        {launchPhase !== 'opening' && items.length > 0 && (
          <div
            className="quick-actions-list"
            id={listId}
            ref={list}
            role="menu"
            tabIndex={0}
            aria-label={t(language, 'quickActions.actionsOf', { app: name })}
            aria-activedescendant={highlighted === undefined ? undefined : actionElementId(highlighted)}
            aria-busy={pending}
          >
            {groupActions(items).map(({ label, items: rows, start }) => (
              <fieldset className="quick-actions-group" aria-label={label} key={start}>
                {label && (
                  <Heading level={3} variant="compact">
                    {label}
                  </Heading>
                )}
                {rows.map((item, offset) => {
                  const index = start + offset;
                  const shortcut = index < 9 ? String(index + 1) : undefined;
                  const icon = item.icon ? menuIcons.get(item.icon) : undefined;
                  return (
                    <Button
                      key={actionElementId(index)}
                      className="quick-actions-control"
                      id={actionElementId(index)}
                      type="button"
                      size="sm"
                      variant={index === highlighted ? 'primary' : 'neutral'}
                      role="menuitem"
                      tabIndex={-1}
                      labelWrap
                      aria-label={item.label}
                      aria-current={index === highlighted || undefined}
                      disabled={!canRun(app) || !item.enabled || pending}
                      aria-keyshortcuts={shortcut}
                      onPointerEnter={() => onHover(app, index, true)}
                      onPointerLeave={() => onHover(app, index, false)}
                      onClick={() => onRun(app, index)}
                    >
                      <span className="quick-actions-row">
                        <span className="quick-actions-action-label">
                          {icon && <Icon name={icon} size="sm" />}
                          <span>{item.label}</span>
                        </span>
                        {shortcut && (
                          <span aria-hidden="true">
                            <Kbd>{shortcut}</Kbd>
                          </span>
                        )}
                      </span>
                    </Button>
                  );
                })}
              </fieldset>
            ))}
          </div>
        )}
        {connection && !items.length && !launchPhase && !action && (
          <Text variant="body" foreground="secondary">
            {t(language, 'quickActions.noActions')}
          </Text>
        )}
      </PanelBody>
      {!retryAction && connection?.capabilities.includes('show') && (
        <PanelFooter>
          <Button
            type="button"
            size="sm"
            variant="neutral"
            labelWrap
            aria-label={open}
            aria-keyshortcuts="Shift+Enter"
            disabled={!canShow(connection) || pending}
            onKeyDown={letButtonHandleEnter}
            onClick={() => onShow(app)}
          >
            {open} ·{' '}
            <span className="quick-actions-keys" aria-hidden="true">
              <Kbd>Shift</Kbd> <Kbd>Enter</Kbd>
            </span>
          </Button>
        </PanelFooter>
      )}
      {(retryAction || (!connection && app.launchable && launchPhase !== 'opening')) && (
        <PanelFooter>
          <Button
            type="button"
            size="sm"
            variant="primary"
            labelWrap
            aria-keyshortcuts="Enter"
            disabled={!canRun(app) || pending}
            onKeyDown={letButtonHandleEnter}
            onClick={() => (retryAction ? onRetry(app) : onLaunch(app))}
          >
            {launchPhase === 'connectFailed' ? t(language, 'quickActions.retry') : open}
          </Button>
        </PanelFooter>
      )}
    </Panel>
  );
}

export function QuickActions() {
  const { view, app, stage, wheel, list, aim, selectApp, hover, run, show, launch, retryAction, openSettings, finishMotion } = useQuickActions();
  const { opening, highlight, phase, motion, apps, launches, catalog } = view;
  const core = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const hasApp = !!app;
  const empty = !!opening && !hasApp && (catalog !== null || !opening.apps.some(({ enabled }) => enabled));
  const backdrop = useCoreBackdrop(stage, core, panel, motion === 'closing' ? null : opening, app?.id ?? (empty ? null : undefined));
  useLayoutEffect(() => {
    if (opening) (hasApp ? wheel.current : stage.current)?.focus({ preventScroll: true });
  }, [opening, hasApp, stage, wheel]);

  if (!opening) return null;
  const { language, side, accent, scale, opacity, generation } = opening;
  const selected = app ? apps.indexOf(app) : -1;
  const highlighted = highlight?.index;
  const action = view.action?.id === app?.id ? view.action : null;
  const launchPhaseFor = (id: string) => {
    const phase = view.action?.id === id ? view.action.phase : undefined;
    return phase === 'opening' || phase === 'connectFailed' || phase === 'launchFailed' ? phase : launches.get(id)?.phase;
  };
  const launchPhase = app && launchPhaseFor(app.id);
  const activeItem = app && highlighted !== undefined ? app.actions[highlighted] : undefined;
  const emptyTitle = t(language, 'quickActions.emptyConfig');
  const settings = t(language, 'quickActions.settings');
  const announcement = activeItem?.label ?? (app ? `${app.name}, ${status(language, app, launchPhase)}` : empty ? emptyTitle : '');
  const style = { ...accentVariables(accent), '--qa-scale': scale / 100, '--qa-opacity': `${opacity}%` } as CSSProperties;

  return (
    <div
      key={generation}
      className="quick-actions"
      data-motion={motion}
      inert={motion === 'closing'}
      ref={stage}
      tabIndex={-1}
      lang={language}
      style={style}
      onAnimationEnd={({ animationName, currentTarget, target }) => {
        if (currentTarget === target && animationName === 'quick-actions-exit') finishMotion(generation, 'closing');
      }}
    >
      <div className="quick-actions-core" ref={core} data-backdrop={backdrop.core}>
        <div className="quick-actions-core-content">
          <img src={nexoLogo} alt="Nexo" />
          {app && (
            <svg className="quick-actions-beam" style={angleStyle(angleOf(selected, apps.length))} viewBox="0 0 100 100" aria-hidden="true">
              <circle className="quick-actions-beam-base" cx="50" cy="50" r="45" fill="none" strokeWidth="1" />
              <path className="quick-actions-beam-tip" d="M89 28 A45 45 0 0 1 89 72" fill="none" strokeWidth="4" strokeLinecap="round" />
            </svg>
          )}
          <div className="quick-actions-gear">
            <IconButton
              type="button"
              icon={<Icon name="settings" />}
              label={settings}
              title={settings}
              size="md"
              variant="outline"
              onKeyDown={letButtonHandleEnter}
              onClick={openSettings}
            />
          </div>
        </div>
      </div>
      <div
        className="quick-actions-ring"
        onAnimationEnd={({ animationName, currentTarget, target }) => {
          if (currentTarget === target && animationName === 'quick-actions-ring-enter') finishMotion(generation, 'entering');
        }}
      >
        <div className="quick-actions-track" aria-hidden="true" />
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
            {apps.map((entry, index) => (
              <AppTile
                key={entry.id}
                app={entry}
                index={index}
                angle={angleOf(index, apps.length)}
                selected={index === selected}
                language={language}
                launchPhase={launchPhaseFor(entry.id)}
                onClick={() => {
                  selectApp(entry.id);
                  wheel.current?.focus({ preventScroll: true });
                  if (!entry.connection && !entry.actions.length) launch(entry);
                }}
              />
            ))}
          </div>
        )}
      </div>
      <div className="quick-actions-panel" ref={panel} data-side={side} data-backdrop={hasApp || empty ? backdrop.panel : undefined}>
        {app ? (
          <AppActions
            app={app}
            language={language}
            list={list}
            highlighted={highlighted}
            pending={phase === 'pending' || actionBusy(view.action)}
            failed={phase === 'failed'}
            launchPhase={launchPhase}
            action={action}
            onRun={run}
            onHover={hover}
            onShow={show}
            onLaunch={launch}
            onRetry={retryAction}
          />
        ) : (
          empty && (
            <EmptyState
              title={emptyTitle}
              description={t(language, 'quickActions.emptyConfigHint')}
              actions={
                <Button type="button" size="sm" variant="primary" labelWrap onClick={openSettings}>
                  {t(language, 'quickActions.configure')}
                </Button>
              }
            />
          )
        )}
      </div>
      <VisuallyHidden role="status" aria-live="polite" aria-atomic="true">
        {announcement}
      </VisuallyHidden>
    </div>
  );
}
