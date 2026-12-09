import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_annotation_chips.dart';
import 'package:liquid/src/rust/api/session.dart';

BridgePreviewAnnotation annotationOf({
  required String comment,
  required String? title,
}) => BridgePreviewAnnotation(
  pageUrl: 'https://example.com/docs',
  pageTitle: title,
  comment: comment,
  elements: const [],
);

void main() {
  test('a chip is labelled with the comment, else the page title, else as T3 labels it', () {
    expect(
      browserAnnotationLabel(
        annotationOf(comment: '  Make\n this   larger. ', title: 'Docs'),
      ),
      'Make this larger.',
    );
    expect(
      browserAnnotationLabel(annotationOf(comment: '', title: 'Docs')),
      'Docs',
    );
    expect(
      browserAnnotationLabel(annotationOf(comment: '', title: null)),
      'Preview annotation',
    );
    expect(
      browserAnnotationLabel(annotationOf(comment: 'x' * 60, title: 'Docs')),
      '${'x' * 47}…',
    );
  });
}
