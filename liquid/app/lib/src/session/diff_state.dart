import 'package:flutter/foundation.dart';

import '../diff/turn_scope.dart';
import '../rust/api/events.dart';
import '../rust/api/session.dart';

class DiffState {
  /// The diff comments the composer sends with its next message (ADR-0350).
  final comments = ValueNotifier<List<BridgeReviewComment>>(const []);

  final scope = ValueNotifier<DiffScope>(const LatestTurn());
  final shown = ValueNotifier<Compared?>(null);
  final shownScope = ValueNotifier<DiffScope>(const LatestTurn());
  final changed = ValueNotifier<List<BridgeFileChange>?>(null);
  final changesProblem = ValueNotifier<({String title, String text})?>(null);
  final hideWhitespace = ValueNotifier(false);

  /// The base the Branch scope compares against; null is T3's automatic base.
  final baseRef = ValueNotifier<String?>(null);

  int requests = 0;
}
