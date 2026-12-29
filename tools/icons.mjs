// Copies the interface's icons out of the design (Lucide, ISC) into src/icons.rs. Run: node tools/icons.mjs
import { readFileSync, writeFileSync } from 'node:fs';
const src = readFileSync(new URL('../../design/app/app.js', import.meta.url), 'utf8');
const m = /const I = Object\.fromEntries\(Object\.entries\((\{.*?\})\)/s.exec(src);
const icons = JSON.parse(m[1]);
const old = readFileSync(new URL('../src/icons.rs', import.meta.url), 'utf8');
const have = new Map([...old.matchAll(/pub static (\w+): Icon = Icon \{\n    name: "([^"]+)",[\s\S]*?\n\};\n/g)].map(x => [x[1], x[0]]));
const out = [old.slice(0, old.indexOf('pub static'))];
const names = { new: 'NEW', type: 'TYPE' };
for (const [, text] of have) out.push(text + '\n');
for (const [k, v] of Object.entries(icons)) {
  const id = (names[k] || k).toUpperCase().replace(/\W/g, '_');
  if (have.has(id)) continue;
  out.push(`pub static ${id}: Icon = Icon {\n    name: "${k}",\n    view: 24.0,\n    body: r##"<g fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">${v.replace(/'/g, '"')}</g>"##,\n};\n\n`);
}
writeFileSync(new URL('../src/icons.rs', import.meta.url), out.join('').trimEnd() + '\n');
console.log(out.length - 1, 'icons');
