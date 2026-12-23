// The picture of the app: every link is a glowing glass fibre. Apart while LaneFuse is off, twisted
// into one cable while it is on. Thickness follows each link's share of the traffic, and the light
// running through a fibre follows its speed. Drawn by one WebGL2 fragment shader.
export interface Strand { color: [number, number, number]; load: number; share: number; alive: number; main: boolean }
export interface Scene { strands: Strand[]; fused: boolean; light: boolean }

const FRAG = `#version 300 es
precision highp float;
uniform vec2 res; uniform float time, fuse, pale; uniform int n, chief;
uniform vec3 col[6]; uniform vec4 st[6]; // load, share, alive, how far the light has run
out vec4 o;
const float TAU = 6.2831853;
float hash(vec2 p){ p = fract(p * vec2(123.34, 345.45)); p += dot(p, p + 34.345); return fract(p.x * p.y); }
float noise(vec2 p){ vec2 i = floor(p), f = fract(p); f = f*f*(3.-2.*f); return mix(mix(hash(i), hash(i+vec2(1,0)), f.x), mix(hash(i+vec2(0,1)), hash(i+vec2(1,1)), f.x), f.y); }
float lane(int i){ return (float(i) - float(n-1)*.5) * min(.29, .78/float(max(n,2))); }
// Height of fibre i at x (0 to 1), and how near it is to the viewer.
vec2 path(int i, float x){
  // The lanes run together towards the switch, which hides the splice, and leave it as one twisted cable.
  float y0 = lane(i), k = smoothstep(.29, .5, x);
  float ang = TAU*float(i)/float(n) + (x-.3)*13. - time*.22;
  float amp = (n > 1 ? .118 : 0.) * smoothstep(.49, .61, x) * (1. - .22*smoothstep(.7, 1., x));
  float on = mix(y0, 0., k) + amp*sin(ang), off = i == chief ? mix(y0, 0., k) : y0;
  return vec2(mix(off, on, fuse), mix(i == chief ? .5 : 0., x < .5 ? -abs(y0) : cos(ang), fuse));
}
void main(){
  vec2 uv = gl_FragCoord.xy / res; float asp = res.x/res.y, x = uv.x, y = .5 - uv.y;
  vec3 c = vec3(0.); float a = 0.;
  // Depth lines of a sea chart, barely visible.
  float h = noise(vec2(x*asp, y)*2.1 + 3.)*.65 + noise(vec2(x*asp, y)*4.7 + 9.)*.35; h *= 9.;
  float w = fwidth(h), ln = (1. - smoothstep(0., w*1.3, abs(fract(h)-.5)))*smoothstep(0.,.25,min(uv.y,1.-uv.y)*2.);
  vec3 lc = mix(vec3(.45,.82,.88), vec3(.05,.35,.42), pale); c += lc*ln*mix(.07,.10,pale); a += ln*mix(.07,.10,pale);
  vec2 p[6]; float dist[6], rad[6], vis[6];
  for (int i=0;i<n;i++){
    p[i] = path(i,x); float s = (path(i,x+.002).x - p[i].x)/(.002*asp);
    dist[i] = (y-p[i].x)/sqrt(1.+s*s);
    rad[i] = mix(.0085, .0085 + .030*sqrt(st[i].y), st[i].z) * mix(.8, 1., st[i].z);
    float end = i == chief ? 1. : mix(1.-smoothstep(.27,.38,x), 1., fuse);
    vis[i] = end*mix(.30, 1., st[i].z);
  }
  bool done[6]; for (int i=0;i<6;i++) done[i]=false;
  for (int k=0;k<n;k++){
    int b=-1; for (int i=0;i<n;i++) if(!done[i] && (b<0 || p[i].y<p[b].y)) b=i;
    done[b]=true;
    float r=rad[b], d=abs(dist[b]), q=dist[b]/r, load=st[b].x, v=vis[b], px=1.4/res.y; vec3 k0=col[b];
    // Glow around the fibre, brighter where a packet of light passes.
    float run = fract(x*2.6 - st[b].w + float(b)*.37), pulse = exp(-run*5.5) + exp(-(1.-run)*38.);
    float glow = exp(-max(d-r,0.)*mix(26.,40.,pale))*(.05+.36*load*(.45+pulse))*v*mix(1.,.5,pale);
    c = c*(1.-glow*pale) + k0*glow; a = a*(1.-glow)+glow;
    float shade = smoothstep(r*2.3, r*.9, d)*.55*v*step(.001,float(k)); c *= 1.-shade*mix(1.,.35,pale);
    float m = smoothstep(r+px, r-px, d)*v; if (m<=0.) continue;
    float nz = sqrt(max(0.,1.-q*q)), lit = clamp(dot(vec3(0.,q,nz), normalize(vec3(-.1,-.75,.65))),0.,1.);
    vec3 body = k0*(.20 + .55*lit) + k0*pow(1.-nz,2.)*.35;
    float core = exp(-q*q*5.)*(.10 + .55*load*(.35+pulse*1.3)); body += mix(k0,vec3(1.),.55)*core;
    body += vec3(1.)*pow(max(0.,dot(vec3(0.,q,nz), normalize(vec3(0.,-.55,.84)))),26.)*.42;
    body = mix(body, mix(body, k0, .35)*1.06, pale);
    c = mix(c, body, m); a = mix(a, 1., m);
  }
  o = vec4(c, clamp(a,0.,1.));
}`;

