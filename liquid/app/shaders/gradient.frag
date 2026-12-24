#include <flutter/runtime_effect.glsl>

precision highp float;

const int kStops = 128;

uniform vec4 uTurn;
uniform vec2 uMove;
uniform float uKind;
uniform vec2 uSpan;
uniform float uCount;
uniform vec4 uColours[kStops];
uniform vec4 uPlaces[kStops / 4];

out vec4 fragColor;

float along(vec2 p) {
  if (uKind < 0.5) return p.x;
  if (uKind < 1.5) return length(p);
  return fract(atan(p.y, p.x) * 0.15915494 + 1.0);
}

void main() {
  vec2 p = FlutterFragCoord().xy;
  float t = along(vec2(dot(uTurn.xz, p), dot(uTurn.yw, p)) + uMove);
  float span = uSpan.y - uSpan.x;
  if (span > 0.0) t = uSpan.x + fract((t - uSpan.x) / span) * span;
  vec4 before = uColours[0];
  vec4 colour = before;
  float from = uPlaces[0].x;
  for (int index = 1; index < kStops; index++) {
    if (float(index) >= uCount) break;
    vec4 row = uPlaces[index / 4];
    int slot = index - index / 4 * 4;
    float to = slot == 0 ? row.x : slot == 1 ? row.y : slot == 2 ? row.z : row.w;
    vec4 next = uColours[index];
    if (t < to) {
      colour = mix(before, next, clamp((t - from) / (to - from), 0.0, 1.0));
      break;
    }
    colour = next;
    before = next;
    from = to;
  }
  fragColor = colour;
}
