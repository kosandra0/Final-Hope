// Firewall Defense — fragment body, supplied with scene coordinates and uniform palette
vec2 q=p;
q.y+=.03;
float d=max(abs(x)-.295,max(q.y+.29*abs(x)-.36,-q.y+.72*pow(abs(x)*3.,2.)*.24-.337));
float v=fract(h*6.);
c=B*(.2*grid(p*12.,.03)+.5*exp(-abs(d)*12.));
vec2 g=p*18.;
vec2 size=vec2(1.,1.732);
vec2 m=mod(g,size)-size*.5,n=mod(g+size*.5,size)-size*.5;
vec2 hex=abs(dot(m,m)<dot(n,n)?m:n);
float edge=max(hex.x,dot(hex,vec2(.5,.866)));
c+=A*(line(edge-.48,.051)*.48+.19*noise(floor(g*2.)+loop))*step(d,.0);
c+=A*(line(d,.009)+.7*line(d+.035,.005)+.42*line(d-.22*v,.005)*(1.-v)+.8*halo(d,.014));
float lane=floor(y*20.);
float k=fract(abs(x)+h*9.+hash(vec2(lane)));
c+=B*line(fract(y*20.)-.5,.09)*exp(-k*15.)*step(0.,d)*2.;
c+=A*ring(p,.41,.002)+A*pulse(p-vec2(.295,.17*sin(t*3.)),v);
