import 'package:flutter/foundation.dart';

import 'backend.dart';
import 'reads.dart';
import 'turn_scope.dart';
import '../rust/api/details.dart';
import '../rust/api/events.dart';
import '../rust/api/git.dart';
import '../rust/api/session.dart';

String sectionKey(BridgeDiffSection section) => section.repositoryPath ?? '.';

class DiffState {
  DiffState({required this.comments, required this.hideWhitespace});

  final ValueNotifier<List<BridgeReviewComment>> comments;

  final scope = ValueNotifier<DiffScope>(const LatestTurn());
  final shown = ValueNotifier<Compared?>(null);
  final shownScope = ValueNotifier<DiffScope>(const LatestTurn());
  final changed = WatchedValue<List<BridgeFileChange>?>(null);
  final sections = ValueNotifier<List<BridgeDiffSection>>(const []);
  final section = ValueNotifier<String?>(null);
  final incomplete = ValueNotifier(false);
  final changesProblem = ValueNotifier<({String title, String text})?>(null);
  final ValueNotifier<bool> hideWhitespace;

  final baseRef = ValueNotifier<String?>(null);
  final repository = ValueNotifier<BridgeRepository?>(null);
  final reading = ValueNotifier(false);
  final commits = ValueNotifier<BridgeBranchCommits?>(null);
  final commitsAt = ValueNotifier<String?>(null);
  final commitsProblem = ValueNotifier<String?>(null);

  BridgeDiffSection? get shownSection => sections.value
      .where((listed) => sectionKey(listed) == section.value)
      .firstOrNull;

  void showSections() {
    final only = shownSection;
    changed.value = [
      for (final listed in only == null ? sections.value : [only])
        ...listed.files,
    ];
  }

  ({GitBackend git, BridgeDiffSource source})? shownGit;
  BridgeRepository? shownRepository;
  int requests = 0;
}
