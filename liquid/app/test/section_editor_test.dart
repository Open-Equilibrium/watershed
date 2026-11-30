import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

BridgeParagraph paragraph(
  String text, {
  BridgeTextStyle style = BridgeTextStyle.paragraph,
  List<BridgeMark> marks = const [],
}) => BridgeParagraph(
  id: text,
  style: style,
  runs: [BridgeRun(text: text, marks: marks)],
);

class Section {
  Section(List<BridgeParagraph> paragraphs) {
    model = SectionModel(paragraphs, send: sent.addAll);
  }

  late final SectionModel model;
  final sent = <BridgeSectionEdit>[];
  final broken = <int>[];
  var joined = 0;
  final left = <int>[];

  List<String> get texts => [for (final para in model.paras) para.text];

  Future<SectionEditorState> pump(WidgetTester tester) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(Brightness.light),
        home: Scaffold(
          body: SectionEditor(
            model: model,
            onBreak: broken.add,
            onJoinAbove: () {
              joined++;
              return true;
            },
            onLeave: (by, _) => left.add(by),
          ),
        ),
      ),
    );
    final editor = tester.state<SectionEditorState>(find.byType(SectionEditor));
    editor.focus.requestFocus();
    await tester.pump();
    return editor;
  }
}

void type(SectionEditorState editor, String text) {
  final value = editor.currentTextEditingValue!;
  final at = value.selection.baseOffset;
  editor.updateEditingValueWithDeltas([
    TextEditingDeltaInsertion(
      oldText: value.text,
      textInserted: text,
      insertionOffset: at,
      selection: TextSelection.collapsed(offset: at + text.length),
      composing: TextRange.empty,
    ),
  ]);
}

void compose(SectionEditorState editor, String text, {required int from}) {
  final value = editor.currentTextEditingValue!;
  final end = value.composing.isValid ? value.composing.end : from;
  editor.updateEditingValueWithDeltas([
    TextEditingDeltaReplacement(
      oldText: value.text,
      replacementText: text,
      replacedRange: TextRange(start: from, end: end),
      selection: TextSelection.collapsed(offset: from + text.length),
      composing: TextRange(start: from, end: from + text.length),
    ),
  ]);
}

void commit(SectionEditorState editor) {
  final value = editor.currentTextEditingValue!;
  editor.updateEditingValueWithDeltas([
    TextEditingDeltaNonTextUpdate(
      oldText: value.text,
      selection: value.selection,
      composing: TextRange.empty,
    ),
  ]);
}

