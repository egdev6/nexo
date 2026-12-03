import { invoke } from '@tauri-apps/api/core';
import { type RefObject, useLayoutEffect, useRef, useState } from 'react';
import { backdropAvailable } from '../window';

interface Glass {
  blur: number;
  opacity: number;
  generation: number;
  scale: number;
}

function measure(stage: HTMLElement, core: HTMLElement, panel: HTMLElement | null, widgetScale: number) {
  const dpr = window.devicePixelRatio;
  if (!Number.isFinite(dpr) || dpr <= 0) return null;
  const outer = stage.getBoundingClientRect();
  const width = Math.round(outer.width * dpr);
  const height = Math.round(outer.height * dpr);
  const bounds = (element: HTMLElement) => {
    const rect = element.getBoundingClientRect();
    const x = Math.max(0, Math.ceil((rect.left - outer.left) * dpr));
    const y = Math.max(0, Math.ceil((rect.top - outer.top) * dpr));
    const right = Math.min(width, Math.floor((rect.right - outer.left) * dpr));
    const bottom = Math.min(height, Math.floor((rect.bottom - outer.top) * dpr));
    return right > x && bottom > y ? { x, y, width: right - x, height: bottom - y } : null;
  };
  const circle = bounds(core);
  if (!circle) return null;
  // Inscribe a square to avoid spilling past the CSS circle at fractional DPI.
  const diameter = Math.min(circle.width, circle.height);
  const popup = panel && bounds(panel);
  const radius = popup && panel ? Number.parseFloat(getComputedStyle(panel).borderTopLeftRadius) * widgetScale * dpr : 0;
  return {
    width,
    height,
    x: circle.x + Math.floor((circle.width - diameter) / 2),
    y: circle.y + Math.floor((circle.height - diameter) / 2),
    contentWidth: diameter,
    contentHeight: diameter,
    panel: popup && { ...popup, radius: Math.min(Math.max(0, radius || 0), popup.width / 2, popup.height / 2) },
  };
}

// Desktop visuals do not animate with the DOM. Only request them at rest.
export function useCoreBackdrop(
  stage: RefObject<HTMLElement | null>,
  core: RefObject<HTMLElement | null>,
  panel: RefObject<HTMLElement | null>,
  glass: Glass | null,
  selectedId: string | undefined,
) {
  const queue = useRef(Promise.resolve());
  const [applied, setApplied] = useState<{ generation: number; panel: boolean } | null>(null);
  useLayoutEffect(() => {
    const surface = stage.current;
    const center = core.current;
    const popup = selectedId ? panel.current : null;
    if (!glass || !surface || !center) return;
    const { blur, opacity, generation, scale } = glass;
    const transparency = window.matchMedia?.('(prefers-reduced-transparency: reduce)');
    let resolution: MediaQueryList | undefined;
    let observer: ResizeObserver | undefined;
    let cancelled = false;
    let queued = false;

    const schedule = () => {
      if (queued) return;
      queued = true;
      // Preserve IPC order even across changes of app, size or opening.
      queue.current = queue.current.then(async () => {
        queued = false;
        if (cancelled) return;
        try {
          const clip = transparency?.matches ? null : measure(surface, center, popup, scale / 100);
          const ready = await invoke<boolean>('set_surface_clip', { clip, blur, opacity, generation });
          if (!cancelled) setApplied(ready && clip ? { generation, panel: clip.panel !== null } : null);
        } catch (error) {
          if (!cancelled) {
            setApplied(null);
            console.warn('No se pudo aplicar el fondo del widget de Nexo.', error);
          }
        }
      });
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
        if (popup) observer.observe(popup);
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
  }, [stage, core, panel, glass, selectedId]);

  const ready = !!glass && applied?.generation === glass.generation;
  return { core: ready, panel: ready && applied.panel };
}
