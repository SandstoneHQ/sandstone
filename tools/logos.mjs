// Copies the app logos out of the design into src/logos.rs. Run: node tools/logos.mjs
import { readFileSync, writeFileSync } from 'node:fs';
const src = readFileSync(new URL('../../design/app/logos.js', import.meta.url), 'utf8');
const LOGO = new Function(src + ';return LOGO')();
let out = '//! App logos, made from `design/app/logos.js` by `tools/logos.mjs`: a tile in the app\'s colour and one white shape.\n\nuse rune::Icon;\n';
for (const [k, [c, body]] of Object.entries(LOGO))
  out += `\npub static ${k.toUpperCase()}: Icon = Icon {\n    name: "logo-${k}",\n    view: 48.0,\n    body: r##"<rect width="48" height="48" rx="11" fill="${c}"/>${body.replace(/'/g, '"')}"##,\n};\n`;
writeFileSync(new URL('../src/logos.rs', import.meta.url), out);
