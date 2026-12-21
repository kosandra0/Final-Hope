// Astra shader engine, from the owner's "Final Hope · shader theme engine" pack (engine/index.js).
// Kept as it came, with one addition: "Recon Scope", the Recon Radar scene drawn around the centre,
// for the dashboard's radar, and recoloured Elastic Motion and Network Intrusion (see below).
// Used by Astra.tsx.
// src/shaders/hacker-terminal.glsl?raw
var hacker_terminal_default = "float rain(vec2 p,float n){\n vec2 q=p*n*vec2(1.45,1.);float col=floor(q.x),h=hash(vec2(col,n));\n q.y+=phase*24.*(1.+floor(3.*h))+h*100.;float id=mod(floor(q.y),24.);\n vec2 g=fract(q);vec2 k=floor(g*vec2(6,6));float seed=hash(vec2(id,col));\n // Packed 5x5 terminal glyphs: binary digits, hex and operators.\n const int bits[12]=int[12](0x0e8c62e,0x0e210c4,0x1e8fa2f,0x0f8420f,0x1f097c2,0x0427c84,0x0222222,0x0882088,0x157d5f5,0x01f001f,0x0a52a0a,0x01f0084);\n int bit=int(k.x)+5*int(k.y);\n float glyph=float((bits[min(11,int(seed*12.))]>>min(bit,24))&1)*step(k.x,4.)*step(k.y,4.);\n float f=fract(q.y/24.);float beam=pow(1.-f,3.);\n return (glyph+.12*exp(-abs(g.x-.42)*5.))*beam*(.4+h)+glyph*step(id,.5);\n}\nvec3 scene(vec2 p){float b=rain(p,25.)+.32*rain(p+.3,46.);return vec3(.065,1,.37)*(b+.045)*(.89+.11*sin(gl_FragCoord.y*2.))+vec3(.42,.75,.43)*max(0.,b-1.2);}\n";

// src/shaders/technical-blueprint.glsl?raw
var technical_blueprint_default = "vec3 scene(vec2 p){vec2 q=p+vec2(.05*cos(t),.04*sin(t));float v=grid(q,32.,.0002)*.15+grid(q,8.,.0005)*.25;\n vec2 b=q-vec2(.14,.03);float r=length(b),a=atan(b.y,b.x);v+=line(r-.25,.001)+line(r-.267,.0005)+line(r-.17,.001)+line(r-.32,.0004)*step(.1,sin(a*90.+t));\n for(int i=0;i<6;i++){vec2 c=rot(float(i)*TAU/6.+t)*b;v+=line(length(c-vec2(.21,0))-.022,.0006)+line(c.x-.155,.0004)*step(abs(c.y),.09);}\n v+=line(b.x,.0004)+line(b.y,.0004)+line(abs(q.y)-.375,.0006)*step(.5,fract(q.x*51.));\n float d=abs(q.x-.59*sin(t));v+=.32*exp(-d*26.)+line(d,.001);\n vec2 tag=fract(q*4.)-.5;v+=step(.33,tag.x)*step(.39,tag.y)*step(.5,hash(floor(q*180.)))*.6;\n return vec3(.015,.085,.235)+vec3(.25,.71,1)*v;}\n";

// src/shaders/glitch-protocol.glsl?raw
var glitch_protocol_default = "vec3 scene(vec2 p){float gate=pow(max(0.,sin(t*3.)),14.);float stripe=hash(vec2(floor(p.y*90.),0));float shift=sin(6.*t+stripe*20.)*step(.68,stripe)*(.06+.33*gate);p.x+=shift;\n vec3 c=vec3(.04,.012,.085);for(int i=0;i<3;i++){vec2 q=p;q.x+=float(i-1)*(.009+gate*.04);q.x+=q.y*.55+.08*sin(t);float bars=step(.48,fract(q.x*7.))*step(abs(q.x),.43)*step(abs(q.y),.24);float tear=hash(floor(q*vec2(6,80)));float cut=smoothstep(.04,.26,abs(q.y));c[i]+=bars*(1.-cut)*(.4+.6*tear)+step(.92,tear)*(.25+gate*.5)+abs(shift);}\n return c*vec3(1.3,.32,1.)*(.8+.2*cos(p.y*900.))+vec3(0,.68,.52)*step(.76,c.b);}\n";

