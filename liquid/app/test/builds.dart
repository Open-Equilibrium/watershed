import 'package:flutter/widgets.dart';

Future<int> buildsOf(Future<void> Function() act) async {
  var builds = 0;
  debugOnRebuildDirtyWidget = (_, _) => builds++;
  try {
    await act();
  } finally {
    debugOnRebuildDirtyWidget = null;
  }
  return builds;
}
