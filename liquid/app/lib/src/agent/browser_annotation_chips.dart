import '../rust/api/session.dart';

String browserAnnotationLabel(BridgePreviewAnnotation annotation) {
  final comment = annotation.comment.trim().replaceAll(RegExp(r'\s+'), ' ');
  if (comment.isNotEmpty) return comment;
  final title = annotation.pageTitle?.trim();
  return title == null || title.isEmpty ? 'Preview annotation' : title;
}
