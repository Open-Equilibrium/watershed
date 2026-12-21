#include <flutter/runtime_effect.glsl>

precision highp float;

uniform vec4 uRect;
uniform vec4 uAcross;
uniform vec4 uDown;
uniform vec4 uColour;
uniform float uSigma;
uniform float uInset;

out vec4 fragColor;

const int kRows = 16;

float spread(float from, float to) {
  vec2 x = vec2(from, to) * 0.70710678 / uSigma;
  vec2 a = abs(x);
  vec2 t = 1.0 + (0.278393 + (0.230389 + (0.000972 + 0.078108 * a) * a) * a) * a;
  t *= t;
  vec2 share = sign(x) * (1.0 - 1.0 / (t * t));
  return 0.5 * (share.y - share.x);
}

float bend(float y, float top, float bottom, vec2 across, vec2 down) {
  vec2 past = vec2(top + down.x - y, y - bottom + down.y);
  vec2 share = clamp(past / max(down, vec2(1e-4)), 0.0, 1.0);
  vec2 inward = across * (1.0 - sqrt(1.0 - share * share));
  return max(inward.x, inward.y);
}

float covered(vec2 p) {
  float from = max(uRect.y, p.y - 3.2 * uSigma);
  float to = min(uRect.w, p.y + 3.2 * uSigma);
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
    float away = (y - p.y) / uSigma;
    sum += exp(-0.5 * away * away) * max(spread(left - p.x, right - p.x), 0.0);
  }
  return sum * height / (uSigma * 2.5066283);
}

void main() {
  float share = clamp(covered(FlutterFragCoord().xy), 0.0, 1.0);
  float alpha = uColour.a * mix(share, 1.0 - share, uInset);
  fragColor = vec4(uColour.rgb * alpha, alpha);
}
