import type { ShortcutModifier, ShortcutRecorderValue } from '@egdev/ui';

export const acceleratorModifierLabels = { ctrl: 'Ctrl', alt: 'Alt', shift: 'Shift', meta: 'Super' } as const satisfies Record<ShortcutModifier, string>;
const modifierOrder = ['ctrl', 'alt', 'shift', 'meta'] as const;
const punctuation = new Set(['Backquote', 'Backslash', 'BracketLeft', 'BracketRight', 'Comma', 'Equal', 'Minus', 'Period', 'Quote', 'Semicolon', 'Slash']);
const numpad = /^Numpad(?:[0-9]|Add|Decimal|Divide|Enter|Equal|Multiply|Subtract)$/;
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
  'Space',
  'Tab',
]);

function acceleratorKey(key: string, code = ''): string | null {
  if (numpad.test(code)) return code;
  if (/^[A-Za-z0-9]$/.test(key)) return key.toUpperCase();
  if (key === ' ' || code === 'Space') return 'Space';
  // A shifted symbol (such as +) needs the parser's key name, not the produced text.
  if (/^Digit[0-9]$/.test(code)) return code.slice(-1);
  if (punctuation.has(code)) return code;
  if (namedKeys.has(key) || punctuation.has(key) || numpad.test(key) || /^F(?:[1-9]|1\d|2[0-4])$/.test(key)) return key;
  return null;
}

function orderModifiers(modifiers: readonly string[]): ShortcutRecorderValue['modifiers'] | null {
  const [first, ...rest] = modifierOrder.filter((modifier) => modifiers.includes(modifier));
  return first && rest.length + 1 === modifiers.length ? [first, ...rest] : null;
}

export function acceleratorToShortcut(accelerator: string): ShortcutRecorderValue | null {
  const parts = accelerator.split('+');
  const key = acceleratorKey(parts.pop()?.trim() ?? '');
  const modifiers = orderModifiers(
    parts.map((part) => {
      const label = part.trim().toLowerCase();
      return label === 'super' ? 'meta' : label;
    }),
  );
  return key && modifiers ? { modifiers, key: /^[A-Z]$/.test(key) ? key.toLowerCase() : key } : null;
}

// A null DS value clears the shortcut. A null result rejects an unrepresentable capture.
export function shortcutToAccelerator(value: ShortcutRecorderValue | null, code?: string): string | null {
  if (value === null) return '';
  const modifiers = orderModifiers(value.modifiers);
  const key = acceleratorKey(value.key, code);
  return modifiers && key ? [...modifiers.map((modifier) => acceleratorModifierLabels[modifier]), key].join('+') : null;
}
