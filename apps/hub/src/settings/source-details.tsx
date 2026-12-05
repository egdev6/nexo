import {
  Badge,
  Button,
  Cluster,
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
  Field,
  FieldMessage,
  Heading,
  Stack,
  Surface,
  Table,
  Text,
  Textarea,
  type BadgeTone,
} from '@egdev/ui';
import { useState } from 'react';
import type { SourcePreview, SourceState, SourceWarning } from '../catalog/private-sources';
import { formatNumber, t } from '../i18n';
import { useLocale } from '../i18n/use-locale';
import type { Language } from '../model';
import { formattedKey, sourceDate, warningText } from './source-messages';

const stateTones: Record<SourceState['kind'], BadgeTone> = {
  neverLoaded: 'neutral',
  verified: 'success',
  offline: 'warning',
  unreachable: 'danger',
  keyChanged: 'danger',
  invalidSignature: 'danger',
  invalidCatalog: 'danger',
  olderRejected: 'warning',
};

export function SourceStateBadge({ state }: { state: SourceState }) {
  const locale = useLocale();
  return <Badge tone={stateTones[state.kind]}>{t(locale, `sources.${state.kind}`)}</Badge>;
}

export function SourceDate({ value }: { value: string }) {
  const locale = useLocale();
  return <time dateTime={value}>{sourceDate(locale, value)}</time>;
}

export function SourceWarnings({ warnings }: { warnings: SourceWarning[] }) {
  const locale = useLocale();
  return warnings.map((warning) => (
    <FieldMessage key={`${warning.kind}:${warning.appId}`} tone="warning">
      {warningText(locale, warning)}
    </FieldMessage>
  ));
}

type SourceApps = SourcePreview['apps'];
export function appsCount(locale: Language, apps: SourceApps) {
  const served = apps.filter(({ ignored, version }) => ignored === null && version !== null).length;
  const count = formatNumber(locale, served);
  return served !== apps.length
    ? t(locale, 'sources.appsServed', { count, total: formatNumber(locale, apps.length) })
    : t(locale, served === 1 ? 'sources.appCountOne' : 'sources.appCount', { count });
}

export function SourceAppsDetails({ apps, warnings }: { apps: SourceApps; warnings: SourceWarning[] }) {
  const locale = useLocale();
  return (
    <>
      <Stack gap={2}>
        <Cluster justifyContent="between" alignItems="center" gap={2}>
          <Heading level={3} variant="compact">
            {t(locale, 'sources.appsHeading')}
          </Heading>
          <Text variant="body" foreground="secondary">
            {appsCount(locale, apps)}
          </Text>
        </Cluster>
        <Table
          label={t(locale, 'sources.appsHeading')}
          hideLabel
          size="sm"
          rows={apps}
          messages={{ empty: t(locale, 'sources.noApps') }}
          columns={[
            {
              id: 'app',
              header: t(locale, 'sources.app'),
              rowHeader: true,
              cell: ({ id, name }) => (
                <>
                  {name}
                  <br />
                  <code className="source-code">{id}</code>
                </>
              ),
            },
            { id: 'version', header: t(locale, 'common.version'), format: 'code', cell: ({ version }) => version ?? '—' },
            {
              id: 'actions',
              header: t(locale, 'sources.actions'),
              cell: ({ actions }) => t(locale, actions === 1 ? 'sources.actionOne' : 'sources.actionsCount', { count: formatNumber(locale, actions) }),
            },
            {
              id: 'state',
              header: t(locale, 'sources.inNexo'),
              cell: ({ version, ignored }) => (
                <Badge tone={version === null ? 'neutral' : ignored ? 'warning' : 'success'}>
                  {t(locale, version === null ? 'sources.noPlatform' : ignored ? 'sources.ignored' : 'sources.served')}
                </Badge>
              ),
            },
          ]}
        />
      </Stack>
      <Stack gap={2}>
        <Heading level={3} variant="compact">
          {t(locale, 'sources.warnings')}
        </Heading>
        {warnings.length ? <SourceWarnings warnings={warnings} /> : <FieldMessage tone="success">{t(locale, 'sources.noWarnings')}</FieldMessage>}
      </Stack>
    </>
  );
}

export function SourceKeyIds({ keyId, previousKeyId, unverified }: { keyId: string; previousKeyId?: string | null; unverified?: boolean }) {
  const locale = useLocale();
  const [copyStatus, setCopyStatus] = useState<'copied' | 'copyFailed' | null>(null);

  function renderId(id: string, label: string) {
    return (
      <div>
        <Text variant="body" foreground="secondary">
          {label}
        </Text>
        <Cluster gap={2} alignItems="center">
          <code className="source-code">{formattedKey(id)}</code>
          {id === keyId && (
            <Button
              variant="neutral"
              size="sm"
              type="button"
              onClick={async () => {
                try {
                  await navigator.clipboard.writeText(id);
                  setCopyStatus('copied');
                } catch {
                  setCopyStatus('copyFailed');
                }
              }}
            >
              {t(locale, 'sources.copyId')}
            </Button>
          )}
        </Cluster>
      </div>
    );
  }

  return (
    <Surface tone="well" radius="md" padding="sm">
      <Stack gap={2}>
        <Cluster gap={4}>
          {previousKeyId && renderId(previousKeyId, t(locale, 'sources.pinnedKeyId'))}
          {renderId(keyId, t(locale, previousKeyId ? (unverified ? 'sources.signatureKeyId' : 'sources.newKeyId') : 'sources.keyId'))}
        </Cluster>
        {copyStatus && (
          <FieldMessage role="status" tone={copyStatus === 'copied' ? 'success' : 'error'}>
            {t(locale, `sources.${copyStatus}`)}
          </FieldMessage>
        )}
      </Stack>
    </Surface>
  );
}

export function FullKey({ value }: { value: string }) {
  const locale = useLocale();
  const [open, setOpen] = useState(false);
  return (
    <Collapsible open={open} onOpenChange={setOpen}>
      <CollapsibleTrigger motion="none">{t(locale, open ? 'sources.hideFullKey' : 'sources.showFullKey')}</CollapsibleTrigger>
      <CollapsibleContent padding="sm">
        <Field label={t(locale, 'sources.fullKey')} hint={t(locale, 'sources.fullKeyHint')}>
          <Textarea variant="code" readOnly value={value} rows={3} spellCheck={false} />
        </Field>
      </CollapsibleContent>
    </Collapsible>
  );
}
