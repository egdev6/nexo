import { Field, FieldMessage, Heading, Panel, PanelBody, PanelHeader, RadioGroup, ShortcutRecorder, Stack, Text } from '@egdev/ui';
import { useId, useRef, useState } from 'react';
import { t } from '../i18n';
import { useLocale } from '../i18n/use-locale';
import type { QuickActionsMode } from '../model';
import { useShortcutFailure } from './quick-actions-native';
import { acceleratorModifierLabels, acceleratorToShortcut, shortcutToAccelerator } from './quick-actions-shortcut';

type Props = {
  shortcut: string;
  mode: QuickActionsMode;
  onShortcutChange: (value: string) => void;
  onModeChange: (value: QuickActionsMode) => void;
};

export function QuickActionsSettings({ shortcut, mode, onShortcutChange, onModeChange }: Props) {
  const id = useId();
  const locale = useLocale();
  const code = useRef('');
  const [rejectedFor, setRejectedFor] = useState<string | null>(null);
  const failure = useShortcutFailure(shortcut, mode);
  let error = failure ?? undefined;
  if (failure === 'nexo.quickActions.invalid' || rejectedFor === shortcut) error = t(locale, 'settings.shortcutInvalid');
  else if (failure === 'nexo.quickActions.taken') error = t(locale, 'settings.shortcutTaken');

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
            <Field
              layout="stacked"
              label={t(locale, 'settings.shortcut')}
              hint={t(locale, 'settings.shortcutHint')}
              aside={<FieldMessage>{t(locale, 'settings.quickActionsHint')}</FieldMessage>}
              onKeyDownCapture={(event) => {
                // The DS exposes the logical key; Tauri needs the code for keypad and shifted symbol keys.
                code.current = event.code;
              }}
            >
              <ShortcutRecorder
                value={acceleratorToShortcut(shortcut)}
                onValueChange={(value) => {
                  const accelerator = shortcutToAccelerator(value, code.current);
                  setRejectedFor(accelerator === null ? shortcut : null);
                  if (accelerator !== null) onShortcutChange(accelerator);
                }}
                error={error}
                messages={{
                  empty: t(locale, 'settings.shortcutNone'),
                  record: t(locale, 'settings.shortcutRecord'),
                  recording: t(locale, 'settings.shortcutRecording'),
                  canceled: t(locale, 'settings.shortcutCancel'),
                  captured: t(locale, 'settings.shortcutCaptured'),
                  clear: t(locale, 'settings.shortcutClear'),
                  invalid: t(locale, 'settings.shortcutInvalid'),
                  modifierLabel: (modifier) => acceleratorModifierLabels[modifier],
                }}
              />
            </Field>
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
