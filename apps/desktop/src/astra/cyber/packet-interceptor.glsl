// Packet Interceptor — fragment body, supplied with scene coordinates and uniform palette
float depth=.43/(r+.038);
float lane=floor(a*68.);
float rnd=hash(vec2(lane,0.));
float z=depth+h*14.;
float arc=fract(a*68.);
vec3 col=mix(A,B,rnd);
float head=fract(z*.5+rnd*9.);
c=col*(.42*line(arc,.035)+.19*line(fract(z),.028)+.16*exp(-r*4.)+2.3*exp(-head*12.)*line(arc-.5,.29)*step(.29,rnd))*smoothstep(.04,.28,r);
c+=B*.12*grid(vec2(a*18.,z*.5),.02)+A*exp(-r*24.)+B*mark(rot(t)*p,.108);
