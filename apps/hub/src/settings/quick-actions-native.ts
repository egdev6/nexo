import { invoke } from '@tauri-apps/api/core';
import { useSyncExternalStore } from 'react';
import type { HubSettings, QuickActionsMode } from '../model';

type QuickActionsSettings = Pick<HubSettings, 'quickActionsShortcut' | 'quickActionsMode'>;
type Failure = { shortcut: string; mode: QuickActionsMode; detail: string };
let failure: Failure | null = null;
const listeners = new Set<() => void>();
let sequence = 0;
let applying = Promise.resolve();

// The main webview shares one native registration. Keep its failure visible even
// when settings were loaded before the General pane mounted.
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useShortcutFailure(shortcut: string, mode: QuickActionsMode) {
  const latest = useSyncExternalStore(subscribe, () => failure);
  return latest && latest.shortcut === shortcut && latest.mode === mode ? latest.detail : null;
}

export function applyQuickActions({ quickActionsShortcut: shortcut, quickActionsMode: mode }: QuickActionsSettings) {
  const request = ++sequence;
  // Serialize native calls so a slow previous registration cannot replace the latest choice.
  applying = applying.then(async () => {
    if (request !== sequence) return;
    let next: Failure | null = null;
    try {
      await invoke('apply_quick_actions', { shortcut, mode });
    } catch (error) {
      next = { shortcut, mode, detail: error instanceof Error ? error.message : String(error) };
    }
    if (request !== sequence || failure === next) return;
    failure = next;
    for (const listener of listeners) listener();
  });
}
