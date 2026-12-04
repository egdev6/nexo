import type { ShortcutRecorderValue } from '@egdev/ui';
import { expect, it } from 'vitest';
import { acceleratorToShortcut, shortcutToAccelerator } from './quick-actions-shortcut';

const keys = [
  ...'ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789',
  ...Array.from({ length: 24 }, (_, i) => `F${i + 1}`),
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
  ...Array.from({ length: 10 }, (_, i) => `Numpad${i}`),
  'NumpadAdd',
  'NumpadDecimal',
  'NumpadDivide',
  'NumpadEnter',
  'NumpadEqual',
  'NumpadMultiply',
  'NumpadSubtract',
  'Backquote',
  'Backslash',
  'BracketLeft',
  'BracketRight',
  'Comma',
  'Equal',
  'Minus',
  'Period',
  'Quote',
  'Semicolon',
  'Slash',
];

it.each(keys)('round trips the existing Tauri key %s', (key) => {
  const stored = `Ctrl+${key}`;
  const value = { modifiers: ['ctrl'], key: /^[A-Z]$/.test(key) ? key.toLowerCase() : key } as const;
  expect(acceleratorToShortcut(stored)).toEqual(value);
  expect(shortcutToAccelerator(value)).toBe(stored);
});

it('round trips an empty shortcut and normalizes modifier aliases and ordering', () => {
  expect(acceleratorToShortcut('')).toBeNull();
  expect(shortcutToAccelerator(null)).toBe('');
  const value = { modifiers: ['ctrl', 'alt', 'shift', 'meta'], key: 'z' } as const;
  expect(acceleratorToShortcut('Ctrl+Alt+Shift+Super+Z')).toEqual(value);
  expect(acceleratorToShortcut('Meta+Shift+Alt+Ctrl+Z')).toEqual(value);
  expect(shortcutToAccelerator(value)).toBe('Ctrl+Alt+Shift+Super+Z');
});

it.each([
  ['+', 'Equal', 'Ctrl+Shift+Equal'],
  ['(', 'Digit9', 'Ctrl+Shift+9'],
  ['ç', 'Semicolon', 'Ctrl+Shift+Semicolon'],
  ['1', 'Numpad1', 'Ctrl+Shift+Numpad1'],
  ['Enter', 'NumpadEnter', 'Ctrl+Shift+NumpadEnter'],
] as const)('converts the captured key %s on physical code %s to %s', (key, code, stored) => {
  expect(shortcutToAccelerator({ modifiers: ['ctrl', 'shift'], key }, code)).toBe(stored);
});

it.each(['A', 'Ctrl', 'Ctrl+', 'Ctrl++A', 'Ctrl+A+B', 'Hyper+A', 'Ctrl+Ctrl+A', 'Meta+Super+A', 'Ctrl+Shift', 'Ctrl+F25', 'Ctrl+Escape', 'Ctrl+NumpadComma'])(
  'rejects malformed or unsupported stored accelerators (%j)',
  (stored) => {
    expect(acceleratorToShortcut(stored)).toBeNull();
  },
);

it.each([
  { modifiers: ['ctrl', 'ctrl'], key: 'a' },
  { modifiers: ['ctrl'], key: 'Shift' },
  { modifiers: ['ctrl'], key: 'BrightnessUp' },
  { modifiers: ['ctrl'], key: '' },
] satisfies ShortcutRecorderValue[])('rejects uncapturable chord %j without returning the clear value', (value) => {
  expect(shortcutToAccelerator(value)).toBeNull();
});
