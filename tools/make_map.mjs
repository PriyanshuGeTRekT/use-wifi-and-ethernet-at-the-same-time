// Turns Natural Earth's public-domain land shapes into a small dot grid and one point per country.
// In a folder with world-atlas, topojson-client and iso-3166-1 installed: node make_map.mjs > ui/src/world.ts
import fs from "node:fs";
import { createRequire } from "node:module";
const need = createRequire(process.cwd() + "/");
const { feature } = need("topojson-client"), iso = need("iso-3166-1");
const topo = JSON.parse(fs.readFileSync(need.resolve("world-atlas/countries-50m.json")));
const W = 150, TOP = 78, BOTTOM = -56, H = Math.round((W * (TOP - BOTTOM)) / 360);
const polys = feature(topo, topo.objects.countries).features.map((f) => ({ id: f.id, p: f.geometry.type === "Polygon" ? [f.geometry.coordinates] : f.geometry.coordinates }));
const inRing = (x, y, r) => { let c = false; for (let i = 0, j = r.length - 1; i < r.length; j = i++) if ((r[i][1] > y) !== (r[j][1] > y) && x < ((r[j][0] - r[i][0]) * (y - r[i][1])) / (r[j][1] - r[i][1]) + r[i][0]) c = !c; return c; };
const inPoly = (x, y, p) => inRing(x, y, p[0]) && !p.slice(1).some((h) => inRing(x, y, h));
const area = (r) => Math.abs(r.reduce((s, p, i) => s + p[0] * r[(i + 1) % r.length][1] - r[(i + 1) % r.length][0] * p[1], 0) / 2);
const rows = [];
for (let j = 0; j < H; j++) { let s = ""; for (let i = 0; i < W; i++) { const x = -180 + ((i + 0.5) * 360) / W, y = TOP - ((j + 0.5) * 360) / W; s += polys.some((c) => c.p.some((p) => inPoly(x, y, p))) ? "1" : "0"; } rows.push(s); }
const hex = rows.map((r) => r.padEnd(Math.ceil(W / 4) * 4, "0").replace(/.{4}/g, (b) => parseInt(b, 2).toString(16)));
const at = {};
for (const c of polys) {
  const a2 = iso.whereNumeric(c.id)?.alpha2; if (!a2) continue;
  // The middle of the largest piece, so France is in Europe and the USA is not in Alaska.
  const r = c.p.map((p) => p[0]).sort((a, b) => area(b) - area(a))[0];
  let A = 0, X = 0, Y = 0; r.forEach((p, i) => { const q = r[(i + 1) % r.length], k = p[0] * q[1] - q[0] * p[1]; A += k; X += (p[0] + q[0]) * k; Y += (p[1] + q[1]) * k; });
  at[a2] = [Math.round((X / (3 * A)) * 10) / 10, Math.round((Y / (3 * A)) * 10) / 10];
}
console.log(`// Made by tools/make_map.mjs from Natural Earth (public domain).\nexport const COLS = ${W}, ROWS = ${H}, TOP = ${TOP};\nexport const LAND = ${JSON.stringify(hex.join("|"))};\n/** Country code -> [longitude, latitude] */\nexport const AT: Record<string, [number, number]> = ${JSON.stringify(at)};`);
