/** Pure helpers and the form shape shared by the users screen and its parts. */
import type { User } from '@ros/types';

/** Older accounts predate the flag, so "missing" means active. */
export const isActive = (u: User) => u.is_active !== false;

export const roleNames = (u: User) => u.roles.map((r) => r.name).join(', ') || '—';

export interface UserForm {
  username: string;
  full_name: string;
  password: string;
  pin: string;
  role_ids: string[];
}

export const EMPTY_FORM: UserForm = {
  username: '',
  full_name: '',
  password: '',
  pin: '',
  role_ids: [],
};

/** Editing prefills the account; the secrets are never sent back by the server. */
export const formFor = (u: User): UserForm => ({
  username: u.username,
  full_name: u.full_name ?? '',
  password: '',
  pin: '',
  role_ids: u.roles.map((r) => r.id),
});
