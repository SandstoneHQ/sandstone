// Seals a few things as src/lock.rs does, with another library, and writes them to tests/sealed.txt.
// They were made once and have to open for ever, so this only runs again to add one: node tools/sealed.mjs
import { createCipheriv, createHash, createPrivateKey, createPublicKey, diffieHellman, hkdfSync, randomBytes } from 'node:crypto';
import { writeFileSync } from 'node:fs';

const LETTERS = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
const sha = (...b) => createHash('sha256').update(Buffer.concat(b.map((x) => Buffer.from(x)))).digest();
const stretch = (salt, secret, what) => Buffer.from(hkdfSync('sha256', secret, salt, 'sandstone 1 ' + what, 32));
const seal = (key, about, words, nonce = randomBytes(12)) => {
  const c = createCipheriv('aes-256-gcm', key, nonce).setAAD(Buffer.from(about));
  return Buffer.concat([Buffer.from([1]), nonce, c.update(words), c.final(), c.getAuthTag()]);
};
const secret = (b) => createPrivateKey({ key: Buffer.concat([Buffer.from('302e020100300506032b656e04220420', 'hex'), b]), format: 'der', type: 'pkcs8' });
const raw = (k) => createPublicKey(k).export({ format: 'der', type: 'spki' }).subarray(-32);
const spell = (b, n) => { const bits = [...b].map((x) => x.toString(2).padStart(8, '0')).join(''); return Array.from({ length: n }, (_, i) => LETTERS[parseInt(bits.slice(i * 5, i * 5 + 5), 2)]).join(''); };
const groups = (x) => x.match(/.{4}/g).join('-');

const key = Buffer.from(Array.from({ length: 32 }, (_, i) => i)), pair = secret(stretch('', key, 'pair')), once = secret(randomBytes(32));
const from = secret(stretch('', stretch('', key, 'somebody else'), 'pair')), shared = (k) => diffieHellman({ privateKey: k, publicKey: createPublicKey(pair) });
const box = stretch(Buffer.concat([raw(once), raw(from), raw(pair)]), Buffer.concat([shared(once), shared(from)]), 'box');
const letters = spell(sha('thirty letters'), 30);
writeFileSync(new URL('../tests/sealed.txt', import.meta.url), [
  'of ' + stretch('', key, 'note 12').toString('hex'),
  'box ' + seal(key, 'note 12 name', 'Harbour Tower \u{1f3d7}').toString('base64'),
  'public ' + raw(pair).toString('hex'),
  'letters ' + groups(spell(sha('sandstone letters ', raw(pair), raw(from)), 12)),
  'to ' + Buffer.concat([Buffer.from([1]), raw(once), seal(box, 'space 7 key 1', 'for you')]).toString('base64'),
  'once ' + seal(key, 'file 3', 'a picture', stretch('', key, 'once').subarray(0, 12)).toString('base64'),
  'recovery ' + groups(letters + spell(sha('sandstone recovery ' + letters), 2)),
  'recovery-key ' + stretch('', letters, 'recovery').toString('hex'),
].join('\n') + '\n');
