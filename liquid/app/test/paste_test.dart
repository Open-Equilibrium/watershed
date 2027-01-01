import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/paste.dart';

import 'comments_kit.dart' show openComments;
import 'core_kit.dart';
import 'focus_kit.dart' show chord, copied, undo;

void main() {
  final kit = CoreKit();
  var clipboard = const Pasted();

  setUp(() => readClipboard = () async => clipboard);

  List<BridgeBlockKind> kinds() => [for (final view in kit.views) view.kind];

  Future<void> paste(WidgetTester tester, int index, int offset) async {
    await tapAndPump(tester, section(index));
    await place(tester, index, (para: 0, offset: offset));
    await tester.sendKeyDownEvent(.metaLeft);
    await key(tester, .keyV);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
  }

  const md = 'A\n```sh\necho A\n```\nendA';
  Future<void> start(WidgetTester tester) async {
    await kit.show(tester, const [TextPart('LoldR')]);
    await place(tester, 0, (para: 0, offset: 1));
    editorOf(tester, 0).select((para: 0, offset: 1), (para: 0, offset: 4));
    await tester.pump();
  }

  Future<void> press(WidgetTester tester) => chord(tester, .metaLeft, .keyV);

  const code = 'A\n```sh\necho A\n```';
  final next = md.replaceAll('A', 'B');
  for (final (first, second, expected) in [
    (md, 'B', 'LAendABR'),
    (code, 'B', 'LABR'),
    (code, next, 'LABendBR'),
    (null, next, 'LBendBR'),
  ]) {
    testWidgets('the next paste follows the new caret in $expected', (
      tester,
    ) async {
      await start(tester);
      final a = Completer<Pasted>();
      final b = Completer<Pasted>();
      readClipboard = () => a.future;
      await press(tester);
      readClipboard = () => b.future;
      await press(tester);
      if (first == null) kit.core.refuseNext = 1;
      a.complete(Pasted(text: first ?? md));
      if (second == 'B') await tester.pumpAndSettle();
      b.complete(Pasted(text: second));
      await tester.pumpAndSettle();
      expect(kit.core.textsOf(kit.page).join(), expected);
    });
  }

  testWidgets('moving the caret during a Markdown write keeps the new focus', (
    tester,
  ) async {
    await start(tester);
    clipboard = const Pasted(text: md);
    final gate = kit.core.gate = Completer<void>();
    await press(tester);
    await key(tester, .arrowLeft);
    await key(tester, .home);
    expect(editorOf(tester, 0).caret.offset, 0);
    gate.complete();
    await tester.pumpAndSettle();
    expect(editorOf(tester, 0).focus.hasFocus, isTrue);
    expect(editorOf(tester, 0).caret.offset, 0);
  });

  testWidgets('an image pasted between two texts separates them', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('')]);
    await place(tester, 0, (para: 0, offset: 0));
    final a = Completer<Pasted>();
    var n = 0;
    readClipboard = () => switch (++n) {
      1 => a.future,
      2 => Future.value(Pasted(image: .fromList([137, 80]))),
      _ => Future.value(const Pasted(text: 'B')),
    };
    await press(tester);
    await press(tester);
    await press(tester);
    a.complete(const Pasted(text: 'A'));
    await tester.pumpAndSettle();
    expect(kit.core.textsOf(kit.page).join(), 'AB');
    expect(kinds(), [
      BridgeBlockKind.section,
      BridgeBlockKind.media,
      BridgeBlockKind.section,
    ]);
    expect(kit.core.sectionsOf(kit.page).last.join(), 'B');
  });

  testWidgets('returning to the same caret does not revive a pending paste', (
    tester,
  ) async {
    await start(tester);
    final a = Completer<Pasted>();
    var n = 0;
    readClipboard = () =>
        ++n == 1 ? a.future : Future.value(const Pasted(text: 'B'));
    await press(tester);
    await key(tester, .arrowLeft);
    editorOf(tester, 0).select((para: 0, offset: 1), (para: 0, offset: 4));
    await tester.pump();
    await press(tester);
    final before = kit.core.textsOf(kit.page).join();
    a.complete(const Pasted(text: 'A'));
    await tester.pumpAndSettle();
    expect([before, kit.core.textsOf(kit.page).join()], ['LBR', 'LBR']);
  });

  testWidgets(
    'a stalled clipboard read releases the next paste and reports the failure',
    (tester) async {
      await kit.show(tester, const [TextPart('')]);
      await place(tester, 0, (para: 0, offset: 0));
      final notices = <String>[];
      kit.workspace.notify = (_, text, {undo, open, openLabel, until}) =>
          notices.add(text);
      final first = Completer<Pasted>();
      readClipboard = () => first.future;
      await chord(tester, .metaLeft, .keyV);
      readClipboard = () async => const Pasted(text: 'B');
      await chord(tester, .metaLeft, .keyV);
      await tester.pump(const Duration(seconds: 6));
      await tester.pumpAndSettle();
      first.complete(const Pasted(text: 'A'));
      await tester.pumpAndSettle();
      expect(kit.core.textsOf(kit.page), ['B']);
      expect(notices.single, contains('clipboard'));
    },
  );

  for (final blocks in [false, true]) {
    testWidgets('quick pastes keep their order (Blocks $blocks)', (
      tester,
    ) async {
      await kit.show(tester, const [TextPart('')]);
      await tapAndPump(tester, section(0));
      await place(tester, 0, (para: 0, offset: 0));
      final first = Completer<Pasted>();
      var reads = 0;
      Pasted item(String name) => Pasted(
        text: blocks ? '$name\n```sh\necho $name\n```\nend$name' : name,
      );
      readClipboard = () =>
          ++reads == 1 ? first.future : Future.value(item('B'));
      if (blocks) {
        kit.core.gate = Completer();
        first.complete(item('A'));
      }
      await chord(tester, .metaLeft, .keyV);
      await chord(tester, .metaLeft, .keyV);
      if (blocks) {
        kit.core.gate!.complete();
      } else {
        first.complete(item('A'));
      }
      await tester.pumpAndSettle();
      expect(kit.core.textsOf(kit.page).join(), blocks ? 'AendABendB' : 'AB');
      if (blocks) expect(kinds().where((kind) => kind == .code), hasLength(2));
    });
  }

  for (final (text, html) in [
    ('Approved ✅', '<b>Approved</b> <img alt="✅" src="emoji.png">'),
    ('Budget – €50', '<b>Budget</b> &ndash; &euro;50'),
    (
      'first\nsecond',
      '<span style="white-space:pre"><b>first</b>\nsecond</span>',
    ),
    ('Best,\nSam', '<b>Best,</b><span><br></span>Sam'),
    (
      'Files\nfoo.txt\nbar.txt',
      '<b>Files</b><ul><li>foo.txt</li><li>bar.txt</li></ul>',
    ),
  ]) {
    testWidgets('Page paste keeps the copied text of $text', (tester) async {
      await kit.show(tester, const [TextPart('')]);
      clipboard = Pasted(text: text, html: html);
      await paste(tester, 0, 0);
      expect(kit.core.textsOf(kit.page).join('\n'), text);
      if (text == 'Approved ✅') {
        expect(editorOf(tester, 0).model.paras.first.marksAt(2).keys, [
          BridgeMarkKind.bold,
        ]);
      }
    });
  }

  group('the clipboard', () {
    test('files come first, then an image, then code an editor marked', () {
      final png = Uint8List.fromList([137, 80, 78, 71]);
      expect(
        pastedFrom({
          'files': ['/a.pdf'],
          'image': png,
          'text': 'a.pdf',
        }).files,
        ['/a.pdf'],
      );
      expect(pastedFrom({'image': png}).image, png);
      expect(
        pastedFrom({
          'text': 'https://a.dev',
          'html': '<meta charset="utf-8"><a href="https://a.dev">A &amp; B</a>',
        }).linkTitle,
        'A & B',
        reason: 'a browser copies a link with its text',
      );
      expect(
        pastedFrom({'text': 'https://a.dev', 'urlName': 'Safari title'})
            .linkTitle,
        'Safari title',
      );
      expect(
        pastedFrom({
          'text': 'https://a.dev',
          'html': '<a href="https://b.dev">B</a>',
        }).linkTitle,
        isNull,
      );
      expect(
        pastedFrom({'image': png, 'text': 'https://example.com/tram.png'})
            .image,
        png,
        reason: 'a browser copies an image with its address',
      );
      final cells = pastedFrom({
        'image': png,
        'html': '<table><tr><td>12</td></tr></table>',
        'text': '12\t30',
      });
      expect(
        (cells.image, cells.text),
        (null, '12\t30'),
        reason: 'Excel, Word and Keynote put a picture beside copied text',
      );

      final vscode = pastedFrom({
        'vscode': '{"version":1,"mode":"rust"}',
        'html': '<div style="font-family:monospace"><span style="color:red">fn</span> main() {}</div>',
        'text': 'fn main() {}',
      });
      expect((vscode.code, vscode.language), ('fn main() {}', 'rust'));
      expect(
        pastedFrom({'vscode': '{"mode":"shellscript"}', 'text': 'ls'}).language,
        'bash',
      );
      expect(
        pastedFrom({'vscode': '{"mode":"cobol"}', 'text': 'x'}).language,
        '',
        reason: 'a language the picker does not know is plain text',
      );
    });
  });

  testWidgets('Shift paste in a Page reads only plain text', (tester) async {
    await kit.show(tester, const [TextPart('')]);
    clipboard = const Pasted(text: 'Hello', html: '<b>Hello</b>');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async =>
          call.method == 'Clipboard.getData' ? {'text': 'Hello'} : null,
    );
    await place(tester, 0, (para: 0, offset: 0));
    await tester.sendKeyDownEvent(.shiftLeft);
    await chord(tester, .metaLeft, .keyV);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.pumpAndSettle();
    expect(kit.core.textsOf(kit.page), ['Hello']);
    expect(editorOf(tester, 0).model.paras.single.marksAt(2), isEmpty);
  });

  testWidgets('Docs resets bold and keeps marks inside a list item', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('ab', .bullet)]);
    clipboard = const Pasted(
      text: 'one two',
      html:
          '<b style="font-weight:normal" id="docs-internal-guid-x">'
          '<span>one </span><span style="font-weight:700;font-style:italic">two</span></b>',
    );
    await paste(tester, 0, 1);
    final line = editorOf(tester, 0).model.paras.single;
    expect(kit.core.textsOf(kit.page), ['aone twob']);
    expect(line.style, BridgeTextStyle.bullet);
    expect(line.marksAt(2), isEmpty);
    expect(
      line.marksAt(6).keys,
      unorderedEquals([BridgeMarkKind.bold, BridgeMarkKind.italic]),
    );
  });

  for (final (browser, middle) in [
    ('Chromium', 'Fruit\nPear\nMore'),
    ('Firefox', '  * Fruit\n      o Pear\n\n    More\n'),
  ]) {
    testWidgets('a $browser article keeps formatting around a table', (
      tester,
    ) async {
      await kit.show(tester, const [TextPart('')]);
      clipboard = Pasted(
        text: 'News\nRead this\n\n$middle\nKind\tCount\nPear\t2\nRun sort',
        html:
            '<h2>News</h2><p><a href="https://example.org/">Read</a> '
            '<strong>this</strong></p><ul><li>Fruit<ul><li>Pear</li></ul></li></ul>'
            '<blockquote>More</blockquote><table><tbody><tr><th>Kind</th><th>Count</th></tr>'
            '<tr><td>Pear</td><td>2</td></tr></tbody></table><p>Run <code>sort</code></p>',
      );
      await paste(tester, 0, 0);
      final lines = editorOf(tester, 0).model.paras;
      expect(lines.first.style, BridgeTextStyle.heading2);
      expect(
        lines[1].marksAt(1)[BridgeMarkKind.link]?.url,
        'https://example.org/',
      );
      expect(lines[1].marksAt(6).keys, [BridgeMarkKind.bold]);
      expect((lines[3].style, lines[3].indent), (BridgeTextStyle.bullet, 1));
      expect(lines[4].style, BridgeTextStyle.quote);
      expect(lines.skip(5).map((line) => line.text), [
        'Kind\tCount',
        'Pear\t2',
        'Run sort',
      ]);
      expect(lines.last.marksAt(5).keys, [BridgeMarkKind.code]);
    });
  }

  testWidgets('image text comes only from the visible clipboard', (
    tester,
  ) async {
    await kit.show(tester, const [TextPart('')]);
    clipboard = const Pasted(
      text: 'Start\nMap\nEnd',
      html: '<h2>Start</h2><p><img alt="Map"></p><img alt="Hidden"><b>End</b>',
    );
    await paste(tester, 0, 0);
    final lines = editorOf(tester, 0).model.paras;
    expect(lines.map((line) => line.text), ['Start', 'Map', 'End']);
    expect(lines.first.style, BridgeTextStyle.heading2);
    expect(lines.last.marksAt(1).keys, [BridgeMarkKind.bold]);
  });

  testWidgets('a web list cannot add or drop visible words', (tester) async {
    await kit.show(tester, const [TextPart('')]);
    clipboard = const Pasted(
      text: 'Start\nVisible',
      html: '<h2>Start</h2><ul><li>Hidden</li></ul>',
    );
    await paste(tester, 0, 0);
    expect(kit.core.textsOf(kit.page), ['Start', 'Visible']);
  });

  testWidgets('a web article keeps its structure in one Undo', (tester) async {
    await kit.show(tester, const [TextPart('')]);
    clipboard = const Pasted(
      text: 'News\nRead this\nMore',
      html:
          '<h2>News</h2><p>Read <strong>this</strong></p>'
          '<blockquote><p>More</p></blockquote>',
    );
    await paste(tester, 0, 0);
    final lines = editorOf(tester, 0).model.paras;
    expect(lines.map((line) => line.style), [
      BridgeTextStyle.heading2,
      BridgeTextStyle.paragraph,
      BridgeTextStyle.quote,
    ]);
    expect(lines[1].marksAt(6).keys, [BridgeMarkKind.bold]);
    await undo(tester);
    expect(kit.core.textsOf(kit.page), ['']);
  });

  testWidgets('files left out of a paste are told', (tester) async {
    await kit.show(tester, [const TextPart('Open:')]);
    clipboard = pastedFrom({'skipped': 2});
    final told = <String>[];
    kit.workspace.notify = (_, text, {undo, open, openLabel, until}) =>
        told.add(text);
    await paste(tester, 0, 5);
    expect(told.single, contains('2 files'));
    expect(kit.core.textsOf(kit.page), ['Open:']);
  });

  testWidgets('a click during the clipboard read still pastes the code Block', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Shares round:')]);
    final read = Completer<Pasted>();
    readClipboard = () => read.future;
    await tapAndPump(tester, section(0));
    await place(tester, 0, (para: 0, offset: 13));
    await tester.sendKeyDownEvent(.metaLeft);
    await key(tester, .keyV);
    await tester.sendKeyUpEvent(.metaLeft);
    await tapAndPump(tester, find.byKey(const Key('page-title')));
    read.complete(const Pasted(code: 'share()'));
    await tester.pumpAndSettle();
    expect(kinds(), [BridgeBlockKind.section, BridgeBlockKind.code]);
    expect(kit.core.textsOf(kit.page), ['Shares round:']);
  });

  testWidgets('⌘V with copied cells makes a Table, which can be kept as text', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('Open:'), const TextPart('After')]);
    clipboard = const Pasted(text: 'Name\tAmount\nAster\t415\nBirch\t20\n');
    final told = <(String, VoidCallback?)>[];
    kit.workspace.notify = (_, text, {undo, open, openLabel, until}) =>
        told.add((text, open));
    await paste(tester, 0, 5);
    expect(kinds(), [
      BridgeBlockKind.section,
      BridgeBlockKind.database,
      BridgeBlockKind.section,
    ]);
    final table = kit.views[1].block;
    expect(kit.core.database(table).fields.map((it) => (it.name, it.kind)), [
      ('Name', FieldKind.text),
      ('Amount', FieldKind.number),
    ]);
    expect(kit.core.rowsOf(table), hasLength(2));

    final (text, keep) = told.single;
    expect(text, 'Made a Table from 2 rows');
    keep!();
    await tester.pumpAndSettle();
    expect(kinds().toSet(), {BridgeBlockKind.section});
    expect(kit.core.textsOf(kit.page), [
      'Open:',
      'Name\tAmount',
      'Aster\t415',
      'Birch\t20',
      'After',
    ]);
  });

  testWidgets('part of a line goes into the text at the caret as it was, a '
      'whole one becomes a paragraph', (tester) async {
    writeClipboard = (text) async => clipboard = Pasted(text: text);
    Future<void> copy(int from, int to) async {
      final editor = editorOf(tester, 0);
      editor.select((para: 0, offset: from), (para: 0, offset: to));
      await chord(tester, .metaLeft, .keyC);
    }

    for (final (offset, text) in [
      (0, ' dreieins zwei drei'),
      (4, 'eins drei zwei drei'),
      (14, 'eins zwei drei drei'),
    ]) {
      await kit.show(tester, const [TextPart('eins zwei drei', .heading1)]);
      await place(tester, 0, (para: 0, offset: 10));
      final editor = editorOf(tester, 0);
      editor.select((para: 0, offset: 10), (para: 0, offset: 14));
      await chord(tester, .metaLeft, .keyB);
      await copy(9, 14);
      expect(clipboard.text, ' **drei**');
      await paste(tester, 0, offset);
      expect(kit.core.textsOf(kit.page), [text]);
      expect(editor.caret, (para: 0, offset: offset + 5));
      expect(editor.model.paras.single.style, BridgeTextStyle.heading1);
      expect(editor.model.paras.single.marksAt(offset + 2).keys, [
        BridgeMarkKind.bold,
      ]);
    }
    await copy(0, 19);
    await paste(tester, 0, 0);
    expect(kit.core.textsOf(kit.page), hasLength(2));
  });

  Future<void> copyMention(WidgetTester tester, {int? change}) async {
    writeClipboard = (text) async =>
        clipboard = Pasted(text: text, change: change);
    await kit.show(tester, const [TextPart('A Due '), TextPart('Qz')]);
    await place(tester, 0, (para: 0, offset: 6));
    await typeIn(tester, '@2027-01-01');
    await key(tester, .enter);
    final editor = editorOf(tester, 0);
    editor.select((para: 0, offset: 2), editor.caret);
    await chord(tester, .metaLeft, .keyC);
    expect(clipboard.text, 'Due 2027-01-01');
  }

  testWidgets('a part with a mention pastes inline and undoes as one', (
    tester,
  ) async {
    await copyMention(tester, change: 1);
    await paste(tester, 1, 1);
    expect(kit.core.textsOf(kit.page).last, 'QDue \uFFFCz');
    expect(
      editorOf(
        tester,
        1,
      ).model.paras.single.marksAt(5)[BridgeMarkKind.mention]?.url,
      'date:2027-01-01',
    );
    await undo(tester);
    expect(kit.core.textsOf(kit.page), ['A Due \uFFFC', 'Qz']);
    clipboard = Pasted(text: clipboard.text, change: 2);
    await paste(tester, 1, 1);
    expect(kit.core.textsOf(kit.page).last, 'QDue 2027-01-01z');
  });

  testWidgets('a comment copied over a matching mention pastes as text', (
    tester,
  ) async {
    await copyMention(tester);
    final id = kit
        .change(mutation(.addComment, page: kit.page, text: clipboard.text!))
        .comment!;
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(ValueKey('comment menu $id')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const Key('copy comment')));
    await tester.pumpAndSettle();
    await paste(tester, 1, 1);
    expect(kit.core.textsOf(kit.page).last, 'QDue 2027-01-01z');
  });

  testWidgets('a selection copied from a comment replaces a matching mention', (
    tester,
  ) async {
    await copyMention(tester);
    await openComments(tester);
    final field = find.descendant(
      of: find.byKey(const Key('write comment')),
      matching: find.byType(TextField),
    );
    await tester.enterText(field, 'See Due 2027-01-01 here');
    tester.widget<TextField>(field).controller!.selection = const TextSelection(
      baseOffset: 4,
      extentOffset: 18,
    );
    await tester.pump();
    final text = await copied(tester, () => chord(tester, .metaLeft, .keyC));
    expect(text, clipboard.text);
    clipboard = Pasted(text: text);
    await paste(tester, 1, 1);
    expect(kit.core.textsOf(kit.page).last, 'QDue 2027-01-01z');
  }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));

  testWidgets('Blocks copied after a part of a line paste as themselves', (
    tester,
  ) async {
    writeClipboard = (text) async => clipboard = Pasted(text: text);
    await kit.show(tester, const [
      TextPart('alpha beta'),
      TextPart('second'),
      TextPart('third'),
      TextPart('end'),
    ]);
    await place(tester, 0, (para: 0, offset: 0));
    editorOf(tester, 0).select((para: 0, offset: 0), (para: 0, offset: 5));
    await chord(tester, .metaLeft, .keyC);
    expect(clipboard.text, 'alpha');
    await place(tester, 1, (para: 0, offset: 6));
    await chord(tester, .shiftLeft, .arrowDown);
    await chord(tester, .metaLeft, .keyC);
    await key(tester, .escape);
    await paste(tester, 3, 3);
    expect(
      kit.core.textsOf(kit.page).join(' '),
      'alpha beta second third endsecond third ',
    );
  });

  testWidgets('one Undo takes back a whole paste, and spaces of two formats '
      'can be cut', (tester) async {
    writeClipboard = (text) async => clipboard = Pasted(text: text);
    final words = 'word ' * 24;
    await kit.show(tester, [
      TextPart('${words}bold tail'),
      const TextPart('Q'),
    ]);
    await place(tester, 0, (para: 0, offset: 0));
    final editor = editorOf(tester, 0);
    void select(int from, int to) =>
        editor.select((para: 0, offset: from), (para: 0, offset: to));
    select(words.length - 1, words.length + 4);
    await chord(tester, .metaLeft, .keyB);
    select(0, words.length + 6);
    await chord(tester, .metaLeft, .keyC);
    for (final text in [clipboard.text!, 'one\n\ntwo\n\nthree']) {
      clipboard = Pasted(text: text);
      await paste(tester, 1, 1);
      expect(kit.core.textsOf(kit.page)[1], isNot('Q'));
      await undo(tester);
      expect(kit.core.textsOf(kit.page).sublist(1), ['Q']);
    }
    await kit.show(tester, const [TextPart('a    b')]);
    await place(tester, 0, (para: 0, offset: 0));
    final spaced = editorOf(tester, 0);
    spaced.select((para: 0, offset: 1), (para: 0, offset: 3));
    await chord(tester, .metaLeft, .keyB);
    spaced.select((para: 0, offset: 1), (para: 0, offset: 5));
    await chord(tester, .metaLeft, .keyX);
    expect(kit.core.textsOf(kit.page), ['ab']);
  });
}
