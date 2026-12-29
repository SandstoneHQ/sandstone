// The logos of the apps that notes come from, from Simple Icons (CC0), on tiles like those of our own apps.
// Run: node tools/brands.mjs FOLDER_OF_SIMPLE_ICONS
import { readFileSync, writeFileSync } from 'node:fs';
const from = process.argv[2], path = (n) => /<path d="([^"]+)"/.exec(readFileSync(`${from}/icons/${n}.svg`, 'utf8'))[1];
const tile = (c, edge) => `<rect width="48" height="48" rx="11" fill="${c}"/>` + (edge ? `<rect x="0.75" y="0.75" width="46.5" height="46.5" rx="10.25" fill="none" stroke="#000" stroke-opacity=".16" stroke-width="1.5"/>` : '');
const shape = (n, c, side) => `<path transform="translate(${(48 - side) / 2} ${(48 - side) / 2}) scale(${side / 24})" fill="${c}" d="${path(n)}"/>`;
const all = {
  EVERNOTE: tile('#00a82d') + shape('evernote', '#fff', 29),
  NOTION: tile('#fff', true) + shape('notion', '#191919', 29),
  OBSIDIAN: tile('#7c3aed') + shape('obsidian', '#fff', 30),
  // Not Apple's own, only a pad that looks like one.
  PAD: tile('#fff', true) + '<path d="M11 0h26a11 11 0 0 1 11 11v3.500H0V11A11 11 0 0 1 11 0z" fill="#f7c52b"/><path d="M9 23h30M9 30.500h30M9 38h19" stroke="#b9b6ae" stroke-width="2.600" stroke-linecap="round"/>',
  MARKDOWN: tile('#4c4f58') + shape('markdown', '#fff', 31),
};
let out = '//! The logos of the apps that notes come from, made by `tools/brands.mjs`. The shapes are from Simple Icons (CC0), and the logos belong to those who make the apps.\n\nuse rune::Icon;\n';
for (const [k, body] of Object.entries(all)) out += `\npub static ${k}: Icon = Icon {\n    name: "brand-${k.toLowerCase()}",\n    view: 48.0,\n    body: r##"${body}"##,\n};\n`;
writeFileSync(new URL('../src/brands.rs', import.meta.url), out);
