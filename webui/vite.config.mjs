import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createPochitaViteConfig } from '@gojona/config';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const kitRoot = process.env.POCHITA_KIT_ROOT?.trim()
  ? path.resolve(process.env.POCHITA_KIT_ROOT)
  : undefined;

export default createPochitaViteConfig({
  outDir: path.resolve(__dirname, '../out/stage/plugin/web'),
  port: 5179,
  ...(kitRoot ? { kitRoot } : {}),
  surface: 'native-glass',
  server: {
    fs: {
      allow: kitRoot ? [__dirname, kitRoot] : [__dirname],
    },
  },
});
