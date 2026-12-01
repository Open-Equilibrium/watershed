import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/markdown.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';
import 'package:liquid/src/workspace/section/section_paragraph.dart';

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

  BridgeMark? linkAt(Section section, int offset) =>
      section.model.paras[0].marksAt(offset)[BridgeMarkKind.link];

  testWidgets('pasted list items keep their indent', (tester) async {
    final section = Section([paragraph('')]);
    final editor = await section.pump(tester);
    final read = SectionMarkdown.read;
    addTearDown(() => SectionMarkdown.read = read);
    SectionMarkdown.read = (text, ours) => [
      BridgePasted(
        kind: BridgePastedKind.paragraph,
        paragraph: paragraph('Pack', style: BridgeTextStyle.bullet),
        language: '',
        text: '',
      ),
      BridgePasted(
        kind: BridgePastedKind.paragraph,
        paragraph: paragraph('Socks', style: BridgeTextStyle.bullet, indent: 2),
        language: '',
        text: '',
      ),
    ];
    editor.paste('- Pack\n  - Socks');
    expect(section.texts, ['Pack', 'Socks']);
    expect([for (final para in section.model.paras) para.indent], [0, 2]);
  });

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
    await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
    await tester.pumpAndSettle();
    expect(find.text('Add link'), findsWidgets);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    await tester.tap(find.text('Add link').last);
    await tester.pumpAndSettle();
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
    expect(find.text('https://a.dev'), findsOneWidget);
    await tester.tap(find.byTooltip('Copy link'));
    await tester.pumpAndSettle();
    expect(written, ['https://a.dev']);
    await mouse.moveTo(tester.getCenter(find.byType(RichText).first));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byKey(const Key('link title')), 'Guide');
    await tester.enterText(
      find.byKey(const Key('link address')),
      'https://b.dev',
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(section.texts, ['Guide']);
    expect(linkAt(section, 0)?.url, 'https://b.dev');
    await mouse.moveTo(tester.getCenter(find.byType(RichText).first));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove link'));
    await tester.pumpAndSettle();
    expect(section.texts, ['Guide']);
    expect(linkAt(section, 0), isNull);
    await mouse.removePointer();
  });

  const changed =
      'The text changed while the dialog was open; the link was not set.';

  testWidgets(
    'a link for a selection whose text changed meanwhile is not set',
    (tester) async {
      final section = Section([paragraph('Read the plan')]);
      final editor = await section.pump(tester);
      editor.select((para: 0, offset: 9), (para: 0, offset: 13));
      await tester.sendKeyDownEvent(LogicalKeyboardKey.meta);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyK);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.meta);
      await tester.pumpAndSettle();
      section.model.load([
        BridgeParagraph(
          id: 'Read the plan',
          style: BridgeTextStyle.paragraph,
          indent: 0,
          runs: [BridgeRun(text: 'Read the whole plan', marks: [])],
        ),
      ]);
      await tester.pump();
      await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
      await tester.tap(find.text('Add link').last);
      await tester.pumpAndSettle();
      expect(section.texts, ['Read the whole plan']);
      expect(linkAt(section, 9), isNull);
      expect(linkAt(section, 13), isNull);
      expect(section.reported, [changed]);
    },
  );

  testWidgets('an edited link whose text changed meanwhile is not changed', (
    tester,
  ) async {
    final section = Section([
      paragraph(
        'Docs',
        marks: [BridgeMark(kind: BridgeMarkKind.link, url: 'https://a.dev')],
      ),
    ]);
    await section.pump(tester);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(find.byType(RichText).first));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    section.model.load([
      BridgeParagraph(
        id: 'Docs',
        style: BridgeTextStyle.paragraph,
        indent: 0,
        runs: [
          BridgeRun(
            text: 'Notes and more',
            marks: [
              BridgeMark(kind: BridgeMarkKind.link, url: 'https://a.dev'),
            ],
          ),
        ],
      ),
    ]);
    await tester.pump();
    await tester.enterText(find.byKey(const Key('link title')), 'Guide');
    await tester.enterText(
      find.byKey(const Key('link address')),
      'https://b.dev',
    );
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(section.texts, ['Notes and more']);
    expect(linkAt(section, 0)?.url, 'https://a.dev');
    expect(section.reported, [changed]);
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
    expect(find.text('Add link…'), findsOneWidget);
    await tester.tap(find.text('Clear formatting'));
    await tester.pumpAndSettle();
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

    testWidgets('Tab in a plain Paragraph is left to move the focus', (
      tester,
    ) async {
      final section = Section([paragraph('Plan')]);
      final editor = await section.pump(tester);
      editor.select((para: 0, offset: 2));
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      expect(section.model.paras[0].indent, 0);
      expect(section.sent, isEmpty);
    });

    testWidgets(
      '> and a space make a toggle Paragraph, a formatting style and no Block',
      (tester) async {
        final section = Section([paragraph('')]);
        final editor = await section.pump(tester);
        type(editor, '>');
        type(editor, ' ');
        expect(section.model.paras[0].style, BridgeTextStyle.toggle);
        expect(section.texts, ['']);
      },
    );

    testWidgets(
      'a folded toggle hides the Paragraphs indented under it, and ↓ skips them',
      (tester) async {
        final section = Section([
          paragraph('Days', style: BridgeTextStyle.folded),
          paragraph('Monday', indent: 1),
          paragraph('Tuesday', indent: 2),
          paragraph('Trip'),
        ]);
        final editor = await section.pump(tester);
        expect(find.byType(ParagraphView), findsNWidgets(2));
        editor.select((para: 0, offset: 4));
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
        await tester.pump();
        expect(editor.caret.para, 3);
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
        expect(find.text('▾'), findsOneWidget);
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        expect(section.model.paras[0].style, BridgeTextStyle.folded);
        expect(find.byType(ParagraphView), findsOneWidget);
        expect(find.text('▸'), findsOneWidget);
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        expect(section.model.paras[0].style, BridgeTextStyle.toggle);
        expect(find.byType(ParagraphView), findsNWidgets(2));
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

    testWidgets(
      'a value is one character, and its chip shows the result its mark holds',
      (tester) async {
        final section = Section([withValue(after: ' now')]);
        await section.pump(tester);
        expect(section.texts, ['Spent: \u{fffc} now']);
        expect(find.text('1284.5'), findsOneWidget);
      },
    );

    testWidgets(
      'a value that recalculates changes its chip, not the text after it',
      (tester) async {
        final section = Section([withValue(after: ' now')]);
        final editor = await section.pump(tester);
        section.model.load([withValue(after: ' now', shown: '484.5')]);
        await tester.pump();
        expect(find.text('484.5'), findsOneWidget);
        expect(find.text('1284.5'), findsNothing);
        editor.select((para: 0, offset: 8));
        type(editor, '!');
        expect(section.texts, ['Spent: \u{fffc}! now']);
      },
    );

    testWidgets(
      '= opens the formula editor where the caret is and types no =',
      (tester) async {
        final section = Section([paragraph('Spent ')]);
        final at = <Pos>[];
        await tester.pumpWidget(
          MaterialApp(
            theme: liquidTheme(Brightness.light),
            home: Scaffold(
              body: SectionEditor(
                model: section.model,
                onFormula: (caret, _) => at.add(caret),
              ),
            ),
          ),
        );
        final focused = tester.state<SectionEditorState>(
          find.byType(SectionEditor),
        );
        focused.select((para: 0, offset: 6));
        focused.focus.requestFocus();
        await tester.pump();
        type(focused, '=');
        expect(at, [(para: 0, offset: 6)]);
        expect(section.texts, ['Spent ']);
        expect(section.sent, isEmpty);
      },
    );

    testWidgets('= after a letter is typed as text and opens no formula', (
      tester,
    ) async {
      final section = Section([paragraph('Spent')]);
      final at = <Pos>[];
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Scaffold(
            body: SectionEditor(
              model: section.model,
              onFormula: (caret, _) => at.add(caret),
            ),
          ),
        ),
      );
      final focused = tester.state<SectionEditorState>(
        find.byType(SectionEditor),
      );
      focused.select((para: 0, offset: 5));
      focused.focus.requestFocus();
      await tester.pump();
      type(focused, '=');
      expect(at, isEmpty);
      expect(section.texts, ['Spent=']);
    });

    testWidgets('= after a letter is typed as text and opens no formula', (
      tester,
    ) async {
      final section = Section([paragraph('Spent')]);
      final at = <Pos>[];
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Scaffold(
            body: SectionEditor(
              model: section.model,
              onFormula: (caret, _) => at.add(caret),
            ),
          ),
        ),
      );
      final focused = tester.state<SectionEditorState>(
        find.byType(SectionEditor),
      );
      focused.select((para: 0, offset: 5));
      focused.focus.requestFocus();
      await tester.pump();
      type(focused, '=');
      expect(at, isEmpty);
      expect(section.texts, ['Spent=']);
    });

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

    testWidgets('a click on a value asks for its formula and places no caret', (
      tester,
    ) async {
      final section = Section([withValue()]);
      final opened = <String>[];
      await tester.pumpWidget(
        MaterialApp(
          theme: liquidTheme(Brightness.light),
          home: Scaffold(
            body: SectionEditor(
              model: section.model,
              onValue: (run, _) => opened.add(run.formula),
            ),
          ),
        ),
      );
      final paragraph = tester
          .state<ParagraphViewState>(find.byType(ParagraphView))
          .renderParagraph!;
      final chip = paragraph
          .getBoxesForSelection(
            const TextSelection(baseOffset: 7, extentOffset: 8),
          )
          .first
          .toRect();
      final point = paragraph.localToGlobal(chip.center);
      final gesture = await tester.startGesture(point);
      await gesture.up();
      await tester.pump();
      expect(opened, ['SUM(x)']);
    });
  });
}
