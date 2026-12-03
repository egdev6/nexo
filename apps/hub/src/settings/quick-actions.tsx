import { Button, Cluster, FieldMessage, Heading, Kbd, Notice, Panel, PanelBody, PanelHeader, RadioGroup, Stack, Text } from '@egdev/ui';
import { Fragment, useEffect, useId, useState } from 'react';
import { t } from '../i18n';
import { useLocale } from '../i18n/use-locale';
import type { QuickActionsMode } from '../model';
import { useShortcutFailure } from './quick-actions-native';

const punctuation = new Set(['Backquote', 'Backslash', 'BracketLeft', 'BracketRight', 'Comma', 'Equal', 'Minus', 'Period', 'Quote', 'Semicolon', 'Slash']);
const namedKeys = new Set([
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'ArrowUp',
  'Backspace',
  'Delete',
  'End',
  'Enter',
  'Home',
  'Insert',
  'PageDown',
  'PageUp',
  'Pause',
  'PrintScreen',
  'Tab',
]);

function acceleratorKey({ key, code }: KeyboardEvent): string | null {
  if (/^Numpad(?:[0-9]|Add|Decimal|Divide|Enter|Equal|Multiply|Subtract)$/.test(code)) return code;
  if (/^[A-Za-z0-9]$/.test(key)) return key.toUpperCase();
  if (key === ' ' || code === 'Space') return 'Space';
  // A shifted symbol (such as +) needs the parser's key name, not the produced text.
  if (/^Digit[0-9]$/.test(code)) return code.slice(-1);
  if (punctuation.has(code)) return code;
  if (namedKeys.has(key) || /^F(?:[1-9]|1\d|2[0-4])$/.test(key)) return key;
  return null;
}

function acceleratorFrom(event: KeyboardEvent): string | null {
  if (event.repeat || event.isComposing || event.getModifierState('AltGraph')) return null;
  const modifiers = [];
  if (event.ctrlKey) modifiers.push('Ctrl');
  if (event.altKey) modifiers.push('Alt');
  if (event.shiftKey) modifiers.push('Shift');
  if (event.metaKey) modifiers.push('Super');
  if (!modifiers.length) return null;
  const key = acceleratorKey(event);
  return key ? [...modifiers, key].join('+') : null;
}

function ShortcutRecorder({ shortcut, onChange }: { shortcut: string; onChange: (shortcut: string) => void }) {
  const locale = useLocale();
  const id = useId();
  const [recording, setRecording] = useState(false);

  useEffect(() => {
    if (!recording) return;
    const stopRecording = () => setRecording(false);
    function onKeyDown(event: KeyboardEvent) {
      const shortcut = acceleratorFrom(event);
      if (event.key !== 'Escape' && !shortcut) return;
      // The flyout also handles Escape; while recording this event belongs to the recorder.
      event.preventDefault();
      event.stopPropagation();
      stopRecording();
      if (shortcut) onChange(shortcut);
    }
    window.addEventListener('keydown', onKeyDown, true);
    window.addEventListener('blur', stopRecording);
    return () => {
      window.removeEventListener('keydown', onKeyDown, true);
      window.removeEventListener('blur', stopRecording);
    };
  }, [recording, onChange]);

  return (
    <Stack gap={2} role="group" aria-labelledby={`${id}-label`}>
      <Text variant="body" id={`${id}-label`}>
        {t(locale, 'settings.shortcut')}
      </Text>
      <Cluster gap={2}>
        {shortcut ? (
          <Cluster gap={1}>
            {shortcut.split('+').map((key, index) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: Static keycaps can repeat in an invalid saved accelerator.
              <Fragment key={index}>
                {index > 0 && <span>+</span>}
                {key.trim() && <Kbd>{key.trim()}</Kbd>}
              </Fragment>
            ))}
          </Cluster>
        ) : (
          <Text variant="body" foreground="secondary">
            {t(locale, 'settings.shortcutNone')}
          </Text>
        )}
        <Button variant="neutral" size="sm" type="button" aria-describedby={`${id}-hint`} onClick={() => setRecording((value) => !value)}>
          {t(locale, recording ? 'settings.shortcutCancel' : 'settings.shortcutRecord')}
        </Button>
        <Button variant="neutral" size="sm" type="button" disabled={!shortcut || recording} onClick={() => onChange('')}>
          {t(locale, 'settings.shortcutClear')}
        </Button>
      </Cluster>
      <FieldMessage id={`${id}-hint`}>{t(locale, 'settings.shortcutHint')}</FieldMessage>
      {recording && <FieldMessage role="status">{t(locale, 'settings.shortcutRecording')}</FieldMessage>}
    </Stack>
  );
}

type Props = {
  shortcut: string;
  mode: QuickActionsMode;
  onShortcutChange: (value: string) => void;
  onModeChange: (value: QuickActionsMode) => void;
};

export function QuickActionsSettings({ shortcut, mode, onShortcutChange, onModeChange }: Props) {
  const id = useId();
  const locale = useLocale();
  const failure = useShortcutFailure(shortcut, mode);
  let error = failure;
  if (failure === 'nexo.quickActions.invalid') error = t(locale, 'settings.shortcutInvalid');
  if (failure === 'nexo.quickActions.taken') error = t(locale, 'settings.shortcutTaken');

  return (
    <section className="settings__group" aria-labelledby={id}>
      <Panel variant="banded">
        <PanelHeader>
          <Heading level={2} variant="compact" foreground="default" id={id}>
            {t(locale, 'settings.shortcutAndMode')}
          </Heading>
        </PanelHeader>
        <PanelBody>
          <Stack gap={4}>
            <FieldMessage>{t(locale, 'settings.quickActionsHint')}</FieldMessage>
            <ShortcutRecorder shortcut={shortcut} onChange={onShortcutChange} />
            {error && <Notice tone="danger" size="sm" summary={error} />}
            <Stack gap={2}>
              <Text variant="body" id={`${id}-mode`}>
                {t(locale, 'settings.mode')}
              </Text>
              <RadioGroup
                label={t(locale, 'settings.mode')}
                aria-labelledby={`${id}-mode`}
                aria-describedby={`${id}-press ${id}-hold`}
                orientation="horizontal"
                value={mode}
                options={[
                  { value: 'press', label: t(locale, 'settings.modePress') },
                  { value: 'hold', label: t(locale, 'settings.modeHold') },
                ]}
                onValueChange={(value) => {
                  if (value === 'press' || value === 'hold') onModeChange(value);
                }}
              />
              <FieldMessage id={`${id}-press`}>{t(locale, 'settings.modePressHint')}</FieldMessage>
              <FieldMessage id={`${id}-hold`}>{t(locale, 'settings.modeHoldHint')}</FieldMessage>
            </Stack>
          </Stack>
        </PanelBody>
      </Panel>
    </section>
  );
}
