# SideVeil Proxy WebUI Guidelines

Applies to `webui/` and compiled plugin assets in `out/stage/plugin/web/`.

- **Stack & Build**: Author all plugin UI as React + TypeScript + Tailwind CSS v4 modules using `@gojona/ui`, `@gojona/bridge`, `@gojona/sideveil-sdk`, and `createPochitaViteConfig({ surface: 'native-glass', ... })`. Never hand-code standalone inline HTML/CSS/JS bundles.
- **Semantic Tokens Only**: Never hardcode surface, border, or text hex colors. Bind semantic CSS tokens (`--surface-*`, `--text-*`, `--border-hairline`, `--glass-divider`, `--accent`, `--radius-*`).
- **Bridge Abstraction**: Never access `window.__POCHITA_HOST__`, `window.ksu`, or raw `window.postMessage` directly. Route all RPCs and container actions through `@gojona/bridge` and `@gojona/sideveil-sdk`.
- **UI Copy, Accessibility & File Size**: Use Simplified Chinese (`zh-CN`) for user-facing labels and prompts, provide `aria-label` or `aria-labelledby` on every interactive control, and keep source files `<= 300` lines (hard limit `400`).
- **Verification**: Run `mise run webui:check` (`pnpm check` inside `webui/`).
