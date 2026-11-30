import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/section/section_paragraph.dart';

BridgeParagraph line(int index) => BridgeParagraph(
  id: 'line $index',
  style: BridgeTextStyle.paragraph,
  indent: 0,
  runs: [BridgeRun(text: 'Line $index', marks: [])],
);

void main() {
  testWidgets('a long Section builds only the Paragraphs near the viewport', (
    tester,
  ) async {
    final model = SectionModel([
      for (var index = 0; index < 1000; index++) line(index),
    ], send: (_) {});
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: ListView(
            controller: scroll,
            children: [SectionEditor(model: model)],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(ParagraphView).evaluate().length, lessThan(100));
    expect(find.text('Line 0', findRichText: true), findsOneWidget);
    final editor = tester.state<SectionEditorState>(find.byType(SectionEditor));
    editor.place((para: 700, offset: 0));
    await tester.pumpAndSettle();
    expect(editor.caret, (para: 700, offset: 0));
    expect(find.text('Line 700', findRichText: true), findsOneWidget);
    expect(scroll.offset, greaterThan(0));
  });
}