void main() {
  testWidgets('typing, ⏎ and ⌫ send the core its own edits', (tester) async {
    final section = Section([paragraph('Plan')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 4));
    type(editor, ' it');
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    type(editor, 'Day one');
    await tester.pump();
    expect(section.texts, ['Plan it', 'Day one']);
    expect(section.sent.map((edit) => (edit.kind, edit.at)), [
      (BridgeSectionEditKind.insert, 5),
      (BridgeSectionEditKind.split, 8),
      (BridgeSectionEditKind.insert, 9),
    ]);

    editor.select((para: 1, offset: 0));
    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    expect(section.texts, ['Plan itDay one']);
    expect(section.sent.last.kind, BridgeSectionEditKind.splice);
    expect((section.sent.last.at, section.sent.last.end), (8, 9));

    editor.select((para: 0, offset: 0));
    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    expect(section.joined, 1, reason: '⌫ at the start asks to join above');
  });

  testWidgets('↑ into an empty Paragraph lands at its start and types there', (
    tester,
  ) async {
    final section = Section([
      paragraph('Plan'),
      paragraph(''),
      paragraph('Day'),
    ]);
    final editor = await section.pump(tester);
    editor.select((para: 2, offset: 3));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    await tester.pump();
    expect(editor.caret, (para: 1, offset: 0));
    type(editor, 'x');
    expect(section.texts, ['Plan', 'x', 'Day']);
  });

  testWidgets('a converted candidate committed with ⏎ ends the composition', (
    tester,
  ) async {
    final section = Section([paragraph('Text ')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 5));
    compose(editor, 'にほんご', from: 5);
    await tester.pump();
    expect(editor.composing?.text, 'にほんご');
    expect(section.texts, ['Text '], reason: 'nothing written while composing');
    compose(editor, '日本語', from: 5);
    commit(editor);
    await tester.pump();
    expect(editor.composing, isNull);
    expect(section.texts, ['Text 日本語']);
    expect(editor.currentTextEditingValue!.composing, TextRange.empty);
    compose(editor, 'りょく', from: 8);
    expect(editor.composing?.text, 'りょく', reason: 'only the new text composes');
  });

  testWidgets('⇧→ keeps extending one selection across Paragraphs', (
    tester,
  ) async {
    final section = Section([paragraph('ab'), paragraph('cd')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 1));
    for (var i = 0; i < 3; i++) {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shift);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shift);
      final value = editor.currentTextEditingValue!;
      editor.updateEditingValueWithDeltas([
        TextEditingDeltaNonTextUpdate(
          oldText: value.text,
          selection: TextSelection.collapsed(
            offset: value.selection.extentOffset,
          ),
          composing: TextRange.empty,
        ),
      ]);
    }
    expect(editor.selection.value.base, (para: 0, offset: 1));
    expect(editor.selection.value.extent, (para: 1, offset: 1));
  });

  testWidgets('typed Markdown sets a style or a mark', (tester) async {
    final section = Section([paragraph('')]);
    final editor = await section.pump(tester);
    type(editor, '#');
    type(editor, ' ');
    expect(section.model.paras[0].style, BridgeTextStyle.heading1);
    expect(section.texts, ['']);
    for (final char in 'a **big** day'.split('')) {
      type(editor, char);
    }
    expect(section.texts, ['a big day']);
    final bold = section.model.paras[0].marksAt(2);
    expect(bold.keys, [BridgeMarkKind.bold]);
    expect(section.model.paras[0].marksAt(6), isEmpty);
  });

  testWidgets('⌘B marks a selection and ⌘\\ clears it', (tester) async {
    final section = Section([paragraph('bold text')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 0), (para: 0, offset: 4));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyB);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    expect(section.model.paras[0].marksAt(0).keys, [BridgeMarkKind.bold]);
    expect(section.sent.last.kind, BridgeSectionEditKind.mark);
    editor.selectAll();
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    await tester.sendKeyEvent(LogicalKeyboardKey.backslash);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    expect(section.model.paras[0].marksAt(0), isEmpty);
    expect(section.sent.last.kind, BridgeSectionEditKind.clear);
  });

  testWidgets('⌘C writes the selection as Markdown with its marks', (
    tester,
  ) async {
    final section = Section([paragraph('bold text')]);
    final editor = await section.pump(tester);
    final copied = <List<BridgeParagraph>>[];
    SectionMarkdown.write = (paragraphs) {
      copied.add(paragraphs);
      return 'markdown';
    };
    final written = <String>[];
    writeClipboard = (text) async => written.add(text);
    editor.select((para: 0, offset: 0), (para: 0, offset: 4));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyB);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    await tester.pump();
    expect(written, ['markdown']);
    final run = copied.single.single.runs.single;
    expect((run.text, run.marks.single.kind), ('bold', BridgeMarkKind.bold));
    final read = <(String, bool)>[];
    SectionMarkdown.read = (text, ours) {
      read.add((text, ours));
      return const [];
    };
    SectionMarkdown.pasted('markdown');
    SectionMarkdown.pasted(r'C:\Users');
    expect(read, [('markdown', true), (r'C:\Users', false)]);
  });

  testWidgets('⏎ on --- asks to break the Section, and arrows leave it', (
    tester,
  ) async {
    final section = Section([paragraph('Plan'), paragraph('---')]);
    final editor = await section.pump(tester);
    editor.select((para: 1, offset: 3));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    expect(section.broken, [1]);
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    expect(section.left, [1]);
    editor.select((para: 0, offset: 0));
    await tester.sendKeyEvent(LogicalKeyboardKey.arrowUp);
    expect(section.left, [1, -1]);
  });
}
