import { invoke } from '@tauri-apps/api/core';
import { type RefObject, useLayoutEffect } from 'react';
import { backdropAvailable } from '../window';

interface Glass {
  blur: number;
  opacity: number;
  generation: number;
}

function measure(stage: HTMLElement, core: HTMLElement) {
  const scale = window.devicePixelRatio;
  if (!Number.isFinite(scale) || scale <= 0) return null;
  const outer = stage.getBoundingClientRect();
  const circle = core.getBoundingClientRect();
  const width = Math.round(outer.width * scale);
  const height = Math.round(outer.height * scale);
  // Round inwards, then inscribe a square to avoid spilling past the CSS circle at fractional DPI.
  const left = Math.max(0, Math.ceil((circle.left - outer.left) * scale));
  const top = Math.max(0, Math.ceil((circle.top - outer.top) * scale));
  const right = Math.min(width, Math.floor((circle.right - outer.left) * scale));
  const bottom = Math.min(height, Math.floor((circle.bottom - outer.top) * scale));
  const diameter = Math.min(right - left, bottom - top);
  if (diameter <= 0) return null;
  return {
    width,
    height,
    x: left + Math.floor((right - left - diameter) / 2),
    y: top + Math.floor((bottom - top - diameter) / 2),
    contentWidth: diameter,
    contentHeight: diameter,
  };
}

// Like the flyout, only submit the desktop layer at rest. The CSS glass continues to paint during motion.
export function useCoreBackdrop(stage: RefObject<HTMLElement | null>, core: RefObject<HTMLElement | null>, glass: Glass | null) {
  useLayoutEffect(() => {
    const surface = stage.current;
    const center = core.current;
    if (!glass || !surface || !center) return;
    const { blur, opacity, generation } = glass;
    const transparency = window.matchMedia?.('(prefers-reduced-transparency: reduce)');
    let resolution: MediaQueryList | undefined;
    let observer: ResizeObserver | undefined;
    let cancelled = false;
    let pending = false;
    let busy = false;

    const submit = async () => {
      if (busy) return;
      busy = true;
      // Coalesce resize notifications, keeping physical geometry updates in IPC order.
      while (pending && !cancelled) {
        pending = false;
        const clip = transparency?.matches ? null : measure(surface, center);
        try {
          await invoke('set_surface_clip', { clip, blur, opacity, generation });
        } catch (error) {
          console.warn('No se pudo aplicar el fondo del widget de Nexo.', error);
        }
      }
      busy = false;
    };
    const schedule = () => {
      if (pending) return;
      pending = true;
      queueMicrotask(() => void submit());
    };
    const observeResolution = () => {
      resolution?.removeEventListener('change', observeResolution);
      resolution = window.matchMedia?.(`(resolution: ${window.devicePixelRatio}dppx)`);
      resolution?.addEventListener('change', observeResolution);
      schedule();
    };
    void backdropAvailable().then((available) => {
      if (!available || cancelled) return;
      if (typeof ResizeObserver !== 'undefined') {
        observer = new ResizeObserver(schedule);
        observer.observe(surface);
        observer.observe(center);
      }
      window.addEventListener('resize', schedule);
      transparency?.addEventListener('change', schedule);
      observeResolution();
    });
    return () => {
      cancelled = true;
      observer?.disconnect();
      window.removeEventListener('resize', schedule);
      transparency?.removeEventListener('change', schedule);
      resolution?.removeEventListener('change', observeResolution);
    };
  }, [stage, core, glass]);
}
