import 'package:flutter/widgets.dart';

Future<int> buildsOf(Future<void> Function() act, {Type? within}) async {
  var builds = 0;
  debugOnRebuildDirtyWidget = (element, _) {
    var counts = within == null;
    if (!counts) {
      element.visitAncestorElements((above) {
        counts = above.widget.runtimeType == within;
        return !counts;
      });
    }
    if (counts) builds++;
  };
  try {
    await act();
  } finally {
    debugOnRebuildDirtyWidget = null;
  }
  return builds;
}
