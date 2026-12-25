import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/editing/line_text.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_model.dart';

import 'core_library.dart';
import 'file_clipboard.dart';
import 'focus_kit.dart';
import 'line_kit.dart';
import 'mac_input.dart';

BridgeParagraph paragraph(
  String text, {
  BridgeTextStyle style = .paragraph,
  List<BridgeMark> marks = const [],
  int indent = 0,
}) => BridgeParagraph(
  id: text,
  style: style,
  indent: indent,
  runs: [BridgeRun(text: text, marks: marks)],
);

Widget sectionApp(Widget? body) => MaterialApp(
  theme: liquidTheme(.light),
  home: Scaffold(body: body),
);

class Section(List<BridgeParagraph> paragraphs) {
  this {
    model = SectionModel(
      paragraphs,
      send: (edits) {
        sends++;
        sent.addAll(edits);
      },
    );
  }

  late final SectionModel model;
  final sent = <BridgeSectionEdit>[];
  var sends = 0;
  final broken = <int>[];
  var joined = 0;
  final left = <int>[];
  final opened = <String>[];
  final reported = <String>[];

  List<String> get texts => [for (final para in model.paras) para.text];

  Future<SectionEditorState> pump(WidgetTester tester) async {
    await tester.pumpWidget(
      sectionApp(
        SectionEditor(
          model: model,
          onBreak: broken.add,
          onJoinAbove: () {
            joined++;
            return true;
          },
          onLeave: left.add,
          onLink: opened.add,
          onReport: reported.add,
        ),
      ),
    );
    final editor = tester.state<SectionEditorState>(find.byType(SectionEditor));
    editor.focus.requestFocus();
    await tester.pump();
    return editor;
  }
}

Future<void> type(WidgetTester tester, String text) =>
    (macOf(tester)..hear()).type(text);

