import 'package:flutter/foundation.dart';

import '../diff/turn_scope.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';

class DiffState {
  final comments = ValueNotifier<List<BridgeReviewComment>>(const []);

  final scope = ValueNotifier<DiffScope>(const LatestTurn());
  final shown = ValueNotifier<Compared?>(null);
  final shownScope = ValueNotifier<DiffScope>(const LatestTurn());
  final changed = ValueNotifier<List<BridgeFileChange>?>(null);
  final changesProblem = ValueNotifier<({String title, String text})?>(null);
  final hideWhitespace = ValueNotifier(false);

  final baseRef = ValueNotifier<String?>(null);

  int requests = 0;
}