// src/shaders/elastic-motion.glsl?raw
var elastic_motion_default = "vec3 scene(vec2 p){float f=0.;vec2 grad=vec2(0);float mixF=0.;for(int i=0;i<8;i++){\n float k=float(i);vec2 d=p-vec2(.58*cos(k*2.5+t),.33*sin(k*4.+t*2.));float rad=.009+.006*sin(t*3.+k);float v=rad/(dot(d,d)+.003);f+=v;grad+=v*v*d/rad;mixF+=v*(.5+.5*sin(k*23.+t));}\n vec3 N=normalize(vec3(grad,.7*f*f));vec3 L=normalize(vec3(-.4,.72,.8));float spec=pow(max(0.,dot(N,L)),16.);vec3 c=mix(vec3(1.,.19,.39),vec3(1.,.75,.37),mixF/f);c*=.71+.39*dot(N,L);c+=spec*.7+vec3(.42,.09,.31)*pow(1.-N.z,2.);\n return mix(vec3(.16,.058,.245)+vec3(.41,.1,.32)*f,c,smoothstep(.74,.76,f));}\n";

// src/shaders/critical-error.glsl?raw
var critical_error_default = "vec3 scene(vec2 p){float pulse=.5+.5*cos(3.*t);p.x+=.006*sin(42.*t)*pow(pulse,22.)*sin(p.y*91.);p.y-=.025;float d=max(-p.y-.142,abs(p.x)*.866+p.y*.5-.142);float s=fract(d*6.-phase*2.);float v=.14*grid(p,18.,.0003)+line(d,.004)+.65*exp(-abs(d)*32.)+.42*exp(-s*22.)*smoothstep(.01,.08,d)*smoothstep(.01,.08,1.-s);\n v+=step(abs(abs(p.y)-.34),.028)*step(.5,fract((p.x-p.y)*19.-phase*3.))*.75+line(p.y-.38*sin(t),.0005);\n v+=step(abs(p.x),.016)*step(abs(p.y-.045),.073)+step(length(p+vec2(0,.079)),.019);\n return vec3(.073,.018,.022)+vec3(1.,.135,.035)*v*(.61+.39*pulse)+vec3(.23,.015,.01)*exp(-length(p)*3.);}\n";

// src/shaders/network-intrusion.glsl?raw
var network_intrusion_default = "vec2 node(vec2 id){return id+.5+.39*cos(vec2(hash(id),hash(id+8.))*TAU+t);}\nvec3 scene(vec2 p){vec2 q=p*5.;float v=0.;for(int i=-1;i<=1;i++)for(int j=-1;j<=1;j++){\n vec2 id=floor(q)+vec2(i,j),a=node(id);float r=length(q-a);float edge=1.-smoothstep(1.25,1.5,max(abs(q.x-id.x-.5),abs(q.y-id.y-.5)));v+=exp(-r*8.)+exp(-r*35.);\n for(int k=0;k<3;k++){vec2 b=node(id+vec2(k==1?0:1,k==0?0:1));vec2 ab=b-a;float u=clamp(dot(q-a,ab)/dot(ab,ab),0.,1.);float d=length(q-a-u*ab);float h=hash(id+float(k));float l=1.-smoothstep(.85,1.65,length(ab));float m=fract(phase*3.+h);v+=edge*l*(exp(-d*110.)*.6+exp(-length(q-a-m*ab)*34.)*2.*sin(m*3.14159));}}\n return vec3(.003,.035,.05)+vec3(.05,.95,.87)*(v+.06*grid(p,23.,.0004)+.16*exp(-abs(p.y-.47*sin(t))*28.))+vec3(.57,.76,1)*max(0.,v-.75);}\n";

// src/shaders/recon-radar.glsl?raw
var recon_radar_default = "vec3 scene(vec2 p){p.x-=.09;float r=length(p),a=atan(p.y,p.x);float u=fract(a/TAU+phase*2.);float v=.12*grid(p,16.,.0004)+.4*line(fract(r*10.+.5)-.5,.01)+.36*(line(p.x,.0005)+line(p.y,.0005));v+=step(r,.4)*pow(1.-u,6.)*smoothstep(0.,.004,u)*.68+line(r-.424,.007)*step(.5,cos(a*120.))+line(r-.412,.001);\n for(int i=0;i<12;i++){float k=float(i);vec2 q=p-rot(k*23.+.24*sin(t+k))*vec2(.11+.26*hash(vec2(k)),0);float d=length(q),f=fract(phase*4.+k*.34);v+=exp(-d*125.)*2.+line(d-f*.042,.0008)*(1.-f);}\n return vec3(.012,.043,.024)+v*vec3(.54,1,.19);}\n";

