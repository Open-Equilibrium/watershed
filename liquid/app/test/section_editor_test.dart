import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/section/section_paragraph.dart';

import 'file_clipboard.dart';
import 'focus_kit.dart';

BridgeParagraph paragraph(
  String text, {
  BridgeTextStyle style = BridgeTextStyle.paragraph,
  List<BridgeMark> marks = const [],
  int indent = 0,
}) => BridgeParagraph(
  id: text,
  style: style,
  indent: indent,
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
  final opened = <String>[];
  final reported = <String>[];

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
            onLink: opened.add,
            onReport: reported.add,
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
  test('a Section read back is the same only with equal text and marks, '
      'however its runs are cut', () {
    const bold = BridgeMark(kind: BridgeMarkKind.bold);
    const italic = BridgeMark(kind: BridgeMarkKind.italic);
    BridgeParagraph runs(List<(String, List<BridgeMark>)> runs) =>
        BridgeParagraph(
          id: '',
          style: BridgeTextStyle.paragraph,
          indent: 0,
          runs: [
            for (final (text, marks) in runs)
              BridgeRun(text: text, marks: marks),
          ],
        );
    final model = Section([
      runs([
        ('one ', const []),
        ('two', const [bold]),
        (' three', const []),
      ]),
    ]).model;
    bool same(List<(String, List<BridgeMark>)> read) =>
        model.same([runs(read)]);

    expect(
      same([
        ('one', const []),
        (' ', const []),
        ('t', const [bold]),
        ('wo', const [bold]),
        (' three', const []),
      ]),
      isTrue,
    );
    for (final (cut, marks) in [
      (3, const [bold]),
      (5, const [bold]),
      (4, const [italic]),
      (4, const [bold, italic]),
      (4, const <BridgeMark>[]),
    ]) {
      const text = 'one two three';
      expect(
        same([
          (text.substring(0, cut), const []),
          (text.substring(cut, 7), marks),
          (text.substring(7), const []),
        ]),
        isFalse,
        reason: '$cut $marks',
      );
    }
    expect(same([('one two thre', const [])]), isFalse);
  });

  testWidgets('a numbered item goes on counting past a deeper item', (
    tester,
  ) async {
    await Section([
      paragraph('a', style: BridgeTextStyle.numbered),
      paragraph('x', style: BridgeTextStyle.bullet, indent: 1),
      paragraph('b', style: BridgeTextStyle.numbered),
    ]).pump(tester);
    expectOne(find.text('2.'));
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

  testWidgets(
    'a remote edit during composition keeps the composed text whole',
    (tester) async {
      final section = Section([paragraph('Text ')]);
      final editor = await section.pump(tester);
      editor.select((para: 0, offset: 5));
      compose(editor, 'にほんご', from: 5);
      await tester.pump();
      section.model.load([paragraph('Remote Text ')]);
      await tester.pump();
      compose(editor, '日本語', from: 12);
      commit(editor);
      await tester.pump();
      expect(section.texts, ['Remote Text 日本語']);
    },
  );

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

  testWidgets('⌘⇧ with a letter belongs to the app, not to the Section', (
    tester,
  ) async {
    final section = Section([paragraph('Plan')]);
    final editor = await section.pump(tester);
    final copied = recordClipboard(tester);
    editor.focus.requestFocus();
    await tester.pump();
    editor.select((para: 0, offset: 0), (para: 0, offset: 2));
    final selected = editor.selection.value;
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    for (final letter in [
      LogicalKeyboardKey.keyX,
      LogicalKeyboardKey.keyE,
      LogicalKeyboardKey.keyB,
      LogicalKeyboardKey.keyA,
    ]) {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      expect(await tester.sendKeyEvent(letter), isFalse, reason: '$letter');
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
      expect(editor.selection.value, selected);
      expect(section.sent, isEmpty);
    }
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    expect(copied, isEmpty);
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

  BridgeMark? linkAt(Section section, int offset) =>
      section.model.paras[0].marksAt(offset)[BridgeMarkKind.link];

  testWidgets('a pasted link becomes its title, or its host, as a link', (
    tester,
  ) async {
    final section = Section([paragraph('See ')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 4));
    editor.paste('https://loop.microsoft.com/learn', linkTitle: 'Loop');
    expect(section.texts, ['See Loop']);
    expect(linkAt(section, 4)?.url, 'https://loop.microsoft.com/learn');
    type(editor, '!');
    expect(section.texts, ['See Loop!']);
    expect(linkAt(section, 8), isNull);
    editor.paste(' https://www.example.org/a?b=1 ');
    expect(section.texts, ['See Loop!www.example.org']);
    expect(linkAt(section, 9)?.url, 'https://www.example.org/a?b=1');
    editor.select((para: 0, offset: 0), (para: 0, offset: 3));
    editor.paste('https://example.com');
    expect(section.texts, ['See Loop!www.example.org']);
    expect(linkAt(section, 0)?.url, 'https://example.com');
  });

  testWidgets('⌘K links a selection; a click on a link opens it', (
    tester,
  ) async {
    final section = Section([paragraph('Read the plan')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 9), (para: 0, offset: 13));
    await chord(tester, LogicalKeyboardKey.meta, LogicalKeyboardKey.keyK);
    expect(find.text('Add link'), findsWidgets);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    await tap(tester, find.text('Add link').last);
    expect(linkAt(section, 9)?.url, 'https://plan.dev');
    expect(section.texts, ['Read the plan']);
    await tester.tap(find.textContaining('plan', findRichText: true));
    await tester.pump();
    expect(section.opened, isEmpty, reason: 'the text outside the link');
    final view = tester.state<ParagraphViewState>(find.byType(ParagraphView));
    final box = view.renderParagraph!;
    final rect = box
        .getBoxesForSelection(
          TextSelection(
            baseOffset: view.toRendered(11, true),
            extentOffset: view.toRendered(12, true),
          ),
        )
        .first
        .toRect();
    await tester.tapAt(box.localToGlobal(rect.center));
    await tester.pump();
    expect(section.opened, ['https://plan.dev']);
  });

  testWidgets('hovering a link offers Edit and Copy link', (tester) async {
    final section = Section([
      paragraph(
        'Docs',
        marks: [BridgeMark(kind: BridgeMarkKind.link, url: 'https://a.dev')],
      ),
    ]);
    await section.pump(tester);
    final written = <String>[];
    writeClipboard = (text) async => written.add(text);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(find.byType(RichText).first));
    await tester.pumpAndSettle();
    expectOne(find.text('https://a.dev'));
    await tap(tester, find.byTooltip('Copy link'));
    expect(written, ['https://a.dev']);
    await mouse.moveTo(tester.getCenter(find.byType(RichText).first));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Edit'));
    await tester.enterText(find.byKey(const Key('link title')), 'Guide');
    await tester.enterText(
      find.byKey(const Key('link address')),
      'https://b.dev',
    );
    await tap(tester, find.text('Save'));
    expect(section.texts, ['Guide']);
    expect(linkAt(section, 0)?.url, 'https://b.dev');
    await mouse.moveTo(tester.getCenter(find.byType(RichText).first));
    await tester.pumpAndSettle();
    await tap(tester, find.text('Edit'));
    await tap(tester, find.text('Remove link'));
    expect(section.texts, ['Guide']);
    expect(linkAt(section, 0), isNull);
    await mouse.removePointer();
  });

  testWidgets('a right click offers Add link… and Clear formatting', (
    tester,
  ) async {
    final section = Section([
      paragraph('bold', marks: [BridgeMark(kind: BridgeMarkKind.bold)]),
    ]);
    final editor = await section.pump(tester);
    editor.selectAll();
    await tester.tapAt(
      tester.getCenter(find.byType(RichText).first),
      buttons: kSecondaryMouseButton,
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Add link…'));
    await tap(tester, find.text('Clear formatting'));
    expect(section.model.paras[0].marksAt(0), isEmpty);
  });

  group('toggles and indentation in a Section', () {
    testWidgets(
      'Tab indents a list item up to six levels, ⇧Tab outdents it, and no tab is typed',
      (tester) async {
        final section = Section([
          paragraph('Plan', style: BridgeTextStyle.bullet),
        ]);
        final editor = await section.pump(tester);
        editor.select((para: 0, offset: 2));
        for (var i = 0; i < 7; i++) {
          await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        }
        expect(section.model.paras[0].indent, 6, reason: 'six levels at most');
        expect(section.sent.last.kind, BridgeSectionEditKind.indent);
        expect(section.sent.last.level, 6);
        await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
        expect(section.model.paras[0].indent, 5);
        expect(section.texts, ['Plan']);
      },
    );

    testWidgets(
      'a click on a toggle’s chevron folds it and a second click opens it',
      (tester) async {
        final section = Section([
          paragraph('Days', style: BridgeTextStyle.toggle),
          paragraph('Monday', indent: 1),
        ]);
        await section.pump(tester);
        expectOne(find.text('▾'));
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        expect(section.model.paras[0].style, BridgeTextStyle.folded);
        expectOne(find.byType(ParagraphView));
        expectOne(find.text('▸'));
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        expect(section.model.paras[0].style, BridgeTextStyle.toggle);
        expect(find.byType(ParagraphView), findsNWidgets(2));
      },
    );

    testWidgets(
      'a tail click after a collapsed toggle with an empty hidden paragraph types into a visible top-level paragraph',
      (tester) async {
        final section = Section([
          paragraph('Days', style: BridgeTextStyle.toggle),
          paragraph('', indent: 1),
        ]);
        final editor = await section.pump(tester);
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        editor.place(section.model.tail());
        editor.focus.requestFocus();
        type(editor, 'Next');
        await tester.pump();
        expect(section.texts, ['Days', '', 'Next']);
        expect(section.model.paras.last.indent, 0);
        expect(section.model.folded().last, isFalse);
        expect(editor.caret, (para: 2, offset: 4));
        expect(
          section.sent.map((edit) => edit.kind),
          contains(BridgeSectionEditKind.append),
        );
      },
    );

    testWidgets(
      'a tail click after a collapsed toggle with hidden text types into a visible top-level paragraph',
      (tester) async {
        final section = Section([
          paragraph('Days', style: BridgeTextStyle.toggle),
          paragraph('Monday', indent: 1),
        ]);
        final editor = await section.pump(tester);
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        editor.place(section.model.tail());
        editor.focus.requestFocus();
        type(editor, 'Next');
        await tester.pump();
        expect(section.texts, ['Days', 'Monday', 'Next']);
        expect(section.model.paras.last.indent, 0);
        expect(section.model.folded().last, isFalse);
        expect(editor.caret, (para: 2, offset: 4));
      },
    );
  });

  group('a formula value in a Section', () {
    BridgeParagraph withValue({String after = '', String shown = '1284.5'}) =>
        BridgeParagraph(
          indent: 0,
          id: 'budget',
          style: BridgeTextStyle.paragraph,
          runs: [
            const BridgeRun(text: 'Spent: ', marks: []),
            BridgeRun(
              text: '\u{fffc}',
              marks: [
                BridgeMark(
                  kind: BridgeMarkKind.value,
                  formula: 'SUM(x)',
                  shown: shown,
                ),
              ],
            ),
            if (after.isNotEmpty) BridgeRun(text: after, marks: const []),
          ],
        );

    testWidgets('arrows step over a value, and ⌫ or ⌦ delete it whole', (
      tester,
    ) async {
      final section = Section([withValue(after: ' now')]);
      final editor = await section.pump(tester);
      editor.select((para: 0, offset: 7));
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      expect(editor.caret, (para: 0, offset: 8), reason: 'over the value');
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      expect(editor.caret, (para: 0, offset: 7), reason: 'back over it');

      editor.select((para: 0, offset: 8));
      await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
      expect(section.texts, ['Spent:  now']);
      expect(section.sent.single.kind, BridgeSectionEditKind.splice);
      expect(
        (section.sent.single.at, section.sent.single.end),
        (8, 9),
        reason: 'flat offsets count the paragraph marker',
      );
    });
  });
}
