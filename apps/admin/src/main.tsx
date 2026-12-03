import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { api } from '@ros/api-client';
import { createI18n, setLanguage, detectLanguage } from '@ros/i18n';

api.setAppType('admin');
const i18n = createI18n();
setLanguage(i18n, detectLanguage());

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