// src/shaders/quantum-flux.glsl?raw
var quantum_flux_default = "vec3 scene(vec2 p){\n vec2 z=vec2(cos(t),sin(t));float x=p.x;float y=p.y-.075-.15*x;\n float mist=noise(p*3.+z*.4)*.6+noise(p*7.-z*.45)*.3+noise(p*16.+z)*.1;\n vec3 c=vec3(.018,.012,.062)+vec3(.18,.055,.41)*mist*exp(-abs(y)*3.);\n c+=vec3(.47,.37,.95)*(stars(p+.018*z,34.)*2.+stars(p-.03*z,80.));\n for(int i=0;i<3;i++){\n float k=float(i);float a=x*4.5+t+k*1.63;\n float center=.115*sin(a)+.049*sin(x*7.-t*2.+k)+.042*cos(x*3.+t*2.)-.025*k;\n float width=.037+.12*(.5+.5*cos(a*2.-t+k));float d=y-center;\n float u=d/width;float warp=u*6.+.77*sin(5.*u+x*3.+t*2.)+.34*cos(9.*u-x*3.+t);\n float field=noise(vec2(x*2.+z.x,warp*3.+z.y));\n float detail=.15+.85*pow(field,3.)+.62*pow(.5+.5*sin(warp*14.+field*2.),8.);\n vec3 hue=mix(vec3(.105,.22,1.),vec3(.86,.078,.84),.5+.5*sin(x*3.+t+k*2.));\n float fade=exp(-abs(u)*1.33);float light=pow(.075/width,.57);\n c+=hue*(.23*exp(-abs(d)*9.)+detail*fade*1.52+exp(-abs(u)*36.)*.78)*light;\n c+=vec3(.72,.69,1.)*pow(fade,3.)*detail*light*.74;\n c+=mix(hue,vec3(1),.34)*stars(vec2(x+z.x*.064,d+z.y*.025),92.)*7.*exp(-abs(u)*.77);\n }\n return 1.-exp(-c*1.27);}\n";

// src/shaders/digital-portal.glsl?raw
var digital_portal_default = "vec3 scene(vec2 p){p-=vec2(.13,.08)+.04*vec2(cos(t),sin(t));float r=max(length(p),.001);float a=atan(p.y,p.x)+.32*sin(log(r)*1.5-t);float z=log(r*cos(mod(a+.392699,TAU/8.)-.392699));float u=fract(z*3.-phase*6.);float l=1.-abs(2.*u-1.);float rays=pow(.5+.5*cos(a*48.),38.);vec3 hue=mix(vec3(.04,.39,1),vec3(1,.035,.45),.5+.5*sin(a*3.+t+z));float v=.1+exp(-l*5.)*.44+exp(-l*46.)*2.+rays*(.4+.4*sin(z*7.-t*3.));return vec3(.018,.005,.074)+hue*v*smoothstep(.014,.14,r)+.55*exp(-r*27.);}\n";

// src/shaders/industrial-telemetry.glsl?raw
var industrial_telemetry_default = "vec3 scene(vec2 p){float v=grid(p,30.,.0003)*.1+grid(p,6.,.0006)*.18;float x=p.x*14.-t*2.;float f=.102*sin(x)+.053*cos(2.*x+t)+.026*sin(x*6.);float d=abs(p.y-f-.095);v+=line(d,.001)+.6*exp(-d*42.)+.42*line(p.y-.09*cos(x*1.5)-.1,.0006);\n float h=.06+.065*sin(floor(p.x*47.)*.42+t)+.048*sin(floor(p.x*47.)+3.*t);v+=step(.15,fract(p.x*47.))*step(abs(p.y+.32),.06)*step(p.y+.375,h)*.84*step(.22,fract(p.y*160.));\n v+=line(p.y-.36,.009)*step(.68,fract(p.x*69.))+.54*exp(-abs(p.x-.57*sin(t))*48.);return vec3(.047,.04,.028)+vec3(1,.58,.08)*v;}\n";

