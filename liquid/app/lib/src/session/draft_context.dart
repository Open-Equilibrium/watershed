import '../rust/api/session.dart';

Map<String, Object?> reviewCommentJson(BridgeReviewComment comment) => {
  'sectionId': comment.sectionId,
  'sectionTitle': comment.sectionTitle,
  'filePath': comment.filePath,
  'startIndex': comment.startIndex,
  'endIndex': comment.endIndex,
  'rangeLabel': comment.rangeLabel,
  'text': comment.text,
  'diff': comment.diff,
  'fenceLanguage': comment.fenceLanguage,
};

BridgeReviewComment? reviewCommentOf(Object? json) => switch (json) {
  {
    'sectionId': final String sectionId,
    'sectionTitle': final String sectionTitle,
    'filePath': final String filePath,
    'startIndex': final int startIndex,
    'endIndex': final int endIndex,
    'rangeLabel': final String rangeLabel,
    'text': final String text,
    'diff': final String diff,
    'fenceLanguage': final String? fenceLanguage,
  } =>
    BridgeReviewComment(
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
  _ => null,
};

Map<String, Object?> threadReferenceJson(BridgeThreadReference reference) => {
  'environment': reference.environment,
  'thread': reference.thread,
  'title': reference.title,
};

BridgeThreadReference? threadReferenceOf(Object? json) => switch (json) {
  {
    'environment': final String environment,
    'thread': final String thread,
    'title': final String title,
  } =>
    BridgeThreadReference(
      environment: environment,
      thread: thread,
      title: title,
    ),
  _ => null,
};
