import 'package:flutter/material.dart';

import '../theme/tokens.g.dart';

extension ReviewStyles on WsPalette {
  TextStyle get reviewMeta =>
      TextStyle(fontSize: WsMetrics.fsSmall, color: textMuted);
  TextStyle get reviewHint =>
      TextStyle(fontSize: WsMetrics.fsSmall, color: textFaint);
  TextStyle get reviewText =>
      TextStyle(fontSize: WsMetrics.fsCompact, color: text);
  TextStyle get reviewTitle => TextStyle(
    fontSize: WsMetrics.fsCompact,
    fontWeight: WsMetrics.fwMedium,
    color: text,
  );

  BoxDecoration get reviewSurface => BoxDecoration(
    color: surface,
    border: Border.all(color: border),
    borderRadius: BorderRadius.circular(WsMetrics.radius),
  );
}