// FINAL-HOPE additions, made from the pack's scenes by small text changes:
// Recon Radar centred and without made-up blips, so the dashboard shows only the real people;
// Elastic Motion in aqua for the Aqua look; Network Intrusion in green for the Signal look.
var recon_scope_default = recon_radar_default.replace("p.x-=.09;", "").replace(
  "for(int i=0;i<12;i++){float k=float(i);vec2 q=p-rot(k*23.+.24*sin(t+k))*vec2(.11+.26*hash(vec2(k)),0);float d=length(q),f=fract(phase*4.+k*.34);v+=exp(-d*125.)*2.+line(d-f*.042,.0008)*(1.-f);}",
  ""
);
var aqua_drift_default = elastic_motion_default.replace("vec3(1.,.19,.39)", "vec3(.12,.82,1.)").replace("vec3(1.,.75,.37)", "vec3(.3,1.,.72)").replace("vec3(.16,.058,.245)", "vec3(.015,.075,.1)").replace("vec3(.41,.1,.32)", "vec3(.04,.28,.33)").replace("vec3(.42,.09,.31)", "vec3(.08,.38,.45)");
var signal_net_default = network_intrusion_default.replace("vec3(.003,.035,.05)", "vec3(.006,.03,.018)").replace("vec3(.05,.95,.87)", "vec3(.24,.86,.52)").replace("vec3(.57,.76,1)", "vec3(.62,1,.78)");

// src/themes/index.js
var configs = [
  [
    "Hacker Terminal",
    hacker_terminal_default,
    "Cascading glyphs and phosphor trails in a live digital terminal.",
    "#57f99b",
    "#05110b",
    "Plex",
    12,
    3,
    "blink"
  ],
  [
    "Technical Blueprint",
    technical_blueprint_default,
    "Precision grids, rotating schematics and coordinate scans.",
    "#64c5ff",
    "#071428",
    "Rajdhani",
    24,
    4,
    "slide"
  ],
  [
    "Glitch Protocol",
    glitch_protocol_default,
    "Fractured signals with chromatic shifts and digital interference.",
    "#ff78d6",
    "#160b1b",
    "Orbitron",
    10,
    2,
    "glitch"
  ],
  [
    "Elastic Motion",
    elastic_motion_default,
    "Soft liquid forms that stretch, merge and spring back into shape.",
    "#ffab99",
    "#201123",
    "Nunito",
    16,
    24,
    "bounce"
  ],
  [
    "Critical Error",
    critical_error_default,
    "Flashing diagnostics and warning pulses in a red alert system.",
    "#ff7865",
    "#190c0d",
    "Rajdhani",
    9,
    3,
    "alert"
  ],
  [
    "Network Intrusion",
    network_intrusion_default,
    "An evolving network of connected nodes and flowing data packets.",
    "#45ead8",
    "#041519",
    "Space",
    18,
    8,
    "glow"
  ],
  [
    "Recon Radar",
    recon_radar_default,
    "A rotating radar sweep traces active targets in real time.",
    "#b6ef6a",
    "#0d160c",
    "Plex",
    14,
    18,
    "pulse"
  ],
  [
    "Quantum Flux",
    quantum_flux_default,
    "Flowing energy waves and particles in a shifting quantum field.",
    "#b39aff",
    "#0e0e15",
    "Manrope",
    22,
    12,
    "float"
  ],
  [
    "Digital Portal",
    digital_portal_default,
    "A dimensional tunnel of twisting geometry and neon light trails.",
    "#84a2ff",
    "#0c0c21",
    "Orbitron",
    15,
    9,
    "zoom"
  ],
  [
    "Recon Scope",
    recon_scope_default,
    "The Recon Radar sweep, centred, for a radar panel.",
    "#b6ef6a",
    "#0d160c",
    "Plex",
    14,
    18,
    "pulse"
  ],
  [
    "Aqua Drift",
    aqua_drift_default,
    "Elastic Motion in aqua, for a look under water.",
    "#3ef0b0",
    "#061016",
    "Nunito",
    16,
    24,
    "bounce"
  ],
  [
    "Signal Net",
    signal_net_default,
    "Network Intrusion in green, for the Signal look.",
    "#3ddc84",
    "#080d12",
    "Space",
    18,
    8,
    "glow"
  ],
  [
    "Industrial Telemetry",
    industrial_telemetry_default,
    "Live waveforms and machine telemetry on a precision grid.",
    "#ffbd56",
    "#16130d",
    "Space",
    12,
    5,
    "slide"
  ]
];
var themes = configs.map(
  ([name, shader, description, accent, base, font, duration, radius, motion], i) => ({
    id: name.toLowerCase().replaceAll(" ", "-"),
    name,
    description,
    shader,
    accent,
    base,
    font,
    duration,
    radius,
    motion,
    number: String(i + 1).padStart(2, "0")
  })
);
var registry = Object.fromEntries(
  themes.map((theme) => [theme.id, theme])
);

