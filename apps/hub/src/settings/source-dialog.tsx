import { Button, Cluster, Dialog, DialogContent, Field, FieldMessage, Input, Notice, SelectTile, Spinner, Stack, Text, Textarea } from '@egdev/ui';
import { useEffect, useId, useLayoutEffect, useRef, useState, type FormEvent } from 'react';
import {
  checkSource,
  confirmSource,
  pickSourceFile,
  type CheckRequest,
  type SourceKeyInput,
  type SourcePick,
  type SourcePreview,
  type SourceRow,
} from '../catalog/private-sources';
import { t, type MessageKey } from '../i18n';
import { useLocale } from '../i18n/use-locale';
import { FullKey, SourceAppsDetails, SourceDate, SourceKeyIds, SourceStateBadge } from './source-details';
import { formattedKey, pastedKeyId, sourceError, sourceStateMessage, suggestedSourceLabel } from './source-messages';

interface Props {
  host?: HTMLElement | null;
  row?: SourceRow;
  onClose: () => void;
  onSaved: () => void;
  onRemove: () => void;
  onRefresh: () => Promise<void>;
}

type Step = { kind: 'form' } | { kind: 'checking' } | { kind: 'preview'; value: SourcePreview };
type Pending = 'pick' | 'confirm' | 'refresh';

function SourceLocation({ location, generatedAt }: { location: SourcePreview['location']; generatedAt?: string }) {
  const locale = useLocale();
  return (
    <dl className="source-attributes">
      <div>
        <dt>{t(locale, location.type === 'url' ? 'sources.web' : 'sources.file')}</dt>
        <dd>
          <code className="source-code">{location.value}</code>
        </dd>
      </div>
      {generatedAt && (
        <div>
          <dt>{t(locale, 'sources.catalogDate')}</dt>
          <dd>
            <SourceDate value={generatedAt} /> UTC
          </dd>
        </div>
      )}
    </dl>
  );
}

