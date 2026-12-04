/**
 * Restaurant OS — Kitchen Display System (Phase 4), entry point.
 *
 * Sets the app type, the initial language and mounts the app inside the
 * shared error boundary, theme and toaster. The screen lives in ./KdsApp.
 */
import ReactDOM from 'react-dom/client';
import { api } from '@ros/api-client';
import { createI18n, detectLanguage, setLanguage } from '@ros/i18n';
import { ErrorBoundary, ThemeProvider, ToasterProvider } from '@ros/ui';
import { KdsApp } from './KdsApp';

api.setAppType('kds');
const i18n = createI18n();
setLanguage(i18n, detectLanguage());

ReactDOM.createRoot(document.getElementById('root')!).render(
  <ErrorBoundary>
    <ThemeProvider>
      <ToasterProvider>
        <KdsApp />
      </ToasterProvider>
    </ThemeProvider>
  </ErrorBoundary>,
);
