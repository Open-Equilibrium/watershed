import 'dart:convert';

import 'package:flutter/foundation.dart';

import '../rust/api/git.dart';
import '../rust/api/session.dart';
import 'git_state.dart';

const _savedBytes = 60 * 1024;

class ReviewDrafts
    extends ValueNotifier<Map<String, List<PendingLineComment>>> {
  ReviewDrafts() : super(const {});

  Future<void> Function(Map<String, Object?> json)? saveTo;

  void set(String url, List<PendingLineComment> drafts) {
    value = {
      for (final MapEntry(:key, :value) in value.entries)
        if (key != url) key: value,
      if (drafts.isNotEmpty) url: drafts,
    };
    saveTo?.call(toJson());
  }

  Map<String, Object?> toJson() {
    final saved = [
      for (final MapEntry(:key, :value) in value.entries)
        {'url': key, 'comments': value.map(_comment).toList()},
    ];
    while (saved.isNotEmpty &&
        utf8.encode(jsonEncode(saved)).length > _savedBytes) {
      saved.removeAt(0);
    }
    return {'pullRequests': saved};
  }

  void restore(Map<String, Object?>? json) {
    final saved = json?['pullRequests'];
    if (saved is! List) return;
    value = {
      for (final entry in saved.whereType<Map<String, Object?>>())
        if ((entry['url'], entry['comments']) case (
          final String url,
          final List<Object?> comments,
        ))
          url: [
            for (final comment in comments.whereType<Map<String, Object?>>())
              ?_pending(comment),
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

final pullRequestDrafts = ReviewDrafts();
