import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/composer_drafts.dart';

void main() {
  ComposerDrafts drafts() => ComposerDrafts(
    upload: (_, _, _, _, _) => throw UnimplementedError(),
    discard: (_, _) async {},
  );

  testWidgets('text typed into the composer just after a send, before its '
      'field rebuilds, stays in the draft', (_) async {
    final composed = drafts();
    final field = composed.composer;
    composed.write(const TextEditingValue(text: 'Hello'));
    composed.takeSent();

    field.value = const TextEditingValue(text: 'Next');

    expect(composed.composer.text, 'Next');
  });
}
