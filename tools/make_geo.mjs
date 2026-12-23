// Packs two public-domain tables into crates/engine/data/geo.bin, so LaneFuse can name the country and
// provider behind an address without asking anyone.
//
//   npm i --no-save @ip-location-db/geo-whois-asn-country @ip-location-db/iptoasn-asn
//   node tools/make_geo.mjs [folder that holds node_modules]
//
// Layout after inflating: name count, then names (length + bytes). Then four tables (country v4, country v6,
// provider v4, provider v6): entry count, then per entry how far its start is from the last one and an index
// (0 = nothing known). All numbers are LEB128. IPv6 starts are the top 48 bits. Countries are 'A'*26+'A' + 1.
import { readFileSync, writeFileSync } from 'node:fs'
import { deflateRawSync } from 'node:zlib'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const base = join(process.argv[2] ?? join(here, '..'), 'node_modules/@ip-location-db')
const rows = (f) => readFileSync(join(base, f), 'utf8').split('\n').filter(Boolean)
const cut = (line, n) => {            // the first n fields, then the rest without its quotes
  const out = []
  let at = 0
  for (let i = 0; i < n; i++) { const c = line.indexOf(',', at); out.push(line.slice(at, c)); at = c + 1 }
  return [...out, line.slice(at).trim().replace(/^"|"$/g, '').replaceAll('""', '"')]
}

const KNOWN = [[/^GOOGLE/, 'Google'], [/^CLOUDFLARE/, 'Cloudflare'], [/^AMAZON/, 'Amazon AWS'], [/^MICROSOFT/, 'Microsoft'],
  [/^FACEBOOK/, 'Meta'], [/^AKAMAI/, 'Akamai'], [/^FASTLY/, 'Fastly'], [/^APPLE/, 'Apple'], [/^GITHUB/, 'GitHub'],
  [/^(VALVE|STEAM)/, 'Valve (Steam)'], [/^NETFLIX|^AS-SSI|^SSI-/, 'Netflix'], [/^TWITTER/, 'X (Twitter)'], [/^OVH/, 'OVH'],
  [/^HETZNER/, 'Hetzner'], [/^DIGITALOCEAN/, 'DigitalOcean'], [/^TELEGRAM/, 'Telegram'], [/^TWITCH/, 'Twitch'],
  [/^LIMELIGHT|^EDGIO/, 'Edgio'], [/^LEASEWEB/, 'Leaseweb'], [/^RIOT/, 'Riot Games'], [/^BLIZZARD/, 'Blizzard'],
  [/^DROPBOX/, 'Dropbox'], [/^CDN77|^CDNEXT/, 'CDN77'], [/^ALIBABA/, 'Alibaba Cloud'], [/^TENCENT/, 'Tencent'],
  [/^ORACLE/, 'Oracle'], [/^LINODE|^AKAMAI-LINODE/, 'Akamai (Linode)'], [/^ZOOM-/, 'Zoom'], [/^ROBLOX/, 'Roblox'],
  [/^BHARTI|^AIRTEL/, 'Airtel'], [/^RELIANCEJIO/, 'Jio'], [/^SPOTIFY/, 'Spotify'], [/^SONY/, 'Sony']]
function tidy(raw) {
  for (const [r, n] of KNOWN) if (r.test(raw.toUpperCase())) return n
  const [head, ...rest] = raw.split(' ')
  let s = rest.length && /^[A-Z0-9_.-]+$/.test(head) ? rest.join(' ') : raw   // "HANDLE Real Name" -> "Real Name"
  s = s.replace(/[,.]?\s+(inc|llc|ltd|limited|corp|corporation|co|gmbh|s\.?a|b\.?v|pvt|pty|private|plc|srl|ag)\b.*$/i, '')
  s = s.replace(/^[-\s]+|[-,.\s]+$/g, '') || raw
  while (Buffer.byteLength(s) > 48) s = s.slice(0, -1)
  return s
}

const names = [], seen = new Map()
const nameId = (n) => { if (!seen.has(n)) { seen.set(n, names.length); names.push(n) } return seen.get(n) + 1 }
const country = (c) => /^[A-Z]{2}$/.test(c) ? (c.charCodeAt(0) - 65) * 26 + c.charCodeAt(1) - 65 + 1 : 0

function table(file, fields, value, six) {
  const out = []
  let end = -1n, last = null
  const top = (s) => six ? BigInt(s) >> 80n : BigInt(s)
  const add = (start, v) => {
    if (v === last) return
    if (out.length && out.at(-1)[0] === start) out.pop()
    out.push([start, v]); last = v
  }
  for (const line of rows(file)) {
    const f = cut(line, fields)
    const a = top(f[0]), b = top(f[1])
    if (a > end + 1n) add(end + 1n, 0)
    add(a, value(f))
    end = b
  }
  add(end + 1n, 0)
  return out
}
const tables = [
  table('geo-whois-asn-country/geo-whois-asn-country-ipv4-num.csv', 2, (f) => country(f[2]), false),
  table('geo-whois-asn-country/geo-whois-asn-country-ipv6-num.csv', 2, (f) => country(f[2]), true),
  table('iptoasn-asn/iptoasn-asn-ipv4-num.csv', 3, (f) => nameId(tidy(f[3])), false),
  table('iptoasn-asn/iptoasn-asn-ipv6-num.csv', 3, (f) => nameId(tidy(f[3])), true),
]
const bytes = []
const num = (n) => { n = BigInt(n); do { let b = Number(n & 127n); n >>= 7n; bytes.push(n ? b | 128 : b) } while (n) }
num(names.length)
for (const n of names) { const b = Buffer.from(n); bytes.push(b.length); for (const x of b) bytes.push(x) }
for (const t of tables) {
  num(t.length)
  let p = 0n
  for (const [s, v] of t) { num(s - p); num(v); p = s }
}
const z = deflateRawSync(Buffer.from(bytes), { level: 9 })
writeFileSync(join(here, '../crates/engine/data/geo.bin'), z)
console.log(names.length, 'names,', tables.map((t) => t.length).join(' / '), 'ranges,', (z.length / 1e6).toFixed(2), 'MB')
