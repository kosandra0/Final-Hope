// Cryptographic Vault — fragment body, supplied with scene coordinates and uniform palette
c=A*(.12*grid(rot(.7854)*p*12.,.022)+.1*glyph(p*28.));
for(int i=1; i<=7; i++){
  float f=float(i);
  float radius=.063*f;
  float b=a+h*(mod(f,2.)*2.-1.);
  float j=fract(b*(12.*f));
  float d=r-radius;
  vec3 col=mix(A,B,step(6.,f));
  c+=col*(.8*line(d,.003)+.23*halo(d,.01)+line(d-.012,.011)*step(.87,j)+.5*line(d+.022,.007)*step(.56,fract(b*8.))+ .7*glyph(vec2(fract(b)*8.*f,d*32.))*step(0.,d)*step(d,.032));
}
c+=A*(ring(p,.48,.004)+line(r-.29-.13*sin(6.*a*TAU+t*2.),.003)+exp(-r*23.)*(2.+loop.y));