export function SourceDialog({ host, row, onClose, onSaved, onRemove, onRefresh }: Props) {
  const locale = useLocale();
  const tr = (key: MessageKey) => t(locale, key);
  const formId = useId();
  const [reviewKey, setReviewKey] = useState(row?.state.kind === 'keyChanged');
  const [locationType, setLocationType] = useState<'url' | 'file'>('url');
  const [url, setUrl] = useState('');
  const [catalogFile, setCatalogFile] = useState<SourcePick | null>(null);
  const [keyText, setKeyText] = useState('');
  const [keyFile, setKeyFile] = useState<SourcePick | null>(null);
  const [label, setLabel] = useState('');
  const [step, setStep] = useState<Step>({ kind: 'form' });
  const [error, setError] = useState<{ summary: string; detail?: string } | null>(null);
  const [pending, setPending] = useState<Pending | null>(null);
  const busy = useRef(false);
  const attempt = useRef<AbortController | null>(null);
  const stageFocus = useRef<HTMLElement | null>(null);
  const previousStep = useRef(step.kind);
  const keyId = keyFile?.keyId ?? pastedKeyId(keyText);
  const details = !!row && !reviewKey;
  const name = row?.label ?? '';

  useEffect(() => () => attempt.current?.abort(), []);
  useLayoutEffect(() => {
    // Radix handles initial modal focus; later screens stay in the same focus scope.
    if (previousStep.current !== step.kind) {
      previousStep.current = step.kind;
      stageFocus.current?.focus({ preventScroll: true });
    }
  }, [step.kind]);

  async function run(kind: Pending, action: () => Promise<void>) {
    if (busy.current) return;
    busy.current = true;
    setPending(kind);
    setError(null);
    try {
      await action();
    } catch (reason) {
      setError({ summary: tr(sourceError(reason)) });
    } finally {
      busy.current = false;
      setPending(null);
    }
  }

  function pick(kind: 'catalog' | 'key') {
    void run('pick', async () => {
      const file = await pickSourceFile(kind);
      if (!file) return;
      if (kind === 'catalog') setCatalogFile(file);
      else {
        setKeyFile(file);
        setKeyText('');
      }
    });
  }

  const location =
    locationType === 'url'
      ? url.trim()
        ? { type: 'url' as const, value: url.trim() }
        : null
      : catalogFile && { type: 'file' as const, token: catalogFile.token };
  const key: SourceKeyInput | null = keyFile ? { type: 'file', token: keyFile.token } : keyId ? { type: 'text', value: keyText.trim() } : null;
  const request: CheckRequest | null = key && (row ? { sourceId: row.id, key } : location && { location, key });
  const labelLength = Array.from(label.trim()).length;
  const validLabel = labelLength >= 1 && labelLength <= 60;

  async function check(event: FormEvent) {
    event.preventDefault();
    if (!request || !keyId || attempt.current || busy.current) return;
    const controller = new AbortController();
    attempt.current = controller;
    setError(null);
    setStep({ kind: 'checking' });
    try {
      const result = await checkSource(request, () => controller.signal.aborted);
      if (controller.signal.aborted || !result) return;
      if (result.status === 'preview') {
        setLabel((value) => value || suggestedSourceLabel(result.location.type, result.location.value, catalogFile?.name));
        setStep({ kind: 'preview', value: result });
      } else {
        setError(sourceStateMessage(locale, result.state, keyId, true));
        setStep({ kind: 'form' });
      }
    } catch (reason) {
      if (!controller.signal.aborted) {
        setError({ summary: tr(sourceError(reason)) });
        setStep({ kind: 'form' });
      }
    } finally {
      if (attempt.current === controller) attempt.current = null;
    }
  }

  function cancel() {
    if (busy.current) return;
    if (step.kind === 'checking') {
      attempt.current?.abort();
      attempt.current = null;
      setStep({ kind: 'form' });
    } else onClose();
  }

  function confirm() {
    if (step.kind !== 'preview' || (!row && !validLabel)) return;
    const { token } = step.value;
    void run('confirm', async () => {
      await confirmSource(token, row ? undefined : label.trim());
      onSaved();
    });
  }

  const title =
    step.kind === 'checking'
      ? tr('sources.checkingTitle')
      : step.kind === 'preview'
        ? row
          ? t(locale, 'sources.replaceTitle', { name })
          : tr('sources.previewTitle')
        : details
          ? t(locale, 'sources.detailsTitle', { name })
          : reviewKey
            ? t(locale, 'sources.reviewKeyTitle', { name })
            : tr('sources.add');
  const description =
    step.kind === 'checking'
      ? tr('sources.checkingHint')
      : step.kind === 'preview'
        ? tr(row ? 'sources.replaceHint' : 'sources.previewHint')
        : details
          ? tr('sources.detailsHint')
          : reviewKey
            ? tr('sources.reviewKeyHint')
            : tr('sources.addHint');
  const statusText = details ? undefined : t(locale, 'sources.step', { step: step.kind === 'form' ? 1 : step.kind === 'checking' ? 2 : 3 });
  const cancelButton = (
    <Button
      ref={
        step.kind === 'checking'
          ? (node) => {
              stageFocus.current = node;
            }
          : undefined
      }
      type="button"
      variant="neutral"
      size="sm"
      onClick={cancel}
      disabled={pending !== null}
    >
      {tr(step.kind === 'checking' ? 'sources.cancelCheck' : details ? 'common.close' : 'sources.cancel')}
    </Button>
  );

  const placement = host ? { container: host, overlayScope: 'container' as const } : { container: null, overlayScope: 'viewport' as const };
  return (
    <Dialog
      open
      pending={pending !== null}
      onOpenChange={(open) => {
        if (!open) cancel();
      }}
    >
      <DialogContent
        {...placement}
        variant="centered"
        headerLayout="stacked"
        title={title}
        description={description}
        statusText={statusText}
        dismissLabel={tr('sources.closeDialog')}
        actions={
          <Cluster gap={2} justifyContent="end">
            {row && step.kind === 'form' && (
              <Button type="button" size="sm" variant="neutral" disabled={pending !== null} onClick={onRemove}>
                {tr('sources.removeEllipsis')}
              </Button>
            )}
            {cancelButton}
            {details && row ? (
              row.state.kind === 'keyChanged' ? (
                <Button type="button" size="sm" variant="primary" disabled={pending !== null} onClick={() => setReviewKey(true)}>
                  {tr('sources.reviewNewKey')}
                </Button>
              ) : (
                <Button
                  type="button"
                  size="sm"
                  variant="primary"
                  disabled={pending !== null}
                  loading={pending === 'refresh'}
                  onClick={() => void run('refresh', onRefresh)}
                >
                  {tr(pending === 'refresh' ? 'sources.checking' : 'sources.checkAgain')}
                </Button>
              )
            ) : step.kind === 'form' ? (
              <Button
                ref={(node) => {
                  stageFocus.current = node;
                }}
                type="submit"
                form={formId}
                variant="primary"
                size="sm"
                disabled={!request || pending !== null}
              >
                {tr(reviewKey ? 'sources.checkNewKey' : 'sources.check')}
              </Button>
            ) : step.kind === 'preview' ? (
              <>
                {error && (
                  <Button
                    type="button"
                    size="sm"
                    variant="neutral"
                    onClick={() => {
                      setError(null);
                      setStep({ kind: 'form' });
                    }}
                  >
                    {tr('sources.checkAgain')}
                  </Button>
                )}
                <Button
                  ref={
                    row
                      ? (node) => {
                          stageFocus.current = node;
                        }
                      : undefined
                  }
                  type="button"
                  variant="primary"
                  size="sm"
                  onClick={confirm}
                  disabled={pending !== null || (!row && !validLabel)}
                  loading={pending === 'confirm'}
                >
                  {tr(pending === 'confirm' ? 'sources.saving' : row ? 'sources.replace' : 'sources.addConfirm')}
                </Button>
              </>
            ) : null}
          </Cluster>
        }
      >
        <Stack gap={4}>
          {error && (
            <Notice tone="danger" size="sm" summary={error.summary}>
              {error.detail}
            </Notice>
          )}
          {step.kind === 'checking' ? (
            <Cluster gap={2}>
              <Spinner />
              <Text asChild variant="body">
                <span role="status">{tr('sources.checkingStatus')}</span>
              </Text>
            </Cluster>
          ) : step.kind === 'preview' ? (
            <>
              {!row && (
                <Field label={tr('sources.label')} hint={tr('sources.labelHint')} error={label && !validLabel ? tr('sources.errorLabel') : undefined}>
                  <Input
                    ref={(node) => {
                      stageFocus.current = node;
                    }}
                    value={label}
                    onChange={(event) => setLabel(event.currentTarget.value)}
                    maxLength={60}
                    autoComplete="off"
                    required
                  />
                </Field>
              )}
              <SourceLocation location={step.value.location} generatedAt={step.value.generatedAt} />
              <SourceKeyIds key={step.value.token} previousKeyId={step.value.previousKeyId} keyId={step.value.keyId} />
              <FullKey value={step.value.publicKey} />
              <SourceAppsDetails apps={step.value.apps} warnings={step.value.warnings} />
            </>
          ) : details && row ? (
            <>
              <Cluster gap={2}>
                <SourceStateBadge state={row.state} />
                <Text variant="body">{sourceStateMessage(locale, row.state, row.keyId).summary}</Text>
              </Cluster>
              {sourceStateMessage(locale, row.state, row.keyId).detail && (
                <Text variant="body" foreground="secondary">
                  {sourceStateMessage(locale, row.state, row.keyId).detail}
                </Text>
              )}
              <SourceLocation location={row.location} generatedAt={row.copy?.generatedAt} />
              <dl className="source-attributes">
                <div>
                  <dt>{tr('sources.addedAt')}</dt>
                  <dd>
                    <SourceDate value={row.addedAt} />
                  </dd>
                </div>
                <div>
                  <dt>{tr('sources.checkedAt')}</dt>
                  <dd>{row.checkedAt ? <SourceDate value={row.checkedAt} /> : tr('sources.notChecked')}</dd>
                </div>
              </dl>
              <SourceKeyIds keyId={row.keyId} />
              <FullKey value={row.publicKey} />
              <SourceAppsDetails apps={row.apps} warnings={row.warnings} />
            </>
          ) : (
            <Stack asChild gap={4}>
              <form id={formId} onSubmit={(event) => void check(event)} noValidate>
                {reviewKey && row ? (
                  <>
                    {row.state.kind === 'keyChanged' && <SourceKeyIds previousKeyId={row.keyId} keyId={row.state.foundKeyId} unverified />}
                    <Notice tone="info" size="sm" summary={tr('sources.keyTrust')} />
                  </>
                ) : (
                  <>
                    <SelectTile
                      type="single"
                      variant="text-only"
                      label={tr('sources.location')}
                      value={locationType}
                      options={[
                        { value: 'url', label: tr('sources.web'), meta: tr('sources.webHint') },
                        { value: 'file', label: tr('sources.file'), meta: tr('sources.fileHint') },
                      ]}
                      disabled={pending !== null}
                      onValueChange={(value) => {
                        setLocationType(value === 'file' ? 'file' : 'url');
                        setError(null);
                      }}
                    />
                    {locationType === 'url' ? (
                      <Field label={tr('sources.address')} hint={tr('sources.addressHint')}>
                        <Input
                          type="url"
                          variant="code"
                          value={url}
                          placeholder="https://example.com/nexo/catalog.json"
                          onChange={(event) => {
                            setUrl(event.currentTarget.value);
                            setError(null);
                          }}
                          autoComplete="off"
                          spellCheck={false}
                          required
                          disabled={pending !== null}
                        />
                      </Field>
                    ) : (
                      <Cluster gap={2}>
                        <div className="source-picker-value">
                          <Field label={tr('sources.catalogFile')} hint={tr('sources.catalogFileHint')}>
                            <Input variant="code" readOnly value={catalogFile?.name ?? ''} placeholder={tr('sources.noFile')} />
                          </Field>
                        </div>
                        <Button type="button" size="sm" variant="neutral" disabled={pending !== null} onClick={() => pick('catalog')}>
                          {tr('sources.browse')}
                        </Button>
                      </Cluster>
                    )}
                  </>
                )}
                <Stack gap={2}>
                  <Field
                    label={tr(reviewKey ? 'sources.newKey' : 'sources.key')}
                    hint={tr('sources.keyHint')}
                    error={keyText.trim() && !keyId ? tr('sources.errorKey') : undefined}
                  >
                    <Textarea
                      variant="code"
                      value={keyText}
                      placeholder={tr('sources.pasteKey')}
                      onChange={(event) => {
                        setKeyText(event.currentTarget.value);
                        setKeyFile(null);
                        setError(null);
                      }}
                      rows={3}
                      autoComplete="off"
                      spellCheck={false}
                      required={!keyFile}
                      disabled={pending !== null}
                    />
                  </Field>
                  <Cluster gap={2}>
                    <Button type="button" variant="neutral" size="sm" disabled={pending !== null} onClick={() => pick('key')}>
                      {tr('sources.loadKey')}
                    </Button>
                    {keyFile && <FieldMessage tone="info">{keyFile.name}</FieldMessage>}
                  </Cluster>
                  {keyId ? (
                    <Cluster gap={2}>
                      <Text variant="body" foreground="secondary">
                        {tr('sources.keyId')}
                      </Text>
                      <code className="source-code">{formattedKey(keyId)}</code>
                    </Cluster>
                  ) : null}
                </Stack>
              </form>
            </Stack>
          )}
        </Stack>
      </DialogContent>
    </Dialog>
  );
}
