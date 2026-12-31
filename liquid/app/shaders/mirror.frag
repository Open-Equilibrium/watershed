#include <flutter/runtime_effect.glsl>

precision highp float;

uniform vec2 uSize;
uniform vec4 uRect;
uniform vec4 uTurn;
uniform vec2 uMove;
uniform vec2 uReachAndFlip;
uniform sampler2D uBehind;

out vec4 fragColor;

void main() {
  vec2 at = FlutterFragCoord().xy;
  vec2 from = at - uMove;
  vec2 own = vec2(uTurn.w * from.x - uTurn.z * from.y, uTurn.x * from.y - uTurn.y * from.x)
      / (uTurn.x * uTurn.w - uTurn.y * uTurn.z);
  vec2 past = max(uRect.xy - own, own - uRect.zw);
  if (max(past.x, past.y) > uReachAndFlip.x) {
    fragColor = vec4(0.0);
    return;
  }
  vec2 size = uRect.zw - uRect.xy;
  vec2 place = uRect.xy + size - abs(mod(own - uRect.xy, 2.0 * size) - size);
  vec2 sampled = uMove + place.x * uTurn.xy + place.y * uTurn.zw;
  vec2 uv = sampled / uSize;
#ifdef IMPELLER_TARGET_OPENGLES
  if (uReachAndFlip.y > 0.0) uv.y = 1.0 - uv.y;
#endif
  fragColor = texture(uBehind, uv);
}