export class Braid {
  private gl: WebGL2RenderingContext | null = null; private u: Record<string, WebGLUniformLocation | null> = {}; private raf = 0; private last = 0; private time = 0;
  private fuse: number; private now: { load: number; share: number; alive: number; run: number }[] = [];
  private calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  private seen = new IntersectionObserver(([e]) => (this.visible = e.isIntersecting));
  private visible = true;
  /** `flat` hears whether the graphics chip can't draw this, so a plain picture is needed instead. */
  constructor(private c: HTMLCanvasElement, public scene: Scene, private flat: (yes: boolean) => void) {
    this.fuse = scene.fused ? 1 : 0;
    this.open();
    c.addEventListener("webglcontextlost", (e) => { e.preventDefault(); this.gl = null; this.flat(true); });
    c.addEventListener("webglcontextrestored", () => this.open());
    this.seen.observe(c);
    this.frame = this.frame.bind(this);
    this.raf = requestAnimationFrame(this.frame);
  }
  private open() {
    this.gl = this.c.getContext("webgl2", { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: "low-power" });
    if (!this.gl || !this.build()) this.gl = null;
    this.flat(!this.gl);
  }
  private build() {
    // Without a working graphics chip (virtual machines, a driver that just crashed) these are null.
    const g = this.gl!, pr = g.createProgram();
    if (!pr) return false;
    for (const [t, s] of [[g.VERTEX_SHADER, "#version 300 es\nvoid main(){ gl_Position = vec4(vec2(gl_VertexID == 1 ? 3 : -1, gl_VertexID == 2 ? 3 : -1), 0, 1); }"], [g.FRAGMENT_SHADER, FRAG]] as const) {
      const sh = g.createShader(t);
      if (!sh) return false;
      g.shaderSource(sh, s); g.compileShader(sh);
      if (!g.getShaderParameter(sh, g.COMPILE_STATUS)) { console.error(g.getShaderInfoLog(sh)); return false; }
      g.attachShader(pr, sh);
    }
    g.linkProgram(pr);
    if (!g.getProgramParameter(pr, g.LINK_STATUS)) return false;
    g.useProgram(pr); g.bindVertexArray(g.createVertexArray());
    for (const n of ["res", "time", "fuse", "pale", "n", "chief", "col", "st"]) this.u[n] = g.getUniformLocation(pr, n);
    return true;
  }
  private frame(t: number) {
    this.raf = requestAnimationFrame(this.frame);
    // 40 pictures a second look smooth here and leave the graphics chip mostly idle.
    if (document.hidden || !this.visible || t - this.last < 23) return;
    const dt = Math.min(0.1, (t - this.last) / 1000), ease = (r: number) => 1 - Math.exp(-dt * r);
    this.last = t;
    const { strands, fused, light } = this.scene, n = Math.min(6, strands.length), g = this.gl, still = this.calm ? 0 : 1;
    this.time += dt * still;
    this.fuse += ((fused ? 1 : 0) - this.fuse) * (this.calm ? 1 : ease(3.2));
    while (this.now.length < n) this.now.push({ load: 0, share: 0.3, alive: 1, run: 0 });
    for (let i = 0; i < n; i++) {
      const a = this.now[i], b = strands[i];
      a.load += (b.load - a.load) * ease(2.5); a.share += (b.share - a.share) * ease(1.6); a.alive += (b.alive - a.alive) * ease(3);
      a.run = (a.run + dt * still * (0.05 + a.load * 0.75)) % 1;
    }
    if (!g) return;
    const s = Math.min(devicePixelRatio || 1, 1.75), w = Math.round(this.c.clientWidth * s), h = Math.round(this.c.clientHeight * s);
    if (!w || !h) return;
    if (this.c.width !== w || this.c.height !== h) { this.c.width = w; this.c.height = h; }
    g.viewport(0, 0, w, h); g.clearColor(0, 0, 0, 0); g.clear(g.COLOR_BUFFER_BIT);
    if (!n) return;
    g.uniform2f(this.u.res, w, h); g.uniform1f(this.u.time, this.time); g.uniform1f(this.u.fuse, this.fuse); g.uniform1f(this.u.pale, light ? 1 : 0);
    g.uniform1i(this.u.n, n); g.uniform1i(this.u.chief, Math.max(0, strands.slice(0, n).findIndex((x) => x.main)));
    g.uniform3fv(this.u.col, strands.slice(0, n).flatMap((x) => x.color));
    g.uniform4fv(this.u.st, this.now.slice(0, n).flatMap((x) => [x.load, x.share, x.alive, x.run]));
    g.drawArrays(g.TRIANGLES, 0, 3);
  }
  stop() { cancelAnimationFrame(this.raf); this.seen.disconnect(); }
}
/** Centre of lane i as a fraction of the height, matching the shader. */
export const laneY = (i: number, n: number) => 0.5 + (i - (n - 1) / 2) * Math.min(0.29, 0.78 / Math.max(n, 2));
/** The same fibres as one line each, for the plain picture. The box is 1000 by 1000. */
export function plainPath(i: number, n: number, main: boolean, fused: boolean) {
  const step = (a: number, b: number, x: number) => { const t = Math.min(1, Math.max(0, (x - a) / (b - a))); return t * t * (3 - 2 * t); };
  const y0 = laneY(i, n) - 0.5, end = fused || main ? 1 : 0.34, to: string[] = [];
  for (let x = 0; x <= end + 1e-6; x += 0.01) {
    const twist = fused && n > 1 ? 0.118 * step(0.49, 0.61, x) * (1 - 0.22 * step(0.7, 1, x)) * Math.sin((2 * Math.PI * i) / n + (x - 0.3) * 13) : 0;
    to.push(`${(x * 1000).toFixed(0)} ${((0.5 + (fused || main ? y0 * (1 - step(0.29, 0.5, x)) : y0) + twist) * 1000).toFixed(1)}`);
  }
  return `M${to.join("L")}`;
}
export const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255) as [number, number, number];
