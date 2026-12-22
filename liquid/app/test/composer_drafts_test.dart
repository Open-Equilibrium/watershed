import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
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

  testWidgets('a side chat added to a message goes with its draft', (_) async {
    final composed = drafts();
    const from = (environment: null, thread: 'draft', newAgent: false);
    const to = (environment: 'this', thread: 'thread-1', newAgent: false);
    const added = BridgeThreadReference(
      environment: 'this',
      thread: 'side-1',
      title: 'Side chat',
    );
    composed.intentOf(from).threads.value = const [added];
    composed.rekey(from, to);
    expect(composed.intentOf(to).threads.value, [added]);
    expect(composed.intentOf(from).threads.value, isEmpty);
  });
}
