// Bırakılan Three.js sürümünün yalnız src/ klasörünü arşiv dalından indirir (özel depo; git erişimi gerekir).
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';

const dir = fileURLToPath(new URL('./.js-reference', import.meta.url));
if (fs.existsSync(dir)) {
  console.log(`Zaten var: ${dir}`);
} else {
  const git = (...args) => execFileSync('git', args, { stdio: 'inherit' });
  try {
    git('clone', '--depth', '1', '--filter=blob:none', '--sparse', '--branch', 'arsiv/son-hal-20261224',
      'https://github.com/emrekavsa/shutoko-nightdrive.git', dir);
    git('-C', dir, 'sparse-checkout', 'set', '--no-cone', '/src/', '/package.json');
  } catch (error) {
    fs.rmSync(dir, { recursive: true, force: true }); // yarım klon "zaten var" sanılmasın
    throw error;
  }
}
