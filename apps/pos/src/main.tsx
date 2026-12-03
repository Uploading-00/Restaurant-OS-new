import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { api } from '@ros/api-client';
import { createI18n, setLanguage, detectLanguage } from '@ros/i18n';

api.setAppType('pos');
const i18n = createI18n();
// Ensure the document direction matches the stored/initial language.
setLanguage(i18n, detectLanguage());

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