void main() {
  setUpAll(() => CoreLibrary.instance);

  test('a Section read back is the same only with equal text and marks, '
      'however its runs are cut', () {
    const bold = BridgeMark(kind: .bold);
    const italic = BridgeMark(kind: .italic);
    BridgeParagraph runs(List<(String, List<BridgeMark>)> runs) =>
        BridgeParagraph(
          id: '',
          style: .paragraph,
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
        Para.of(runs(read)).same(model.paras.single);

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
      paragraph('a', style: .numbered),
      paragraph('x', style: .bullet, indent: 1),
      paragraph('b', style: .numbered),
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
    await tester.sendKeyEvent(.arrowUp);
    await tester.pump();
    expect(editor.caret, (para: 1, offset: 0));
    await type(tester, 'x');
    expect(section.texts, ['Plan', 'x', 'Day']);
  });

  testWidgets(
    'a remote edit during composition keeps the composed text whole',
    (tester) async {
      final section = Section([paragraph('Text ')]);
      final editor = await section.pump(tester);
      editor.select((para: 0, offset: 5));
      final system = MacInput(tester)..hear();
      await system.compose('にほんご');
      await tester.pump();
      section.model.load([paragraph('Remote Text ')]);
      await tester.pump();
      system.hear();
      await system.compose('日本語');
      await system.confirm();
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
      await tester.sendKeyDownEvent(.shift);
      await tester.sendKeyEvent(.arrowRight);
      await tester.sendKeyUpEvent(.shift);
      final system = MacInput(tester)..hear();
      await system.confirm();
    }
    expect(editor.selection.base, (para: 0, offset: 1));
    expect(editor.selection.extent, (para: 1, offset: 1));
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
    final selected = editor.selection;
    await tester.sendKeyDownEvent(.shiftLeft);
    for (final letter in [
      LogicalKeyboardKey.keyX,
      LogicalKeyboardKey.keyE,
      LogicalKeyboardKey.keyB,
      LogicalKeyboardKey.keyA,
    ]) {
      await tester.sendKeyDownEvent(.metaLeft);
      expect(await tester.sendKeyEvent(letter), isFalse, reason: '$letter');
      await tester.sendKeyUpEvent(.metaLeft);
      await tester.pumpAndSettle();
      expect(editor.selection, selected);
      expect(section.sent, isEmpty);
    }
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(copied, isEmpty);
  });

  testWidgets('typed Markdown sets a style or a mark', (tester) async {
    final section = Section([paragraph('')]);
    await section.pump(tester);
    await type(tester, '#');
    await type(tester, ' ');
    expect(section.model.paras[0].style, BridgeTextStyle.heading1);
    expect(section.texts, ['']);
    for (final char in 'a **big** day'.split('')) {
      await type(tester, char);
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
    await tester.sendKeyDownEvent(.meta);
    await tester.sendKeyEvent(.keyB);
    await tester.sendKeyEvent(.keyC);
    await tester.sendKeyUpEvent(.meta);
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
    await type(tester, '!');
    expect(section.texts, ['See Loop!']);
    expect(linkAt(section, 8), isNull);
    editor.paste(' https://www.example.org/a?b=1 ');
    expect(section.texts, ['See Loop!www.example.org']);
    expect(linkAt(section, 9)?.url, 'https://www.example.org/a?b=1');
    editor.select((para: 0, offset: 0), (para: 0, offset: 3));
    editor.paste('https://example.com');
    expect(section.texts, ['See Loop!www.example.org']);
    expect(linkAt(section, 0)?.url, 'https://example.com');
    editor.select((para: 0, offset: 0), (para: 0, offset: 24));
    editor.paste('https://bücher.de/a');
    editor.paste(r'https://good.com\@evil.com/');
    expect(section.texts, [r'xn--bcher-kva.dehttps://good.com\@evil.com/']);
    expect(linkAt(section, 0)?.url, 'https://bücher.de/a');
    expect(linkAt(section, 20), isNull);
  });

  testWidgets('⌘K links a selection; a click on a link opens it', (
    tester,
  ) async {
    final section = Section([paragraph('Read the plan')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 9), (para: 0, offset: 13));
    await chord(tester, .meta, .keyK);
    expect(find.text('Add link'), findsWidgets);
    await tester.enterText(find.byKey(const Key('link address')), 'plan.dev');
    await tap(tester, find.text('Add link').last);
    expect(linkAt(section, 9)?.url, 'https://plan.dev');
    expect(section.texts, ['Read the plan']);
    await tester.tap(find.textContaining('plan', findRichText: true));
    await tester.pump();
    expect(section.opened, isEmpty, reason: 'the text outside the link');
    final linked = lineField(tester)
        .rectOf(const TextRange(start: 11, end: 12));
    await tester.tapAt(linked!.center);
    await tester.pump();
    expect(section.opened, ['https://plan.dev']);
  });

  testWidgets('hovering a link offers Edit and Copy link', (tester) async {
    final section = Section([
      paragraph(
        'Docs',
        marks: [BridgeMark(kind: .link, url: 'https://a.dev')],
      ),
    ]);
    await section.pump(tester);
    final written = <String>[];
    writeClipboard = (text) async => written.add(text);
    Offset linked() =>
        lineField(tester).rectOf(const TextRange(start: 0, end: 4))!.center;
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(linked());
    await tester.pumpAndSettle();
    expectOne(find.text('https://a.dev'));
    await tap(tester, find.byTooltip('Copy link'));
    expect(written, ['https://a.dev']);
    await mouse.moveTo(linked());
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
    await mouse.moveTo(linked());
    await tester.pumpAndSettle();
    await tap(tester, find.text('Edit'));
    await tap(tester, find.text('Remove link'));
    expect(section.texts, ['Guide']);
    expect(linkAt(section, 0), isNull);
    await mouse.removePointer();
  });

  testWidgets('hovering a link shows the link as it is now, wherever its '
      'Paragraph is', (tester) async {
    BridgeParagraph linked(String url) => paragraph(
      'Docs',
      marks: [BridgeMark(kind: .link, url: url)],
    );
    final section = Section([paragraph('Plan'), linked('https://a.dev')]);
    final editor = await section.pump(tester);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    Future<void> hover(int para) async {
      final start = section.model.marker(para);
      await mouse.moveTo(
        lineField(tester)
            .rectOf(TextRange(start: start, end: start + 4))!
            .center,
      );
      await tester.pumpAndSettle();
    }

    Future<void> leave() async {
      await mouse.moveTo(.zero);
      await tester.pumpAndSettle(const Duration(seconds: 1));
    }

    await hover(1);
    expectOne(find.text('https://a.dev'));
    await leave();
    section.model.load([paragraph('Plan'), linked('https://b.dev')]);
    await tester.pump();
    await hover(1);
    expectOne(find.text('https://b.dev'));
    await leave();
    editor.select((para: 0, offset: 4));
    await tester.sendKeyEvent(.enter);
    await tester.pump();
    await hover(2);
    await tap(tester, find.text('Edit'));
    await tap(tester, find.text('Remove link'));
    expect(section.texts, ['Plan', '', 'Docs']);
    expect(section.model.linksOf(2), isEmpty);
    await mouse.removePointer();
  });

  testWidgets('a link that goes away under the pointer closes its card', (
    tester,
  ) async {
    final section = Section([
      paragraph(
        'Docs',
        marks: [BridgeMark(kind: .link, url: 'https://a.dev')],
      ),
    ]);
    await section.pump(tester);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    final at = lineField(tester)
        .rectOf(const TextRange(start: 0, end: 4))!
        .center;
    await mouse.moveTo(at);
    await tester.pumpAndSettle();
    section.model.load([paragraph('Other')]);
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('https://a.dev'), findsNothing);
    await mouse.removePointer();
  });

  testWidgets('a Section that closes under the pointer on its link raises no '
      'error', (tester) async {
    final section = Section([
      paragraph(
        'Docs',
        marks: [BridgeMark(kind: .link, url: 'https://a.dev')],
      ),
    ]);
    await section.pump(tester);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(
      lineField(tester).rectOf(const TextRange(start: 0, end: 4))!.center,
    );
    await tester.pumpAndSettle();
    expectOne(find.text('https://a.dev'));
    await tester.pumpWidget(const SizedBox());
    await tester.pump(const Duration(seconds: 1));
    expect(tester.takeException(), isNull);
    await mouse.removePointer();
  });

  testWidgets('a click on a checkbox while text is composed stores that text '
      'first and ends the composition', (tester) async {
    final section = Section([paragraph('Plan'), paragraph('Do', style: .todo)]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 4));
    final mac = macOf(tester)..hear();
    await mac.compose('に');
    await mac.compose('にほ');
    await tester.pump();
    expect(section.sent, isEmpty);
    await tester.tapAt(
      lineField(tester).rectOf(const TextRange(start: 7, end: 9))!.centerLeft -
          const Offset(16, 0),
    );
    await tester.pump();
    expect(section.model.paras[1].style, BridgeTextStyle.done);
    expect(
      [for (final edit in section.sent) (edit.kind, edit.at, edit.text)],
      [
        (BridgeSectionEditKind.insert, 5, 'にほ'),
        (BridgeSectionEditKind.style, 7, ''),
      ],
    );
    expect(section.model.field.value.composing.isValid, isFalse);
    mac.hear();
    expect(mac.composing, isFalse);
    await mac.type('!');
    expect(section.texts, ['Planにほ!', 'Do']);
  });

  testWidgets('text still composed is stored before a Block takes the place '
      'of the Paragraphs below', (tester) async {
    final section = Section([paragraph('Plan'), paragraph('Do')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 4));
    final mac = macOf(tester)..hear();
    await mac.compose('に');
    section.model.cut(1);
    await tester.pump();
    expect(section.texts, ['Planに']);
    expect(section.sent.single.text, 'に');
    expect(section.model.field.value.composing.isValid, isFalse);
  });

  testWidgets('a cancelled composition stores nothing', (tester) async {
    final section = Section([paragraph('Plan')]);
    final editor = await section.pump(tester);
    editor.select((para: 0, offset: 4));
    final mac = macOf(tester)..hear();
    await mac.compose('に');
    await mac.compose('');
    await mac.confirm();
    await tester.pump();
    editor.focus.unfocus();
    await tester.pump();
    expect(section.texts, ['Plan']);
    expect(section.sends, 0);
  });

  testWidgets('a right click offers Add link… and Clear formatting', (
    tester,
  ) async {
    final section = Section([
      paragraph('bold', marks: [BridgeMark(kind: .bold)]),
    ]);
    final editor = await section.pump(tester);
    editor.selectAll();
    await tester.tapAt(
      tester.getCenter(find.byType(LineText).first),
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
        final section = Section([paragraph('Plan', style: .bullet)]);
        final editor = await section.pump(tester);
        editor.select((para: 0, offset: 2));
        for (var i = 0; i < 7; i++) {
          await tester.sendKeyEvent(.tab);
        }
        expect(section.model.paras[0].indent, 6, reason: 'six levels at most');
        expect(section.sent.last.kind, BridgeSectionEditKind.indent);
        expect(section.sent.last.level, 6);
        await tester.sendKeyDownEvent(.shiftLeft);
        await tester.sendKeyEvent(.tab);
        await tester.sendKeyUpEvent(.shiftLeft);
        expect(section.model.paras[0].indent, 5);
        expect(section.texts, ['Plan']);
      },
    );

    testWidgets(
      'a click on a toggle’s chevron folds it and a second click opens it',
      (tester) async {
        final section = Section([
          paragraph('Days', style: .toggle),
          paragraph('Monday', indent: 1),
        ]);
        await section.pump(tester);
        expectOne(find.text('▾'));
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        expect(section.model.paras[0].style, BridgeTextStyle.folded);
        expectOne(find.byType(LineText));
        expectOne(find.text('▸'));
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        expect(section.model.paras[0].style, BridgeTextStyle.toggle);
        expect(find.byType(LineText), findsNWidgets(2));
      },
    );

    testWidgets('⌫ after a folded toggle in a folded toggle opens both and '
        'joins the last line inside', (tester) async {
      final section = Section([
        paragraph('Week', style: .folded),
        paragraph('Days', style: .folded, indent: 1),
        paragraph('Monday', indent: 2),
        paragraph('!'),
      ]);
      final editor = await section.pump(tester);
      editor.select((para: 3, offset: 0));
      await tester.sendKeyEvent(.backspace);
      await tester.pump();
      expect(section.texts, ['Week', 'Days', 'Monday!']);
      expect(section.model.hidden, everyElement(isFalse));
      expect(editor.caret, (para: 2, offset: 6));
    });

    testWidgets(
      'a tail click after a collapsed toggle with an empty hidden paragraph types into a visible top-level paragraph',
      (tester) async {
        final section = Section([
          paragraph('Days', style: .toggle),
          paragraph('', indent: 1),
        ]);
        final editor = await section.pump(tester);
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        editor.place(section.model.tail());
        editor.focus.requestFocus();
        await type(tester, 'Next');
        await tester.pump();
        expect(section.texts, ['Days', '', 'Next']);
        expect(section.model.paras.last.indent, 0);
        expect(section.model.hidden.last, isFalse);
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
          paragraph('Days', style: .toggle),
          paragraph('Monday', indent: 1),
        ]);
        final editor = await section.pump(tester);
        await tester.tap(find.byKey(const Key('toggle')));
        await tester.pump();
        editor.place(section.model.tail());
        editor.focus.requestFocus();
        await type(tester, 'Next');
        await tester.pump();
        expect(section.texts, ['Days', 'Monday', 'Next']);
        expect(section.model.paras.last.indent, 0);
        expect(section.model.hidden.last, isFalse);
        expect(editor.caret, (para: 2, offset: 4));
      },
    );
  });

  group('a formula value in a Section', () {
    BridgeParagraph withValue({String after = '', String shown = '1284.5'}) =>
        BridgeParagraph(
          indent: 0,
          id: 'budget',
          style: .paragraph,
          runs: [
            const BridgeRun(text: 'Spent: ', marks: []),
            BridgeRun(
              text: '\u{fffc}',
              marks: [
                BridgeMark(kind: .value, formula: 'SUM(x)', shown: shown),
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
      await tester.sendKeyEvent(.arrowRight);
      expect(editor.caret, (para: 0, offset: 8), reason: 'over the value');
      await tester.sendKeyEvent(.arrowLeft);
      expect(editor.caret, (para: 0, offset: 7), reason: 'back over it');

      editor.select((para: 0, offset: 8));
      await tester.sendKeyEvent(.backspace);
      expect(section.texts, ['Spent:  now']);
      expect(section.sent.single.kind, BridgeSectionEditKind.splice);
      expect(
        (section.sent.single.at, section.sent.single.end),
        (8, 9),
        reason: 'flat offsets count the paragraph marker',
      );
    });

    testWidgets('clearing the formatting keeps the value', (tester) async {
      final section = Section([withValue(after: ' now')]);
      final editor = await section.pump(tester);
      editor
        ..selectAll()
        ..toggle(.bold)
        ..clearMarks();
      final para = section.model.paras.single;
      expect(
        [
          for (final run in para.slice(0, para.text.length).runs)
            for (final mark in run.marks) mark.kind,
        ],
        [BridgeMarkKind.value],
      );
    });
  });
}
