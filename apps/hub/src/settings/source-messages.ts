import type { SourceState, SourceWarning } from '../catalog/private-sources';
import { intlLocale, t, type MessageKey } from '../i18n';
import type { Language } from '../model';

const commandErrors = {
  'nexo.privateSource.refused': 'sources.errorRefused',
  'nexo.privateSource.notFound': 'sources.errorNotFound',
  'nexo.privateSource.invalidLocation': 'sources.errorLocation',
  'nexo.privateSource.invalidKey': 'sources.errorKey',
  'nexo.privateSource.invalidLabel': 'sources.errorLabel',
  'nexo.privateSource.duplicateLocation': 'sources.errorDuplicate',
  'nexo.privateSource.limitReached': 'sources.errorLimit',
  'nexo.privateSource.expired': 'sources.errorExpired',
  'nexo.privateSource.storageFailed': 'sources.errorStorage',
  'nexo.privateSource.sameKey': 'sources.errorSameKey',
  'nexo.privateSource.changed': 'sources.errorChanged',
  'nexo.privateSource.fileMissing': 'sources.errorFileMissing',
  'nexo.privateSource.fileRefused': 'sources.errorFileRefused',
  'nexo.privateSource.dialogFailed': 'sources.errorDialog',
  'nexo.config.save.corrupt': 'settings.saveBlockedCorrupt',
  'nexo.config.save.unreadable': 'settings.saveBlockedUnreadable',
  'nexo.config.save.future': 'settings.saveBlockedFuture',
} satisfies Record<string, MessageKey>;

export function sourceError(error: unknown): MessageKey {
  const code = error instanceof Error ? error.message : String(error);
  return Object.hasOwn(commandErrors, code) ? commandErrors[code as keyof typeof commandErrors] : 'sources.errorUnknown';
}

// Native sends the first parser error as text, not an enum. Translate only known diagnostics.
const catalogErrors: Readonly<Record<string, MessageKey>> = {
  'the catalog is not valid UTF-8': 'sources.catalogErrorEncoding',
  'malformed catalog or missing field': 'sources.catalogErrorDocument',
  'unsupported catalog schema version': 'sources.catalogErrorSchema',
  'invalid id': 'sources.catalogErrorId',
  'duplicate app id': 'sources.catalogErrorDuplicateApps',
  'invalid HTTPS URL': 'sources.catalogErrorUrl',
  'invalid updater public key': 'sources.catalogErrorKey',
  'invalid semantic version': 'sources.catalogErrorVersion',
  'invalid RFC 3339 timestamp': 'sources.catalogErrorDate',
  'unknown integration level': 'sources.catalogErrorIntegration',
  'unknown news kind': 'sources.catalogErrorNewsKind',
  'duplicate news id': 'sources.catalogErrorDuplicateNews',
  'too many catalog actions': 'sources.catalogErrorActions',
  'duplicate action id': 'sources.catalogErrorDuplicateActions',
  'catalog action text exceeds its length limit': 'sources.catalogErrorActionText',
  'required text is empty': 'sources.catalogErrorEmptyText',
  'an icon or art URL is required': 'sources.catalogErrorArtwork',
  'invalid Windows executable relative path': 'sources.catalogErrorPath',
  'generatedAt must be UTC with whole seconds, like 2026-12-01T09:30:00Z': 'sources.catalogErrorGeneratedAt',
  'generatedAt is more than 24 hours in the future': 'sources.catalogErrorFuture',
};

export function sourceDate(locale: Language, iso: string) {
  return new Intl.DateTimeFormat(intlLocale(locale), { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' }).format(new Date(iso));
}

export function formattedKey(id: string) {
  return id.match(/.{1,4}/g)?.join(' ') ?? '';
}

function decodeBase64(value: string) {
  const decoded = atob(value);
  if (btoa(decoded) !== value) throw new Error('Invalid base64');
  return decoded;
}

/** Display only: native verifies the source and computes the trusted id for the preview. */
export function pastedKeyId(value: string): string | undefined {
  const text = value.trim();
  if (!text || text.length > 16 * 1024) return undefined;
  try {
    const file = text.startsWith('untrusted comment:')
      ? text
      : new TextDecoder('utf-8', { fatal: true }).decode(Uint8Array.from(decodeBase64(text), (c) => c.charCodeAt(0)));
    const [comment, record, ...rest] = file.replace(/\r?\n$/, '').split(/\r?\n/);
    if (!comment.startsWith('untrusted comment: ') || !record || rest.length) return undefined;
    const bytes = decodeBase64(record);
    if (bytes.length !== 42 || !bytes.startsWith('Ed')) return undefined;
    return Array.from(bytes.slice(2, 10), (byte) => byte.charCodeAt(0).toString(16).padStart(2, '0'))
      .reverse()
      .join('')
      .toUpperCase();
  } catch {
    return undefined;
  }
}

export function sourceStateMessage(locale: Language, state: SourceState, pinnedId: string, preview = false): { summary: string; detail?: string } {
  const tr = (key: MessageKey) => t(locale, key);
  switch (state.kind) {
    case 'neverLoaded':
      return { summary: tr('sources.neverLoadedDetail') };
    case 'verified':
      return { summary: tr('sources.verifiedDetail') };
    case 'offline':
      return { summary: tr('sources.offlineDetail') };
    case 'unreachable':
      return { summary: tr('sources.unreachableDetail') };
    case 'keyChanged':
      return {
        summary: tr(preview ? 'sources.checkKeyChanged' : 'sources.keyChangedDetail'),
        detail: t(locale, preview ? 'sources.checkKeyIds' : 'sources.changedKeyIds', {
          expected: formattedKey(pinnedId),
          received: formattedKey(state.foundKeyId),
        }),
      };
    case 'invalidSignature':
      return {
        summary: tr(`sources.signature_${state.problem}`),
        detail: tr('sources.signatureHelp'),
      };
    case 'invalidCatalog':
      return {
        summary: tr('sources.invalidCatalogDetail'),
        detail: Object.hasOwn(catalogErrors, state.error) ? tr(catalogErrors[state.error]) : undefined,
      };
    case 'olderRejected':
      return {
        summary: tr('sources.olderRejectedDetail'),
        detail: t(locale, 'sources.olderDates', { received: sourceDate(locale, state.received), current: sourceDate(locale, state.current) }),
      };
  }
}

export function warningText(locale: Language, warning: SourceWarning) {
  if (warning.kind === 'duplicateId')
    return warning.winner.kind === 'official'
      ? t(locale, 'sources.duplicateOfficial', { app: warning.appId })
      : t(locale, 'sources.duplicatePrivate', { app: warning.appId, name: warning.winner.label });
  return t(locale, warning.kind === 'noEntryForThisOs' ? 'sources.warningPlatform' : 'sources.warningInstall', { app: warning.appId });
}

export function sourceHost(value: string) {
  try {
    return new URL(value).host;
  } catch {
    return '';
  }
}

export function suggestedSourceLabel(type: 'url' | 'file', url: string, fileName?: string) {
  const suggestion = type === 'url' ? sourceHost(url) : (fileName ?? '');
  return Array.from(suggestion).slice(0, 60).join('');
}
