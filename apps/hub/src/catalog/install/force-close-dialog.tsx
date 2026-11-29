import { AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent, Button } from '@egdev/ui';
import { useCallback } from 'react';
import { t } from '../../i18n';
import { useLocale } from '../../i18n/use-locale';
import { applyAccentVariables, DEFAULT_ACCENT, normalizeHex } from '../../settings/palette';

export function ForceCloseDialog({ name, accent, onAnswer }: { name: string; accent: string; onAnswer: (accept: boolean) => void }) {
  const locale = useLocale();
  const themeRef = useCallback(
    (node: HTMLSpanElement | null) => {
      const dialog = node?.closest<HTMLElement>('.local-app-alert-dialog');
      if (dialog) return applyAccentVariables(dialog, accent);
    },
    [accent],
  );

  return (
    <AlertDialog
      open
      onOpenChange={(open) => {
        if (!open) onAnswer(false);
      }}
    >
      <AlertDialogContent
        className="local-app-alert-dialog"
        data-custom-accent={normalizeHex(accent) !== DEFAULT_ACCENT ? '' : undefined}
        tone="danger"
        title={t(locale, 'install.forceClose.title', { name })}
        description={t(locale, 'install.forceClose.description')}
        actions={
          <>
            <span ref={themeRef} hidden />
            <AlertDialogCancel asChild>
              <Button variant="neutral" size="sm" type="button">
                {t(locale, 'install.forceClose.cancel')}
              </Button>
            </AlertDialogCancel>
            <AlertDialogAction asChild>
              <Button
                variant="primary"
                size="sm"
                type="button"
                onClick={(event) => {
                  // A generic close request means decline; send the explicit approval instead.
                  event.preventDefault();
                  onAnswer(true);
                }}
              >
                {t(locale, 'install.forceClose.confirm')}
              </Button>
            </AlertDialogAction>
          </>
        }
      />
    </AlertDialog>
  );
}
