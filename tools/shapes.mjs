// Copies what the Canvas app can place out of the design into src/apps/canvas/shapes.rs. Run: node tools/shapes.mjs
// Line icons are Lucide (ISC) and Tabler (MIT), logos are Devicon (MIT) and Codicons (CC BY 4.0).
import { readFileSync, writeFileSync } from 'node:fs';
const src = readFileSync(new URL('../../design/app/icons.js', import.meta.url), 'utf8');
const SHAPES = new Function(src.replace("'use strict';", '') + ';return SHAPES')();
const LINE = '<g fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">';
let out = `//! What can be put on a canvas, made from \`design/app/icons.js\` by \`tools/shapes.mjs\`. Line icons are Lucide (ISC) and
//! Tabler (MIT), logos are Devicon (MIT) and Codicons (CC BY 4.0). Logos belong to their owners and only name their products.

use rune::Icon;

use super::Shape;

pub static GROUPS: &[(&str, &[Shape])] = &[\n`;
let n = 0;
for (const [group, all] of Object.entries(SHAPES)) {
  out += `    ("${group}", &[\n`;
  for (const [key, name, body, also, color] of all) {
    const logo = group === 'Logos';
    const c = color ? `Some([${[1, 3, 5].map(i => '0x' + color.slice(i, i + 2)).join(', ')}])` : 'None';
    out += `        Shape { key: "${key}", name: "${name}", also: "${also || ''}", color: ${c}, icon: Icon { name: "shape-${key}", view: 24.0, body: r##"${logo ? '<g fill="currentColor">' : LINE}${body.replace(/'/g, '"')}</g>"## } },\n`;
    n++;
  }
  out += '    ]),\n';
}
writeFileSync(new URL('../src/apps/canvas/shapes.rs', import.meta.url), out + '];\n');
console.log(n, 'shapes');
