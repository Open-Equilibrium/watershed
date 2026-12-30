import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/slash_commands.dart';
import 'package:liquid/src/workspace/table_block.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  test('a Conversation is found by what people call it, after the Blocks that '
      'are named so', () {
    List<String> labels(String query) => [
      for (final command in slashCommandsFor(query)) command.label,
    ];
    for (final word in [
      'chat',
      'message',
      'messages',
      'mail',
      'thread',
      'conversation',
    ]) {
      expect(labels(word), ['Conversation'], reason: word);
    }
    expect(labels('ma'), ['Math', 'Conversation']);
    expect(labels('').where((label) => label == 'Conversation'), hasLength(1));
  });

  final kit = CoreKit(statusBar: true);

  Future<void> show(WidgetTester tester, List<String> texts) =>
      kit.show(tester, [for (final text in texts) TextPart(text)]);

  Future<void> type(WidgetTester tester, int index, String typed) async {
    final model = editorOf(tester, index).model;
    await place(tester, index, model.end(model.paras.length - 1));
    await typeIn(tester, typed);
  }

  Future<void> addTable(WidgetTester tester, int index) async {
    await type(tester, index, '/');
    await type(tester, index, 'table');
    await key(tester, .enter);
    await key(tester, .enter);
  }

  Finder inTable(Finder matching) => inside(find.byType(TableBlock), matching);

  BridgeView viewAt(int index) => kit.views[index];

  Future<void> rename(WidgetTester tester, String title) async {
    await kit.workspace.apply(
      mutation(.renameView, page: kit.page, view: viewAt(0).id, text: title),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('a View\'s title follows a rename elsewhere, focused or not', (
    tester,
  ) async {
    await show(tester, ['']);
    await addTable(tester, 0);
    await rename(tester, 'Trips');
    await tap(tester, section(0));
    expectOne(inTable(find.text('Trips')));
    await rename(tester, 'Hotels');
    expectOne(inTable(find.text('Hotels')));
  });
}
