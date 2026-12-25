import 'package:flutter/painting.dart';

import '../theme/tokens.g.dart';
import 'diff_model.dart';

class const ChangeLook({
  final Color? fill,
  final Color? strong,
  final String sign = '',
});

ChangeLook changeLook(WsPalette ws, DiffKind kind) => switch (kind) {
  .added => ChangeLook(
    fill: ws.diffAdd,
    strong: ws.diffAddStrong,
    sign: '+',
  ),
  .removed => ChangeLook(
    fill: ws.diffDel,
    strong: ws.diffDelStrong,
    sign: '−',
  ),
  .hunk || .context => const ChangeLook(),
};