// src/shaders/vertex.glsl?raw
var vertex_default = "#version 300 es\nvoid main(){gl_Position=vec4(vec2((gl_VertexID<<1)&2,gl_VertexID&2)*2.-1.,0,1);}\n";

// src/shaders/common.glsl?raw
var common_default = "#version 300 es\nprecision highp float;\nuniform vec2 resolution;\nuniform float phase,intensity;\nout vec4 color;\nconst float TAU=6.283185307;\n#define t (phase*TAU)\nfloat hash(vec2 p){vec3 v=fract(p.xyx*vec3(.1031,.103,.0973));v+=dot(v,v.yzx+33.33);return fract((v.x+v.y)*v.z);}\nfloat noise(vec2 p){vec2 i=floor(p),f=fract(p);f=f*f*(3.-2.*f);return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+1.),f.x),f.y);}\nmat2 rot(float a){return mat2(cos(a),sin(a),-sin(a),cos(a));}\nfloat line(float d,float w){return 1.-smoothstep(w,w+1.1/resolution.y,abs(d));}\nfloat grid(vec2 p,float n,float w){vec2 g=abs(fract(p*n+.5)-.5)/n;return line(min(g.x,g.y),w);}\nfloat stars(vec2 p,float n){vec2 q=p*n;vec2 id=floor(q);float h=hash(id);float d=length(fract(q)-.2-.6*vec2(h,hash(id+14.)));return (.4+.6*h)*smoothstep(.78,1.,hash(id+74.))*(exp(-d*34.)+exp(-d*9.)*.13)*(.72+.28*sin(t*3.+h*90.));}\nvec3 scene(vec2 p);\nvoid main(){vec2 p=(gl_FragCoord.xy-.5*resolution)/resolution.y;vec3 c=scene(p);color=vec4(max(vec3(0),c)*intensity+.012*hash(gl_FragCoord.xy),1);}\n";

