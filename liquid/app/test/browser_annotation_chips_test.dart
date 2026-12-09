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
  test('a chip is labelled with the collapsed comment, else the page title, else Preview annotation', () {
    expect(
      browserAnnotationLabel(
        annotationOf(comment: '  Make\n this   larger. ', title: 'Docs'),
      ),
      'Make this larger.',
    );
    expect(
      browserAnnotationLabel(
        annotationOf(comment: '[Fix] 🚀 this', title: 'Docs'),
      ),
      '[Fix] 🚀 this',
    );
    expect(
      browserAnnotationLabel(annotationOf(comment: 'x' * 60, title: 'Docs')),
      'x' * 60,
    );
    expect(
      browserAnnotationLabel(annotationOf(comment: '', title: 'Docs')),
      'Docs',
    );
    expect(
      browserAnnotationLabel(annotationOf(comment: '', title: null)),
      'Preview annotation',
    );
  });
}
