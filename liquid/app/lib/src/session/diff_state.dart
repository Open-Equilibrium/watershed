import 'package:flutter/foundation.dart';

import 'backend.dart';
import 'turn_scope.dart';
import '../rust/api/details.dart';
import '../rust/api/events.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';

class DiffState {
  DiffState({required this.comments, required this.hideWhitespace});

  final ValueNotifier<List<BridgeReviewComment>> comments;

  final scope = ValueNotifier<DiffScope>(const LatestTurn());
  final shown = ValueNotifier<Compared?>(null);
  final shownScope = ValueNotifier<DiffScope>(const LatestTurn());
  final changed = ValueNotifier<List<BridgeFileChange>?>(null);
  final changesProblem = ValueNotifier<({String title, String text})?>(null);
  final ValueNotifier<bool> hideWhitespace;

  final baseRef = ValueNotifier<String?>(null);
  final repository = ValueNotifier<BridgeRepository?>(null);
  final reading = ValueNotifier(false);
  final commits = ValueNotifier<BridgeBranchCommits?>(null);
  final commitsAt = ValueNotifier<String?>(null);
  final commitsProblem = ValueNotifier<String?>(null);

  GitBackend? shownGit;
  BridgeRepository? shownRepository;
  int requests = 0;
}
