import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { ProxyManagerApp } from '../src/ProxyManagerApp.tsx';
import '../src/styles.css';

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <ProxyManagerApp />
    </StrictMode>,
  );
}
