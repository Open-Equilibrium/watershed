#include <flutter/runtime_effect.glsl>

precision highp float;

uniform vec4 uRect;
uniform vec4 uAcross;
uniform vec4 uDown;
uniform vec4 uColour;
uniform float uSigma;
uniform float uWindow;
uniform vec4 uAround;

out vec4 fragColor;

const int kRows = 16;

vec2 passed(vec2 at) {
  if (uWindow <= 0.0) {
    vec2 x = at * 0.70710678 / uSigma;
    vec2 a = abs(x);
    vec2 t = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
    t *= t;
    return 0.5 + 0.5 * sign(x) * (1.0 - 1.0 / (t * t));
  }
  vec2 a = min(abs(at) / uWindow, 1.5);
  vec2 far = 0.5625 - ((a / 6.0 - 0.75) * a + 1.125) * a;
  vec2 near = 0.5 - (0.75 - a * a / 3.0) * a;
  vec2 rest = mix(near, far, step(0.5, a));
  return mix(rest, 1.0 - rest, step(0.0, at));
}

float spread(float from, float to) {
  vec2 share = passed(vec2(from, to));
  return share.y - share.x;
}

float bend(float y, float top, float bottom, vec2 across, vec2 down) {
  vec2 past = vec2(top + down.x - y, y - bottom + down.y);
  vec2 share = clamp(past / max(down, vec2(1e-4)), 0.0, 1.0);
  vec2 inward = across * (1.0 - sqrt(1.0 - share * share));
  return max(inward.x, inward.y);
}

float covered(vec2 p) {
  float reach = uWindow > 0.0 ? 1.5 * uWindow : 3.2 * uSigma;
  float from = max(uRect.y, p.y - reach);
  float to = min(uRect.w, p.y + reach);
  if (to <= from) return 0.0;
  float highest = uRect.y + max(uDown.x, uDown.y);
  float lowest = uRect.w - max(uDown.z, uDown.w);
  if (from >= highest && to <= lowest || highest <= uRect.y && lowest >= uRect.w) {
    return spread(uRect.x - p.x, uRect.z - p.x) * spread(uRect.y - p.y, uRect.w - p.y);
  }
  float height = (to - from) / float(kRows);
  float sum = 0.0;
  for (int row = 0; row < kRows; row++) {
    float y = from + (float(row) + 0.5) * height;
    float left = uRect.x + bend(y, uRect.y, uRect.w, uAcross.xw, uDown.xw);
    float right = uRect.z - bend(y, uRect.y, uRect.w, uAcross.yz, uDown.yz);
    float share = spread(y - 0.5 * height - p.y, y + 0.5 * height - p.y);
    sum += share * max(spread(left - p.x, right - p.x), 0.0);
  }
  return sum;
}

void main() {
  vec2 p = FlutterFragCoord().xy;
  float share = covered(p);
  if (uAround.z > uAround.x) {
    share = spread(uAround.x - p.x, uAround.z - p.x) * spread(uAround.y - p.y, uAround.w - p.y) - share;
  }
  float alpha = uColour.a * clamp(share, 0.0, 1.0);
  fragColor = vec4(uColour.rgb * alpha, alpha);
}