// src/runtime/index.js
function createEngine(root, canvas, { initial, storageKey = "final-hope", maxPixels = 21e5, fps = 60 } = {}) {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let saved = {};
  try {
    if (storageKey) saved = JSON.parse(localStorage.getItem(storageKey)) || {};
  } catch {
  }
  let theme, program, uniforms, raf, last = 0, phase = 0, visible = true, disposed = false, lost = false;
  const clamp = (n, a, b) => Math.min(b, Math.max(a, Number(n) || 0));
  let speed = clamp(saved.speed ?? 1, 0.25, 2), intensity = clamp(saved.intensity ?? 1, 0, 1.25), playing = !reduced.matches;
  const gl = canvas.getContext("webgl2", {
    alpha: false,
    antialias: false,
    depth: false,
    stencil: false,
    powerPreference: "low-power"
  });
  function save() {
    try {
      if (storageKey)
        localStorage.setItem(
          storageKey,
          JSON.stringify({ theme: theme.id, speed, intensity })
        );
    } catch {
    }
  }
  function compile() {
    if (!gl || lost) return;
    if (program) {
      gl.useProgram(null);
      gl.deleteProgram(program);
      program = null;
    }
    const next = gl.createProgram();
    try {
      for (const [kind, source] of [
        [gl.VERTEX_SHADER, vertex_default],
        [gl.FRAGMENT_SHADER, common_default + "\n" + theme.shader]
      ]) {
        const sh = gl.createShader(kind);
        gl.shaderSource(sh, source);
        gl.compileShader(sh);
        gl.attachShader(next, sh);
        gl.deleteShader(sh);
      }
      gl.linkProgram(next);
      if (!gl.getProgramParameter(next, gl.LINK_STATUS))
        throw Error(
          gl.getAttachedShaders(next).map((s) => gl.getShaderInfoLog(s)).join(" ") + gl.getProgramInfoLog(next)
        );
      gl.useProgram(next);
      program = next;
      uniforms = ["resolution", "phase", "intensity"].map(
        (n) => gl.getUniformLocation(next, n)
      );
    } catch (e) {
      gl.deleteProgram(next);
      console.error(theme.id, e);
    }
  }
  function draw() {
    if (!program || lost || disposed) return;
    gl.uniform2f(uniforms[0], canvas.width, canvas.height);
    gl.uniform1f(uniforms[1], phase);
    gl.uniform1f(uniforms[2], intensity);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
  function resize() {
    const w = canvas.clientWidth, h = canvas.clientHeight, r = Math.min(
      devicePixelRatio || 1,
      2,
      Math.sqrt(maxPixels / Math.max(w * h, 1))
    );
    const width = Math.max(1, Math.round(w * r)), height = Math.max(1, Math.round(h * r));
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    gl?.viewport(0, 0, canvas.width, canvas.height);
    draw();
  }
  function frame(now) {
    raf = requestAnimationFrame(frame);
    if (!last) last = now;
    const dt = now - last;
    if (dt < 1e3 / fps - 0.7) return;
    last = now;
    phase = (phase + Math.min(dt, 100) * speed / (theme.duration * 1e3)) % 1;
    draw();
  }
  function schedule() {
    cancelAnimationFrame(raf);
    last = 0;
    if (program && !lost && !disposed && playing && visible && !document.hidden && intensity)
      raf = requestAnimationFrame(frame);
  }
  function report() {
    root.dataset.renderer = program && !lost ? "webgl2" : "fallback";
    canvas.style.visibility = program && !lost ? "visible" : "hidden";
    root.dataset.playing = String(playing);
    root.style.setProperty("--fh-speed", speed);
    root.style.setProperty("--fh-intensity", intensity);
    root.dispatchEvent(
      new CustomEvent("fh-change", {
        detail: {
          theme,
          speed,
          intensity,
          playing,
          renderer: root.dataset.renderer
        }
      })
    );
  }
  function setTheme(id) {
    if (!Object.hasOwn(registry, id) || disposed)
      throw Error("Invalid theme or disposed engine");
    if (theme?.id === id && program) return;
    theme = registry[id];
    phase = 0;
    root.classList.add("fh");
    root.dataset.theme = id;
    root.dataset.motion = theme.motion;
    for (const [key, value] of Object.entries({
      accent: theme.accent,
      base: theme.base,
      font: `${theme.font}, sans-serif`,
      radius: theme.radius + "px"
    }))
      root.style.setProperty("--fh-" + key, value);
    compile();
    resize();
    schedule();
    report();
    save();
  }
  function configure(options = {}) {
    if (disposed) return;
    if (options.speed != null) speed = clamp(options.speed, 0.25, 2);
    if (options.intensity != null)
      intensity = clamp(options.intensity, 0, 1.25);
    if (options.playing != null) playing = !!options.playing;
    save();
    draw();
    schedule();
    report();
  }
  const ro = new ResizeObserver(resize), io = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    schedule();
  });
  ro.observe(canvas);
  io.observe(canvas);
  const events = new AbortController(), listen = (el, type, fn) => el.addEventListener(type, fn, { signal: events.signal });
  listen(document, "visibilitychange", schedule);
  listen(reduced, "change", () => configure({ playing: !reduced.matches }));
  listen(window, "resize", resize);
  listen(canvas, "webglcontextlost", (e) => {
    e.preventDefault();
    lost = true;
    program = null;
    schedule();
    report();
  });
  listen(canvas, "webglcontextrestored", () => {
    lost = false;
    compile();
    resize();
    schedule();
    report();
  });
  setTheme(
    initial || (Object.hasOwn(registry, saved.theme) ? saved.theme : "quantum-flux")
  );
  return {
    setTheme,
    configure,
    seek(value) {
      phase = (value % 1 + 1) % 1;
      draw();
    },
    get theme() {
      return theme;
    },
    destroy() {
      disposed = true;
      schedule();
      events.abort();
      ro.disconnect();
      io.disconnect();
      if (program) {
        gl.useProgram(null);
        gl.deleteProgram(program);
      }
      root.classList.remove("fh");
      for (const k of ["theme", "motion", "playing", "renderer"])
        delete root.dataset[k];
      for (const k of [
        "accent",
        "base",
        "font",
        "radius",
        "speed",
        "intensity"
      ])
        root.style.removeProperty("--fh-" + k);
      canvas.style.removeProperty("visibility");
    }
  };
}
export {
  createEngine,
  registry,
  themes
};
