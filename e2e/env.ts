/**
 * Shared E2E environment. The suite never touches the development database:
 * `global-setup.ts` recreates a dedicated `restaurant_os_e2e` database, and the
 * server started by Playwright runs its migrations against it.
 */
export const E2E_DB_NAME = process.env.E2E_DB_NAME ?? 'restaurant_os_e2e';

/** Admin connection used only to drop/create the E2E database. */
export const E2E_ADMIN_DATABASE_URL =
  process.env.E2E_ADMIN_DATABASE_URL ??
  'postgres://restaurant_os:restaurant_os@127.0.0.1:5432/postgres';

/** Server the app under test talks to (the dev server keeps 8080). */
export const E2E_API_PORT = Number(process.env.E2E_API_PORT ?? 8090);

export const E2E_API_URL = `http://127.0.0.1:${E2E_API_PORT}`;

export const E2E_DATABASE_URL =
  process.env.E2E_DATABASE_URL ??
  `postgres://restaurant_os:restaurant_os@127.0.0.1:5432/${E2E_DB_NAME}`;

/** UI port kept away from the dev servers and other local checkouts. */
export const E2E_UI_PORT = Number(process.env.E2E_UI_PORT ?? 5190);

export const E2E_UI_URL = `http://127.0.0.1:${E2E_UI_PORT}`;

/** POS and KDS dev servers used by their own projects. */
export const E2E_POS_PORT = Number(process.env.E2E_POS_PORT ?? 5191);
export const E2E_KDS_PORT = Number(process.env.E2E_KDS_PORT ?? 5192);

/** QR Menu dev server (Product Scope v1.1, W2). */
export const E2E_QR_PORT = Number(process.env.E2E_QR_PORT ?? 5193);
export const E2E_QR_URL = `http://127.0.0.1:${E2E_QR_PORT}`;

export const E2E_POS_URL = `http://127.0.0.1:${E2E_POS_PORT}`;
export const E2E_KDS_URL = `http://127.0.0.1:${E2E_KDS_PORT}`;

/** Bootstrap owner created by the server on an empty database. */
export const E2E_OWNER = {
  username: process.env.E2E_OWNER_USERNAME ?? 'owner',
  password: process.env.E2E_OWNER_PASSWORD ?? 'OwnerPass.2024',
};

/** Where the authenticated browser state is cached between projects. */
export const E2E_STATE_PATH = 'e2e/.auth/state.json';
