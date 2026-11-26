import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createPochitaViteConfig } from '@gojona/config';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const kitRoot = process.env.POCHITA_KIT_ROOT?.trim()
  ? path.resolve(process.env.POCHITA_KIT_ROOT)
  : undefined;

const baseConfig = createPochitaViteConfig({
  outDir: path.resolve(__dirname, '../out/stage/webroot'),
  port: 5180,
  ...(kitRoot ? { kitRoot } : {}),
  surface: 'standalone',
  server: {
    fs: {
      allow: kitRoot ? [__dirname, kitRoot] : [__dirname],
    },
  },
});

export default {
  ...baseConfig,
  root: path.resolve(__dirname, 'webroot'),
  publicDir: path.resolve(__dirname, 'public'),
};
