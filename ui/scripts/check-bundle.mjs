import { readdirSync, readFileSync } from 'node:fs';

const dir = new URL('../dist/assets/', import.meta.url);
const js = readdirSync(dir)
  .filter((f) => f.endsWith('.js'))
  .map((f) => readFileSync(new URL(f, dir), 'utf8'))
  .join('\n');
const missing = ['bootstrap_app', 'save_document', 'menu-action'].filter((s) => !js.includes(s));
if (missing.length > 0) {
  console.error(`UI bundle lacks: ${missing.join(', ')}`);
  process.exit(1);
}
