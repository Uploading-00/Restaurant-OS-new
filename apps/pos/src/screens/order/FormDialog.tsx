/**
 * The shape every small order dialog shares: a title, its fields, and one
 * full-width submit. The variant is the only visual difference between them.
 */
import type { ReactNode } from 'react';
import { Button, Dialog } from '@ros/ui';

/** Props the screen hands to every dialog it opens. */
export type Shell = { open: boolean; onClose: () => void };

export function FormDialog({
  open,
  onClose,
  title,
  submitLabel,
  onSubmit,
  disabled,
  variant = 'primary',
  wide,
  children,
}: Shell & {
  title: string;
  submitLabel: string;
  onSubmit: () => void;
  disabled?: boolean;
  variant?: 'primary' | 'danger' | 'success';
  wide?: boolean;
  children: ReactNode;
}) {
  return (
    <Dialog open={open} onClose={onClose} title={title} wide={wide}>
      {children}
      <Button variant={variant} style={{ width: '100%' }} disabled={disabled} onClick={onSubmit}>
        {submitLabel}
      </Button>
    </Dialog>
  );
}
