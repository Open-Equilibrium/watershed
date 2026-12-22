import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';
import '../rust/api/session.dart';
import 'git_state.dart';

typedef PullRequestPlace = ({String? environment, String url});

class ReviewDrafts
    extends ValueNotifier<Map<PullRequestPlace, List<PendingLineComment>>> {
  ReviewDrafts() : super(const {});

  Future<void> Function(Map<String, Object?> json)? saveTo;

  void set(PullRequestPlace place, List<PendingLineComment> drafts) {
    value = {
      for (final MapEntry(:key, :value) in value.entries)
        if (key != place) key: value,
      if (drafts.isNotEmpty) place: drafts,
    };
    save();
  }

  void retain(ReviewDrafts current) {
    final open = {
      for (final MapEntry(:key, :value) in current.value.entries)
        key: [...value],
    };
    value = {
      for (final MapEntry(:key, :value) in value.entries)
        if (value.where((entry) => open[key]?.remove(entry) ?? false).toList()
            case final left when left.isNotEmpty)
          key: left,
    };
  }

  void save() => saveTo?.call(toJson());

  Map<String, Object?> toJson() => {
    'pullRequests': [
      for (final MapEntry(:key, :value) in value.entries)
        {
          'environment': key.environment,
          'url': key.url,
          'comments': value.map(_comment).toList(),
        },
    ],
  };

  void restore(Map<String, Object?>? json) {
    final saved = json?['pullRequests'];
    if (saved is! List) return;
    final restored = {
      for (final entry in saved.whereType<Map<String, Object?>>())
        if (entry case {
          'environment': final String environment,
          'url': final String url,
          'comments': final List<Object?> comments,
        })
          (environment: environment, url: url): [
            for (final comment in comments.whereType<Map<String, Object?>>())
              ?_pending(comment),
          ],
    };
    value = {
      ...restored,
      for (final MapEntry(:key, :value) in value.entries)
        key: [
          ...?restored[key],
          for (final comment in value)
            if (!(restored[key]?.contains(comment) ?? false)) comment,
        ],
    };
  }
}

Map<String, Object?> _comment(PendingLineComment entry) {
  final shown = entry.shown;
  final sent = entry.sent;
  return {
    'path': entry.path,
    'sectionId': shown.sectionId,
    'sectionTitle': shown.sectionTitle,
    'filePath': shown.filePath,
    'startIndex': shown.startIndex,
    'endIndex': shown.endIndex,
    'rangeLabel': shown.rangeLabel,
    'text': shown.text,
    'diff': shown.diff,
    'fenceLanguage': shown.fenceLanguage,
    'key': sent.key,
    'position': _position(sent.position),
    'start': sent.start == null ? null : _position(sent.start!),
    'body': sent.body,
  };
}

Map<String, Object?> _position(BridgeReviewPosition position) => {
  'side': position.side.name,
  'oldLine': position.oldLine,
  'newLine': position.newLine,
};

BridgeReviewPosition? _positionOf(Object? json) => switch (json) {
  {
    'side': final String side,
    'oldLine': final int? old,
    'newLine': final int? new_,
  }
      when BridgeLineSide.values.any((value) => value.name == side) =>
    BridgeReviewPosition(
      side: BridgeLineSide.values.byName(side),
      oldLine: old,
      newLine: new_,
    ),
  _ => null,
};

PendingLineComment? _pending(Map<String, Object?> json) {
  final position = _positionOf(json['position']);
  final start = json['start'];
  final startPosition = start == null ? null : _positionOf(start);
  if (position == null || (start != null && startPosition == null)) {
    return null;
  }
  if (json case {
    'path': final String path,
    'sectionId': final String sectionId,
    'sectionTitle': final String sectionTitle,
    'filePath': final String filePath,
    'startIndex': final int startIndex,
    'endIndex': final int endIndex,
    'rangeLabel': final String rangeLabel,
    'text': final String text,
    'diff': final String diff,
    'fenceLanguage': final String? fenceLanguage,
    'key': final String key,
    'body': final String body,
  }) {
    return (
      path: path,
      shown: BridgeReviewComment(
        sectionId: sectionId,
        sectionTitle: sectionTitle,
        filePath: filePath,
        startIndex: startIndex,
        endIndex: endIndex,
        rangeLabel: rangeLabel,
        text: text,
        diff: diff,
        fenceLanguage: fenceLanguage,
      ),
      sent: BridgeLineComment(
        key: key,
        position: position,
        start: startPosition,
        body: body,
      ),
    );
  }
  return null;
}
