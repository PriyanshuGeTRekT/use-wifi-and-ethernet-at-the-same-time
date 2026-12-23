// Draws the icon (two fibres that become one cable) as SVG. node tools/make_icon.mjs > docs/icon.svg
const S = 1024, L = -90, R = 1114, A = 318, turns = 1.27;
const at = (x) => (x - L) / (R - L);
// Wide apart on the left, tight on the right.
const amp = (t) => A * (1 - 0.62 * t ** 1.1);
const ang = (t) => Math.PI * 2 * turns * t ** 1.05 + 0.12;
const y = (x, s) => S / 2 + s * amp(at(x)) * Math.cos(ang(at(x)));
const depth = (x, s) => s * Math.sin(ang(at(x)));
const line = (s, a, b) => { let d = ""; for (let x = a; x <= b + 0.1; x += 6) d += `${d ? "L" : "M"}${x.toFixed(1)} ${y(x, s).toFixed(1)}`; return d; };
const w = 158;
const strand = (s, a, b, more = 0) => {
  const c = s > 0 ? ["#8CBEFF", "#3D8BFF", "#1D58C4"] : ["#FFC98C", "#F28A1E", "#B2560A"];
  return `<path d="${line(s, a, b)}" stroke="${c[2]}" stroke-width="${w}"/><path d="${line(s, a - more, b + more)}" stroke="${c[1]}" stroke-width="${w * 0.76}" transform="translate(0 -9)"/><path d="${line(s, a - more * 2.4, b + more * 2.4)}" stroke="${c[0]}" stroke-width="${w * 0.17}" transform="translate(0 -36)" opacity="${more ? 1 : 0.95}"/>`;
};
// Both strands in full, then the one in front once more around each crossing. Its shadow falls only on the other strand.
let body = strand(-1, L, R) + strand(1, L, R), masks = "", n = 0;
for (let x = L; x < R; x++) if (Math.sign(Math.cos(ang(at(x)))) !== Math.sign(Math.cos(ang(at(x + 1))))) {
  const front = depth(x, 1) > 0 ? 1 : -1;
  masks += `<mask id="m${++n}" maskUnits="userSpaceOnUse" x="-200" y="0" width="1500" height="1024"><path d="${line(-front, x - 200, x + 200)}" stroke="#fff" stroke-width="${w + 4}" fill="none"/></mask>`;
  body += strand(-front, x - 100, x + 100, 26) + `<g mask="url(#m${n})"><path d="${line(front, x - 170, x + 170)}" stroke="#05191F" stroke-width="${w + 54}"/></g>` + strand(front, x - 130, x + 130, 26);
}
console.log(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${S} ${S}"><defs><linearGradient id="b" x1="0" y1="0" x2="0.4" y2="1"><stop offset="0" stop-color="#12505E"/><stop offset="1" stop-color="#062029"/></linearGradient><clipPath id="c"><rect width="${S}" height="${S}" rx="228"/></clipPath>${masks}</defs><rect width="${S}" height="${S}" rx="228" fill="url(#b)"/><g clip-path="url(#c)" fill="none">${body}</g></svg>`);
