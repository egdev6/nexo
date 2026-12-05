import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  Badge,
  Button,
  Cluster,
  EmptyState,
  Heading,
  Icon,
  ListItem,
  ListItemActions,
  ListItemBody,
  ListItemContent,
  ListItemFooter,
  ListItemMedia,
  ListItemMeta,
  ListItemTitle,
  Notice,
  Panel,
  PanelBody,
  PanelFooter,
  PanelHeader,
  Stack,
  Text,
} from '@egdev/ui';
import { useId, useRef, useState } from 'react';
import { removeSource, type SourceRow } from '../catalog/private-sources';
import type { PrivateSourcesView } from '../catalog/use-private-catalog';
import { formatNumber, t, type MessageKey } from '../i18n';
import { useLocale } from '../i18n/use-locale';
import { appsCount, SourceDate, SourceStateBadge, SourceWarnings } from './source-details';
import { SourceDialog } from './source-dialog';
import { formattedKey, sourceError, sourceHost, sourceStateMessage } from './source-messages';
import nexoLogo from '../../src-tauri/app-icon.svg';

type Modal = { kind: 'add' } | { kind: 'review' | 'remove'; row: SourceRow };
const limit = 8;

function PrivateRow({ row, onReview, onRemove }: { row: SourceRow; onReview: (button: HTMLElement) => void; onRemove: (button: HTMLElement) => void }) {
  const locale = useLocale();
  const name = { name: row.label };
  const state = sourceStateMessage(locale, row.state, row.keyId);
  return (
    <ListItem variant="row" asChild>
      <li>
        <ListItemBody>
          <ListItemMedia>
            <Icon name="inbox" />
          </ListItemMedia>
          <ListItemContent>
            <Cluster gap={2}>
              <ListItemTitle level={3}>{row.label}</ListItemTitle>
              <SourceStateBadge state={row.state} />
            </Cluster>
          </ListItemContent>
          <ListItemActions>
            <Button
              variant={row.state.kind === 'verified' ? 'neutral' : 'secondary'}
              size="sm"
              type="button"
              aria-label={t(locale, 'sources.reviewFor', name)}
              onClick={(event) => onReview(event.currentTarget)}
            >
              {t(locale, 'sources.review')}
            </Button>
            <Button
              variant="neutral"
              size="sm"
              type="button"
              aria-label={t(locale, 'sources.removeFor', name)}
              onClick={(event) => onRemove(event.currentTarget)}
            >
              {t(locale, 'sources.remove')}
            </Button>
          </ListItemActions>
        </ListItemBody>
        <ListItemFooter>
          <Stack gap={1}>
            <ListItemMeta>
              {state.summary} · {row.location.type === 'url' ? sourceHost(row.location.value) : t(locale, 'sources.file')}
            </ListItemMeta>
            {row.copy && (
              <ListItemMeta>
                {t(locale, row.state.kind === 'verified' ? 'sources.catalogDate' : 'sources.servedCopy')} <SourceDate value={row.copy.generatedAt} />
              </ListItemMeta>
            )}
            <ListItemMeta>
              {t(locale, 'sources.keyId')} <code className="source-code">{formattedKey(row.keyId)}</code> · <span>{appsCount(locale, row.apps)}</span>
            </ListItemMeta>
            <ListItemMeta>
              {t(locale, 'sources.checkedAt')}: {row.checkedAt ? <SourceDate value={row.checkedAt} /> : t(locale, 'sources.notChecked')}
            </ListItemMeta>
            {state.detail && (
              <Text variant="body" foreground="secondary">
                {state.detail}
              </Text>
            )}
            <SourceWarnings warnings={row.warnings} />
          </Stack>
        </ListItemFooter>
      </li>
    </ListItem>
  );
}

function RemoveSourceDialog({ row, host, onClose, onRemoved }: { row: SourceRow; host?: HTMLElement | null; onClose: () => void; onRemoved: () => void }) {
  const locale = useLocale();
  const [pending, setPending] = useState(false);
  const busy = useRef(false);
  const [error, setError] = useState<MessageKey | null>(null);

  async function remove() {
    if (busy.current) return;
    busy.current = true;
    setPending(true);
    setError(null);
    try {
      await removeSource(row.id);
      onRemoved();
    } catch (reason) {
      setError(sourceError(reason));
    } finally {
      busy.current = false;
      setPending(false);
    }
  }

  return (
    <AlertDialog
      open
      pending={pending}
      onOpenChange={(open) => {
        if (!open && !busy.current) onClose();
      }}
    >
      <AlertDialogContent
        container={host ?? null}
        tone="danger"
        title={t(locale, 'sources.removeTitle', { name: row.label })}
        description={t(locale, 'sources.removeHint')}
        actions={
          <>
            <AlertDialogCancel asChild>
              <Button type="button" variant="neutral" size="sm" disabled={pending}>
                {t(locale, 'sources.cancel')}
              </Button>
            </AlertDialogCancel>
            <AlertDialogAction asChild>
              <Button
                type="button"
                variant="primary"
                size="sm"
                disabled={pending}
                loading={pending}
                onClick={(event) => {
                  event.preventDefault();
                  void remove();
                }}
              >
                {t(locale, pending ? 'sources.removing' : 'sources.removeConfirm')}
              </Button>
            </AlertDialogAction>
          </>
        }
      >
        {error && <Notice tone="danger" size="sm" summary={t(locale, error)} />}
      </AlertDialogContent>
    </AlertDialog>
  );
}

