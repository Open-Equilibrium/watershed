import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'core_library.dart';
import 'mac_input.dart';
import 'section_editor_test.dart' show paragraph, sectionApp;
import 'section_replay.dart';
import 'section_script.dart';

class _Stage(List<BridgeParagraph> paragraphs) extends SectionStage {
  this : stored = StoredSection(paragraphs) {
    model = SectionModel(stored.paragraphs, send: stored.applyAll);
  }

  @override
  final StoredSection stored;
  late final SectionModel model;
  late SectionEditorState editor;

  Future<void> pump(WidgetTester tester) async {
    await tester.pumpWidget(sectionApp(SectionEditor(model: model)));
    editor = tester.state(find.byType(SectionEditor))..focus.requestFocus();
    await tester.pump();
  }

  @override
  Iterable<BridgeParagraph> get shown =>
      model.paras.map((para) => para.slice(0, para.text.length));

  @override
  (Spot, Spot) get selection =>
      (editor.selection.base, editor.selection.extent);

  @override
  void select(Spot base, Spot extent) => editor.select(base, extent);

  @override
  void paste(String text) => editor.paste(text);

  @override
  void toggleFold(int para) => editor.toggleFold(para);

  @override
  void toggleDone(int para) =>
      model.restyle(para, model.paras[para].style == .done ? .todo : .done);

  @override
  void load(List<BridgeParagraph> paragraphs) => model.load(paragraphs);

  @override
  void quit() => model.settle();
}

void main() {
  setUpAll(() => CoreLibrary.instance);

  setUp(
    () => SectionMarkdown.read = (text, _) => [
      for (final line in text.split('\n'))
        BridgePasted(
          kind: .paragraph,
          paragraph: paragraph(line),
          text: '',
          language: '',
        ),
    ],
  );

  testWidgets('what a Section shows is what its edits store, whatever is '
      'typed, composed, pasted, marked, folded or changed by others', (
    tester,
  ) async {
    for (var seed = 0; seed < 150; seed++) {
      final random = Random(seed);
      final stage = _Stage(randomParagraphs(random));
      await tester.pumpWidget(sectionApp(null));
      await stage.pump(tester);
      final mac = MacInput(tester);
      final done = <String>[];
      for (var step = 0; step < 14; step++) {
        final (:name, :run) = randomStep(random);
        done.add(name);
        final before = '${stage.state}\n${written(stage.stored.paragraphs)}';
        try {
          await run(tester, stage, mac);
        } on TestFailure catch (failure) {
          fail('$failure\nseed $seed: ${done.join(', ')}\n$before');
        }
        await tester.pump();
        if (random.nextBool()) stage.load(stage.stored.paragraphs);
        expect(
          written(stage.shown),
          written(stage.stored.paragraphs),
          reason: 'seed $seed: ${done.join(', ')}',
        );
      }
    }
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('a soft break is one Paragraph, stored as a line break however '
      'it comes in, and one already stored stays as it is', (tester) async {
    final stage = _Stage([paragraph('one\u2028two\nthree')]);
    await stage.pump(tester);
    expect(stage.model.field.text, 'one\u2028two\u2028three');
    stage.select((para: 0, offset: 7), (para: 0, offset: 7));
    final mac = MacInput(tester)..hear();
    await mac.type('!');
    await tester.sendKeyDownEvent(.shift);
    await tester.sendKeyEvent(.enter);
    await tester.sendKeyUpEvent(.shift);
    stage.paste('four\u2028five');
    expect(stage.model.paras.single.text, 'one\u2028two!\nfour\nfive\nthree');
    expect(written(stage.stored.paragraphs), written(stage.shown));
  });
}
