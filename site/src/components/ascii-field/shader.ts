// The "ASCII with nudges" hero shader from nudge-logo.pen (node AYwpE,
// shaders/hero-ascii.glsl). Two changes from the pen file: the calm zone is in
// pixels, measured from the hero copy, and the pointer bends and lights the field.

export const VERTEX = `
attribute vec2 a_pos;
void main() { gl_Position = vec4(a_pos, 0.0, 1.0); }
`;

export const FRAGMENT = `
precision highp float;
uniform vec2 u_resolution;
uniform float u_time;
uniform vec3 u_ground;
uniform vec3 u_ink;
uniform float u_inkAlpha;
uniform vec2 u_calmCenter;
uniform vec2 u_calmSize;
uniform float u_speed;
uniform float u_cell;
uniform vec3 u_accent;
uniform float u_accentAmount;
uniform float u_scale;
uniform vec2 u_mouse;
uniform float u_mouseStrength;
uniform float u_mouseRadius;

float hash(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float noise(vec2 p){ vec2 i = floor(p), f = fract(p); vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y); }
float fbm(vec2 p){ float v = 0.0, a = 0.5; for (int i = 0; i < 5; i++) { v += a * noise(p); p *= 2.03; a *= 0.5; } return v; }

float glyph(float n, vec2 p){
  p = floor(p * vec2(4.0, -4.0) + 2.5);
  if (clamp(p.x, 0.0, 4.0) == p.x && clamp(p.y, 0.0, 4.0) == p.y) {
    float k = p.x + 5.0 * p.y;
    if (mod(floor(n / exp2(k)), 2.0) > 0.5) return 1.0;
  }
  return 0.0;
}

void main(){
  vec2 cell = floor(gl_FragCoord.xy / u_cell);
  vec2 local = fract(gl_FragCoord.xy / u_cell) * 2.0 - 1.0;
  vec2 px = (cell + 0.5) * u_cell;
  vec2 cuv = px / u_resolution;
  float aspect = u_resolution.x / u_resolution.y;
  float t = u_time * u_speed;

  // The pointer pushes the field outward and lights it up like a torch.
  vec2 away = px - u_mouse;
  float d = length(away);
  float pull = u_mouseStrength * exp(-(d * d) / (u_mouseRadius * u_mouseRadius));
  vec2 push = d > 0.0 ? away / d : vec2(0.0);

  float g = fbm(vec2(cuv.x * aspect, cuv.y) * u_scale + vec2(t, -t * 0.7) - push * pull * 0.25);
  g = (g - 0.25) * 1.6 + (1.0 - cuv.y) * 0.25;
  // Under the pointer the calm zone gives way, at half strength behind the copy.
  float calm = smoothstep(0.75, 1.35, length((px - u_calmCenter) / u_calmSize));
  g = mix(g * calm, g + 0.15, pull * mix(0.5, 1.0, calm));
  g = clamp(g, 0.0, 1.0);

  float n = 0.0;
  if (g > 0.12) n = 65536.0;
  if (g > 0.22) n = 65600.0;
  if (g > 0.32) n = 332772.0;
  if (g > 0.44) n = 15255086.0;
  if (g > 0.56) n = 23385164.0;
  if (g > 0.68) n = 15252014.0;
  if (g > 0.80) n = 11512810.0;
  float on = n > 0.0 ? glyph(n, local) : 0.0;

  // A few glyphs flash blue like reminders firing, more often near the pointer.
  float blink = hash(cell + floor(u_time * 0.4));
  bool accent = g > 0.3 && blink < u_accentAmount + pull * 0.2;
  vec3 col = accent ? mix(u_ground, u_accent, on) : mix(u_ground, u_ink, on * u_inkAlpha * (0.45 + g));
  gl_FragColor = vec4(col, 1.0);
}
`;