export function SourcesSettings({ model, host }: { model?: PrivateSourcesView; host?: HTMLElement | null }) {
  const locale = useLocale();
  const tr = (key: MessageKey) => t(locale, key);
  const id = useId();
  const [modal, setModal] = useState<Modal | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [refreshError, setRefreshError] = useState<MessageKey | null>(null);
  const refreshBusy = useRef(false);
  const trigger = useRef<HTMLElement | null>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const rows = model?.rows ?? [];
  const selected = modal && modal.kind !== 'add' ? (rows.find(({ id }) => id === modal.row.id) ?? modal.row) : undefined;
  const listReady = model?.rows != null;

  function open(next: Modal, button: HTMLElement) {
    trigger.current = button;
    setModal(next);
  }

  function close() {
    setModal(null);
    // These modals have multiple launch controls; a removed row falls back to Add.
    const previous = trigger.current;
    window.setTimeout(() => {
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return;
      (previous?.isConnected ? previous : addButton.current)?.focus({ preventScroll: true });
    }, 0);
  }

  function saved() {
    close();
    model?.reload();
  }

  async function checkAll() {
    if (!model || refreshBusy.current) return;
    refreshBusy.current = true;
    setRefreshing(true);
    setRefreshError(null);
    try {
      await model.refresh();
    } catch (error) {
      setRefreshError(sourceError(error));
    } finally {
      refreshBusy.current = false;
      setRefreshing(false);
    }
  }

  return (
    <Stack gap={3}>
      <Notice tone="info" summary={tr('sources.intro')} />
      {refreshError && <Notice tone="danger" size="sm" summary={tr(refreshError)} />}
      <section aria-labelledby={id}>
        <Panel variant="banded">
          <PanelHeader>
            <Cluster gap={2} justifyContent="between">
              <Heading level={2} variant="compact" id={id}>
                {tr('sources.heading')}
              </Heading>
              {listReady && (
                <Text variant="body" foreground="secondary">
                  {t(locale, 'sources.sourceCount', { count: formatNumber(locale, rows.length), limit })}
                </Text>
              )}
            </Cluster>
          </PanelHeader>
          <PanelBody>
            <Stack gap={3}>
              <Stack asChild gap={2}>
                <ul className="source-list" aria-label={tr('sources.heading')}>
                  <ListItem variant="row" asChild>
                    <li>
                      <ListItemBody>
                        <ListItemMedia>
                          <img src={nexoLogo} alt="" />
                        </ListItemMedia>
                        <ListItemContent>
                          <Cluster gap={2}>
                            <ListItemTitle level={3}>{tr('sources.official')}</ListItemTitle>
                            <Badge>{tr('sources.officialBadge')}</Badge>
                          </Cluster>
                        </ListItemContent>
                      </ListItemBody>
                      <ListItemFooter>
                        <ListItemMeta>{tr('sources.officialReadOnly')}</ListItemMeta>
                      </ListItemFooter>
                    </li>
                  </ListItem>
                  {rows.map((row) => (
                    <PrivateRow
                      key={row.id}
                      row={row}
                      onReview={(button) => open({ kind: 'review', row }, button)}
                      onRemove={(button) => open({ kind: 'remove', row }, button)}
                    />
                  ))}
                </ul>
              </Stack>
              {model?.listFailed ? (
                <Notice
                  tone="danger"
                  size="sm"
                  summary={tr('sources.listFailed')}
                  actions={
                    <Button type="button" variant="neutral" size="sm" onClick={model.reload}>
                      {tr('common.retry')}
                    </Button>
                  }
                />
              ) : model && !listReady ? (
                <Text asChild variant="body" foreground="secondary">
                  <span role="status">{tr('sources.loading')}</span>
                </Text>
              ) : !rows.length ? (
                <EmptyState level={3} icon="inbox" title={tr('sources.empty')} description={tr('sources.emptyHint')} />
              ) : null}
            </Stack>
          </PanelBody>
          <PanelFooter>
            <Cluster gap={2}>
              <Button
                ref={addButton}
                type="button"
                variant="primary"
                size="sm"
                disabled={!listReady || rows.length >= limit}
                onClick={(event) => open({ kind: 'add' }, event.currentTarget)}
              >
                {tr('sources.add')}
              </Button>
              <Button type="button" variant="neutral" size="sm" disabled={!rows.length || refreshing} loading={refreshing} onClick={() => void checkAll()}>
                {tr(refreshing ? 'sources.checking' : 'sources.checkAll')}
              </Button>
            </Cluster>
          </PanelFooter>
        </Panel>
      </section>
      <Text variant="body" foreground="secondary">
        {tr('sources.foot')}
      </Text>
      {modal?.kind === 'remove' && selected ? (
        <RemoveSourceDialog host={host} row={selected} onClose={close} onRemoved={saved} />
      ) : modal && model ? (
        <SourceDialog
          host={host}
          row={selected}
          onClose={close}
          onSaved={saved}
          onRemove={() => {
            if (selected) setModal({ kind: 'remove', row: selected });
          }}
          onRefresh={() => model.refresh(selected?.id)}
        />
      ) : null}
    </Stack>
  );
}
