/** Pure helpers and the form shape shared by the employees screen and its parts. */
import type { Employee } from '@ros/types';

export interface EmployeeForm {
  full_name: string;
  position: string;
  phone: string;
  email: string;
  hire_date: string;
  user_id: string;
}

/** Empty optional fields are sent as null, so the form keeps them as ''. */
export const EMPTY_FORM: EmployeeForm = {
  full_name: '',
  position: '',
  phone: '',
  email: '',
  hire_date: '',
  user_id: '',
};

export const formFor = (employee: Employee): EmployeeForm => ({
  full_name: employee.full_name,
  position: employee.position ?? '',
  phone: employee.phone ?? '',
  email: employee.email ?? '',
  hire_date: employee.hire_date ?? '',
  user_id: employee.user_id ?? '',
});

/** A login account the employee can be linked to (users.view required). */
export interface UserOption {
  id: string;
  username: string;
}
