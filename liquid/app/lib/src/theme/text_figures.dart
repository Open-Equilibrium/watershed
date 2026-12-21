import 'package:flutter/widgets.dart';

import 'tokens.g.dart';

extension TextFigures on TextStyle {
  TextStyle get tabular =>
      copyWith(fontFeatures: const [FontFeature.tabularFigures()]);

  TextStyle get mono => copyWith(
    fontFamily: WsMetrics.fontMono.first,
    fontFamilyFallback: WsMetrics.fontMono,
  );
}
