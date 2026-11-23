import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { ProxyPluginApp } from './src/ProxyPluginApp.tsx';
import './src/styles.css';

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <ProxyPluginApp />
    </StrictMode>,
  );
}
