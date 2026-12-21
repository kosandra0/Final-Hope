// Three scenes from the owner's "advanced cybernetic GLSL themes" (2026-12-21), adapted to the
// Astra engine: its common code already gives `t`, `hash`, `noise`, `rot`, `line` and `grid`, so the
// owner's own `line` and `grid` (same names, other meaning) are renamed here, and the palette that
// was a uniform there is a constant per look.
import vault from "./cyber/cryptographic-vault.glsl?raw";
import firewall from "./cyber/firewall-defense.glsl?raw";
import intercept from "./cyber/packet-interceptor.glsl?raw";

const helpers = `
float cl(float x,float w){return 1.-smoothstep(w*.25,w,abs(x));}
float cgrid(vec2 p,float w){vec2 v=abs(fract(p+.5)-.5);return cl(min(v.x,v.y),w);}
float halo(float x,float w){return w/(abs(x)+w);}
float ring(vec2 p,float r,float w){return cl(length(p)-r,w);}
float angle(vec2 p){return atan(p.y,p.x+.000001)/TAU+.5;}
float mark(vec2 p,float r){p=abs(p);return cl(max(p.x,p.y)-r,.003)*step(.55*r,min(p.x,p.y));}
float glyph(vec2 p){
 const int digits[16]=int[16](31599,11415,29671,29647,23497,31183,31215,29257,31727,31695,31725,27566,31015,27502,31207,31204);
 vec2 q=fract(p)*vec2(4,6);
 if(q.x>=3.||q.y>=5.)return 0.;
 int digit=int(hash(floor(p))*16.);
 int bit=3*int(q.y)+(2-int(q.x));
 return float((digits[digit]>>bit)&1);
}
float pulse(vec2 p,float phase){float d=length(p),r=fract(phase);return 1.4*cl(d,.013)+.8*cl(d-.026,.0028)+.65*cl(d-.12*r,.003)*(1.-r)+.9*exp(-d*29.);}
`;

const rgb = (hex: string) => {
  const n = parseInt(hex.slice(1), 16);
  return `vec3(${(((n >> 16) & 255) / 255).toFixed(3)},${(((n >> 8) & 255) / 255).toFixed(3)},${((n & 255) / 255).toFixed(3)})`;
};

/** The engine's `scene()` around one of the owner's scene bodies. */
export function adapt(body: string, a: string, b: string) {
  const own = body.replace(/\bline\(/g, "cl(").replace(/\bgrid\(/g, "cgrid(");
  return `const vec3 A=${rgb(a)},B=${rgb(b)};
${helpers}
vec3 scene(vec2 p){float x=p.x,y=p.y,r=length(p),a=angle(p),h=t/TAU;vec3 c=vec3(0);vec2 loop=vec2(cos(t),sin(t));
${own}
return c*.8;}`;
}

/** Entries for the engine's registry, in the same shape as its own scenes. */
export const CYBER_SCENES = [
  { id: "cryptographic-vault", name: "Cryptographic Vault", shader: adapt(vault, "#b695ff", "#ffcc83"), accent: "#b695ff", base: "#0d0a16" },
  { id: "packet-interceptor", name: "Packet Interceptor", shader: adapt(intercept, "#b081ff", "#29dfff"), accent: "#29dfff", base: "#070a16" },
  { id: "firewall-defense", name: "Firewall Defense", shader: adapt(firewall, "#32efcc", "#238dff"), accent: "#32efcc", base: "#061214" },
].map((scene) => ({ ...scene, description: `${scene.name}, from the owner's cybernetic themes.`, font: "Space", duration: 16, radius: 12, motion: "glow" }));
