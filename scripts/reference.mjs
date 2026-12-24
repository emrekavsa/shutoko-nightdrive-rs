// Bırakılan Three.js sürümünden modül yükler (test fixture üreticileri ve lightgrid-check için).
// Kaynak özel `shutoko-nightdrive` deposunun arşiv dalıdır; bir kez indirmek için:
//   npm --prefix scripts ci && npm --prefix scripts run reference
// Başka bir kopya kullanmak için: SHUTOKO_JS_REFERENCE=/yol
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

// scripts/ altında durur ki içindeki `import 'three'` scripts/node_modules'tan çözülsün.
export const referenceRoot = process.env.SHUTOKO_JS_REFERENCE
  || fileURLToPath(new URL('./.js-reference', import.meta.url));

export async function reference(file) {
  const full = path.join(referenceRoot, file);
  if (!fs.existsSync(full)) {
    throw new Error(`JS referansı yok: ${full}\nİndirmek için: npm --prefix scripts run reference`);
  }
  return import(pathToFileURL(full).href);
}
