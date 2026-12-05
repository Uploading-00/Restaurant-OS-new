/** Pure helpers and the form shape shared by the customers screen and its parts. */
import type { Customer } from '@ros/types';

export interface CustomerForm {
  full_name: string;
  phone: string;
  email: string;
  notes: string;
}

/** Empty optional fields are sent as null, so the form keeps them as ''. */
export const EMPTY_FORM: CustomerForm = { full_name: '', phone: '', email: '', notes: '' };

export const formFor = (customer: Customer): CustomerForm => ({
  full_name: customer.full_name,
  phone: customer.phone ?? '',
  email: customer.email ?? '',
  notes: customer.notes ?? '',
});
