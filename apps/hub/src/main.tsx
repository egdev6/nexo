import './fonts';
import { isTauri } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@egdev/tokens/tokens.css';
import '@egdev/ui/styles.css';
import App from './App';
import { QuickActions } from './quick-actions';
import './theme/family.css';
import './theme/accent.css';

const quickActionsWindow = isTauri() && getCurrentWindow().label === 'quick-actions';
createRoot(document.getElementById('root')!).render(<StrictMode>{quickActionsWindow ? <QuickActions /> : <App />}</StrictMode>);
