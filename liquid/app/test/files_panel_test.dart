import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/file_breadcrumbs.dart';
import 'package:liquid/src/agent/file_editor.dart';
import 'package:liquid/src/agent/file_find.dart';
import 'package:liquid/src/agent/file_selection.dart';
import 'package:liquid/src/agent/file_table.dart';
import 'package:liquid/src/agent/file_tree.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/media_page.dart';
import 'package:liquid/src/agent/sealed_page.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/diff/review_comment_views.dart';
import 'package:liquid/src/editing/lines.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/files.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/backend.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

import 'fake_backend.dart';
import 'file_clipboard.dart';
import 'focus_kit.dart';

Future<void> _pump(
  WidgetTester tester,
  FakeSession session,
  FilesController files, {
  ValueChanged<String>? onSaved,
  ValueChanged<String>? onError,
  bool local = true,
  HostBackend? localHost,
  ValueChanged<String>? onAddToChat,
  ValueNotifier<List<BridgeReviewComment>>? comments,
  FocusNode? contentFocus,
  Widget? beside,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(.light),
      home: Scaffold(
        body: Row(
          children: [
            SizedBox(
              width: 600,
              height: 600,
              child: FilesPanel(
                session: session,
                files: files,
                onSaved: onSaved ?? (_) {},
                onError: onError ?? (_) {},
                local: local,
                localHost: localHost,
                onAddToChat: onAddToChat,
                comments: comments,
                contentFocus: contentFocus,
                project: 'acme',
              ),
            ),
            ?beside,
          ],
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

ScrollPosition downIn(WidgetTester tester) => tester
    .stateList<ScrollableState>(
      find.descendant(
        of: find.byType(FileEditor),
        matching: find.byType(Scrollable),
      ),
    )
    .map((scrollable) => scrollable.position)
    .firstWhere((position) => position.axis == .vertical);

Future<void> tapText(WidgetTester tester) => tester.tapAt(
  linesIn(tester, find.byKey(const Key('file editor'))).rectAt(0)!.center,
);

String shownIn(WidgetTester tester) =>
    codeIn(tester, find.byKey(const Key('file editor'))).text;

Future<void> edit(WidgetTester tester, String text) async {
  await enterCode(tester, find.byKey(const Key('file editor')), text);
  await tester.pump(const Duration(milliseconds: 600));
}

Future<void> rightClick(WidgetTester tester, Finder target) async {
  await tester.tap(target, buttons: kSecondaryButton);
  await tester.pumpAndSettle();
}

class _Reads() extends FileFind {
  List<String> texts = const [];

  @override
  void read(List<String> texts) {
    this.texts = texts;
    super.read(texts);
  }
}

void main() {
  setUp(() {
    renderTable.value = true;
    ChatMarkdown.read = (text) => plainMarkdown(text, true);
    ChatMarkdown.tasks = plainMarkdownTasks;
  });

  testWidgets(
    'the Files tab lists the top folder, opens a folder on a tap and shows '
    'the file tapped',
    (tester) async {
      final session = FakeSession()
        ..files.addAll({
          'README.md': '# Notes\n',
          'lib/main.dart': 'void main() {}\n',
        });
      final files = FilesController();
      await _pump(tester, session, files);
      expectOne(find.text('lib'));
      expectOne(find.text('README.md'));
      expectNone(find.text('main.dart'));

      await tap(tester, find.text('lib'));
      expectOne(find.text('main.dart'));
      expect(session.calls, contains('list files lib'));

      await tap(tester, find.text('main.dart'));
      expect(files.path, 'lib/main.dart');
      expect(session.calls, contains('read file lib/main.dart'));
      expect(shownIn(tester), contains('void main() {}'));
    },
  );

  testWidgets('a file in the tree is revealed only on this Mac and dragged as '
      'its mention', (tester) async {
    final session = FakeSession()..files['README.md'] = '# Notes\n';
    String? dropped;
    await _pump(
      tester,
      session,
      FilesController(),
      beside: DragTarget<FileMention>(
        onAcceptWithDetails: (details) => dropped = details.data.text,
        builder: (context, _, _) =>
            const SizedBox(key: Key('drop'), width: 100, height: 100),
      ),
    );
    await rightClick(tester, find.text('README.md'));
    await tap(tester, find.text('Reveal in Finder'));
    expect(session.calls.last, 'open path README.md file-manager reveal');
    await tester.drag(
      find.text('README.md'),
      tester.getCenter(find.byKey(const Key('drop'))) -
          tester.getCenter(find.text('README.md')),
    );
    await tester.pumpAndSettle();
    expect(dropped, '@README.md');

    await _pump(tester, session, FilesController(), local: false);
    await rightClick(tester, find.text('README.md'));
    expectOne(find.text('Copy path'));
    expectNone(find.text('Reveal in Finder'));
  });

  testWidgets(
    'Save file writes the file to Downloads and reports where it went',
    (tester) async {
      final session = FakeSession()..files['README.md'] = '# Notes\n';
      final files = FilesController();
      String? saved;
      await _pump(tester, session, files, onSaved: (path) => saved = path);
      files.open('README.md');
      await tester.pumpAndSettle();
      await tap(tester, find.byTooltip('Save file'));
      expect(session.calls, contains('save file README.md'));
      expect(saved, '/Downloads/README.md');
    },
  );

  test('a mention is added to the end of the composer after a space', () {
    expect(withMention('', '@a.md'), '@a.md ');
    expect(withMention('Look at', '@a.md'), 'Look at @a.md ');
    expect(withMention('Look at ', '@a.md'), 'Look at @a.md ');
  });

  testWidgets('the menu reads the folder and editors of the thread shown', (
    tester,
  ) async {
    final copied = recordClipboard(tester);
    final remote = FakeSession()..files['README.md'] = '# Notes\n';
    final local = FakeSession(id: 'thread-2')
      ..files['README.md'] = '# Notes\n'
      ..editorList = const ['vscode']
      ..fileShellValue = const BridgeFileShell(
        folder: '/work/other',
        reveal: 'finder',
        remoteTargets: [],
      );
    final files = FilesController();
    await _pump(tester, remote, files, local: false);
    await rightClick(tester, find.text('README.md'));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    await _pump(tester, local, files);
    await tester.pumpAndSettle();
    await rightClick(tester, find.text('README.md'));
    expectOne(find.text('Open with'));
    await tap(tester, find.text('Copy path'));
    expect(copied, ['/work/other/README.md']);
  });

  testWidgets('files picked with Shift or Command drag as one set of '
      'mentions, and the pick clears after the drop', (tester) async {
    final session = FakeSession()
      ..files.addAll({'a.md': 'a', 'b.md': 'b', 'c.md': 'c', 'd.md': 'd'});
    final dropped = <String>[];
    await _pump(
      tester,
      session,
      FilesController(),
      beside: DragTarget<FileMention>(
        onAcceptWithDetails: (details) => dropped.add(details.data.text),
        builder: (context, _, _) =>
            const SizedBox(key: Key('drop'), width: 100, height: 100),
      ),
    );
    Future<void> pick(String name, LogicalKeyboardKey key) async {
      await tester.sendKeyDownEvent(key);
      await tester.tap(find.text(name));
      await tester.sendKeyUpEvent(key);
      await tester.pumpAndSettle();
    }

    Future<void> dragFrom(String name) async {
      await tester.drag(
        find.text(name),
        tester.getCenter(find.byKey(const Key('drop'))) -
            tester.getCenter(find.text(name)),
      );
      await tester.pumpAndSettle();
    }

    await tap(tester, find.text('a.md'));
    await pick('c.md', .shiftLeft);
    await pick('b.md', .metaLeft);
    await dragFrom('c.md');
    await dragFrom('c.md');
    await dragFrom('d.md');
    expect(dropped, ['@a.md @c.md', '@c.md', '@d.md']);
  });

  testWidgets(
    'typing in a code file saves it half a second after the last key, as '
    'T3 does',
    (tester) async {
      final session = FakeSession()
        ..files['lib/main.dart'] = 'void main() {}\n';
      final errors = <String>[];
      final files = FilesController();
      await _pump(tester, session, files, onError: errors.add);
      files.open('lib/main.dart');
      await tester.pumpAndSettle();
      await enterCode(
        tester,
        find.byKey(const Key('file editor')),
        'void main() { run(); }\n',
      );
      await tester.pump(const Duration(milliseconds: 400));
      expectOne(find.byKey(const Key('file unsaved')));
      expect(session.calls, isNot(contains('write file lib/main.dart')));
      await tester.pump(const Duration(milliseconds: 200));
      await tester.pumpAndSettle();
      expect(session.calls, contains('write file lib/main.dart'));
      expect(session.files['lib/main.dart'], 'void main() { run(); }\n');
      expectNone(find.byKey(const Key('file unsaved')));

      session.writeError = StateError('refused');
      await edit(tester, 'broken');
      await tester.pumpAndSettle();
      expect(errors, ['Could not save file. Please try again.']);
      expectOne(find.byKey(const Key('file unsaved')));
      expect(session.files['lib/main.dart'], 'void main() { run(); }\n');

      session.writeError = null;
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      expect(session.files['lib/main.dart'], 'broken');
    },
  );

  testWidgets('Copy contents copies the text as edited', (tester) async {
    final copied = recordClipboard(tester);
    final session = FakeSession()..files['a.dart'] = 'a\n';
    await _pump(tester, session, FilesController()..open('a.dart'));
    await enterCode(tester, find.byKey(const Key('file editor')), 'b\n');
    await tester.pump();
    await tap(tester, find.byTooltip('Copy contents'));
    await tester.pump(const Duration(seconds: 2));
    expect(copied, ['b\n']);
  });

  testWidgets('Markdown ticks a task where it is rendered and edits its '
      'source after Show markdown source', (tester) async {
    final session = FakeSession()
      ..files['todo.md'] = '# Plan\n\n- [ ] ship\n- [x] test\n';
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('todo.md');
    await tester.pumpAndSettle();
    expectNone(find.byKey(const Key('file editor')));
    final slow = Completer<void>();
    session.gates['write'] = slow;
    await tester.tap(find.byKey(const ValueKey('task 0')));
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('task 1')));
    await tester.pump();
    slow.complete();
    await tester.pumpAndSettle();
    expect(session.files['todo.md'], '# Plan\n\n- [x] ship\n- [ ] test\n');

    await tap(tester, find.byTooltip('Show markdown source'));
    await enterCode(
      tester,
      find.byKey(const Key('file editor')),
      '# Plan\n\n- [ ] ship\n',
    );
    await tap(tester, find.byTooltip('Show rendered markdown'));
    expect(session.files['todo.md'], '# Plan\n\n- [ ] ship\n');
    expectOne(find.byKey(const ValueKey('task 0')));
    expectNone(find.text('test'));

    session.files['todo.md'] = '# Plan\n\n- [ ] ship\n- [ ] later\n';
    await tap(tester, find.byKey(const ValueKey('task 0')));
    expect(session.files['todo.md'], '# Plan\n\n- [ ] ship\n- [ ] later\n');
    expectOne(find.text('later'));
  });

  testWidgets('every switch between edited files saves the edit first', (
    tester,
  ) async {
    final session = FakeSession()
      ..files.addAll({'a.dart': 'a\n', 'b.dart': 'b\n'});
    final files = FilesController();
    await _pump(tester, session, files);
    for (final (path, next) in [
      ('a.dart', 'b.dart'),
      ('b.dart', 'a.dart'),
      ('a.dart', 'b.dart'),
    ]) {
      files.open(path);
      await tester.pumpAndSettle();
      await enterCode(tester, find.byKey(const Key('file editor')), '$path!\n');
      files.open(next);
      await tester.pumpAndSettle();
      expect(session.files[path], '$path!\n', reason: path);
      expect(
        session.calls.lastIndexOf('write file $path'),
        lessThan(session.calls.lastIndexOf('read file $next')),
        reason: path,
      );
    }
  });

  testWidgets(
    'a file changed on disk keeps later typing across tabs and threads',
    (tester) async {
      final session = FakeSession()..files['a.dart'] = 'a\n';
      final files = await _open(tester, session, 'a.dart');
      session.files['a.dart'] = 'agent\n';
      final slow = session.gates['read'] = Completer<void>();
      await edit(tester, 'X\n');
      await edit(tester, 'XY\n');
      slow.complete();
      await tester.pumpAndSettle();
      expect(shownIn(tester), 'XY\n');
      expectOne(find.text('Compare'));
      expectOne(find.byKey(const Key('file unsaved')));
      session.calls.clear();
      session.files['a.dart'] = 'again\n';
      await edit(tester, 'mine\n');
      expect(session.calls, isNot(contains('write file a.dart')));
      expect(session.files['a.dart'], 'again\n');
      files.browse();
      await tester.pumpAndSettle();
      expect(
        (await files.saveEdits(const Duration(seconds: 1))).single.text,
        'mine\n',
      );
      final other = FakeSession(id: 'other')..files['a.dart'] = 'other';
      await _pump(tester, other, FilesController()..open('a.dart'));
      expect(shownIn(tester), 'other');
      await _pump(tester, session, files..open('a.dart'));
      expect(shownIn(tester), 'mine\n');
      await tap(tester, find.text('Compare'));
      expectOne(find.text('− On disk'));
      await tap(tester, find.text('Back'));
      await enterCode(tester, find.byKey(const Key('file editor')), 'more\n');
      await tap(tester, find.text('Compare'));
      session.files['a.dart'] = 'later\n';
      await tap(tester, find.text('Keep mine'));
      expect(session.files['a.dart'], 'more\n');
      expectNone(find.byKey(const Key('file unsaved')));
      session.files['a.dart'] = 'next\n';
      await edit(tester, 'again\n');
      await tester.pumpAndSettle();
      await tap(tester, find.text('Compare'));
      await tap(tester, find.text('Discard mine'));
      expect(shownIn(tester), 'next\n');
      await edit(tester, 'saved\n');
      expect(session.files['a.dart'], 'saved\n');
    },
  );

  testWidgets(
    'a refused write and a deletion preserve the draft until a choice',
    (tester) async {
      final session = FakeSession()..files['a.dart'] = 'first';
      final files = await _open(tester, session, 'a.dart');
      final slow = session.gates['write'] = Completer<void>();
      await edit(tester, 'mine');
      session.files['a.dart'] = 'outside';
      slow.complete();
      await tester.pumpAndSettle();
      expect(session.files['a.dart'], 'outside');
      expect(shownIn(tester), 'mine');
      await tap(tester, find.text('Compare'));
      await tap(tester, find.text('Discard mine'));
      session.files.remove('a.dart');
      await edit(tester, 'restore');
      await tester.pumpAndSettle();
      expectOne(find.text('This file was deleted'));
      files.browse();
      await tester.pumpAndSettle();
      files.open('a.dart');
      await tester.pumpAndSettle();
      expect(shownIn(tester), 'restore');
      await tap(tester, find.text('Keep mine'));
      expect(session.files['a.dart'], 'restore');
    },
  );

  testWidgets(
    'a file recreated after deletion needs comparison before replacement',
    (tester) async {
      final session = FakeSession()..files['a.dart'] = 'first';
      await _open(tester, session, 'a.dart');
      session.files.remove('a.dart');
      await edit(tester, 'mine');
      await tester.pumpAndSettle();
      session.files['a.dart'] = 'returned';
      session.truncatedFiles.add('a.dart');
      await tap(tester, find.text('Keep mine'));
      expect(session.files['a.dart'], 'returned');
      expectOne(find.textContaining('first part'));
      await tap(tester, find.text('Back'));
      expect(shownIn(tester), 'mine');
    },
  );

  testWidgets('undo survives the comparison and keeping mine', (tester) async {
    final session = FakeSession()..files['a.dart'] = 'first';
    await _open(tester, session, 'a.dart');
    final field = find.byKey(const Key('file editor'));
    void undo() => Actions.invoke(
      tester.element(
        find.descendant(of: field, matching: find.byType(Focus)).last,
      ),
      const UndoTextIntent(.keyboard),
    );
    await edit(tester, 'one');
    session.files['a.dart'] = 'agent';
    await edit(tester, 'two');
    await tap(tester, find.text('Compare'));
    await tap(tester, find.text('Back'));
    undo();
    expect(shownIn(tester), 'one');
    await tap(tester, find.text('Compare'));
    await tap(tester, find.text('Keep mine'));
    expect(session.files['a.dart'], 'one');
    undo();
    expect(shownIn(tester), 'first');
  });

  testWidgets('a write that arrived without an answer is saved, and the draft '
      'of a file that cannot be read comes back', (tester) async {
    final session = FakeSession()..files['a.dart'] = 'first';
    final files = await _open(tester, session, 'a.dart');
    session.files['a.dart'] = 'mine';
    session.failures['write'] = StateError('no answer');
    await edit(tester, 'mine');
    await tester.pumpAndSettle();
    expectNone(find.text('Compare'));
    expect(files.edits, isEmpty);
    session.writeError = StateError('binary');
    await edit(tester, 'more');
    files.browse();
    await tester.pumpAndSettle();
    session.failures['read'] = StateError('binary');
    files.open('a.dart');
    await tester.pumpAndSettle();
    expect(shownIn(tester), 'more');
    expectNone(find.text('Compare'));
  });

  testWidgets(
    'returning to earlier text keeps the last draft if a queued write fails',
    (tester) async {
      final session = FakeSession()..files['a.dart'] = 'base';
      final files = await _open(tester, session, 'a.dart');
      final first = session.gates['write'] = Completer<void>();
      await edit(tester, 'mine');
      final next = session.gates['write'] = Completer<void>();
      await edit(tester, 'other');
      await edit(tester, 'mine');
      first.complete();
      await tester.pumpAndSettle();
      session.files['a.dart'] = 'outside';
      next.complete();
      await tester.pumpAndSettle();
      expect(
        (await files.saveEdits(const Duration(seconds: 1))).single.text,
        'mine',
      );
      expectOne(find.text('Compare'));
    },
  );

  testWidgets('opening the open file at a line scrolls the editor there', (
    tester,
  ) async {
    final session = FakeSession()..files['long.dart'] = 'line\n' * 200;
    final files = await _open(tester, session, 'long.dart');
    files.open('long.dart', line: 120);
    await tester.pumpAndSettle();
    expect(downIn(tester).pixels, greaterThan(0));
  });

  testWidgets('with larger text a file opens at the line asked for', (
    tester,
  ) async {
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final session = FakeSession()..files['a.dart'] = 'line\n' * 200;
    await _open(tester, session, 'a.dart', line: 120);
    const top = 119 * 2 * WsMetrics.lhMono;
    expect(downIn(tester).pixels, moreOrLessEquals(top, epsilon: 1));
  });

  testWidgets('an edit pending when the thread changes is saved to its own '
      'thread', (tester) async {
    final first = FakeSession()..files['a.dart'] = 'a\n';
    final second = FakeSession(id: 'thread-2')..files['a.dart'] = 'a\n';
    final files = FilesController();
    await _pump(tester, first, files);
    files.open('a.dart');
    await tester.pumpAndSettle();
    await enterCode(tester, find.byKey(const Key('file editor')), 'mine\n');
    await _pump(tester, second, files);
    await tester.pump(const Duration(milliseconds: 600));
    await tester.pumpAndSettle();
    expect(first.files['a.dart'], 'mine\n');
    expect(second.calls, isNot(contains('write file a.dart')));
    expect(second.calls, contains('read file a.dart'));
  });

  testWidgets('a read-only or cut-off file cannot be edited', (tester) async {
    final session = FakeSession()
      ..files.addAll({'locked.txt': 'x\n', 'big.log': 'y\n'})
      ..readOnlyFiles.add('locked.txt')
      ..truncatedFiles.add('big.log');
    final files = FilesController();
    await _pump(tester, session, files);
    for (final path in ['locked.txt', 'big.log']) {
      files.open(path);
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('file editor')), findsNothing, reason: path);
    }
  });

  testWidgets('a PDF file is drawn page by page', (tester) async {
    final page = (await tester.runAsync(() {
      final drawn = Completer<ui.Image>();
      ui.decodeImageFromPixels(
        .fromList(.filled(4 * 4, 255)),
        2,
        2,
        .rgba8888,
        drawn.complete,
      );
      return drawn.future;
    }))!;
    PdfPages.opener = (_) async => PdfPages(
      [const Size(595, 842), const Size(595, 842)],
      (index, width) async => page,
      () async {},
    );
    final session = FakeSession()
      ..assets['Rental.pdf'] = FileAsset(
        mimeType: 'application/pdf',
        bytes: .fromList('%PDF-1.4'.codeUnits),
      );
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('Rental.pdf');
    await tester.pumpAndSettle();
    expect(find.byKey(const Key('file pdf page')), findsNWidgets(2));
  });

  testWidgets('the path leads to every folder and lists what is in one', (
    tester,
  ) async {
    final session = FakeSession()
      ..files.addAll({
        'lib/src/a.dart': 'a\n',
        'lib/src/b.dart': 'b\n',
        'lib/main.dart': 'main\n',
      });
    final files = FilesController()..open('lib/src/a.dart');
    await _pump(tester, session, files);

    await tap(tester, find.bySemanticsLabel('Browse lib'));
    final menu = find.byType(Menu);
    Finder row(String text) =>
        find.descendant(of: menu, matching: find.text(text));
    expectOne(row('main.dart'));
    await tap(tester, row('src'));
    expectOne(row('Back to lib'));
    await tap(tester, row('b.dart'));
    expect(files.path, 'lib/src/b.dart');

    await tap(
      tester,
      find.descendant(
        of: find.byType(FileBreadcrumbs),
        matching: find.text('lib'),
      ),
    );
    expect(files.path, isNull);
    expectOne(find.text('main.dart'));
  });

  testWidgets('every folder opens and closes at once', (tester) async {
    final session = FakeSession()
      ..files.addAll({'a/b/deep.txt': '1', 'c/flat.txt': '2'});
    await _pump(tester, session, FilesController());
    await tap(tester, find.byTooltip('Expand all folders'));
    expectOne(find.text('deep.txt'));
    expectOne(find.text('flat.txt'));
    await tap(tester, find.byTooltip('Collapse all folders'));
    expectNone(find.text('b'));

    session.files['new.txt'] = '3';
    await tap(tester, find.byTooltip('Refresh workspace files'));
    expectOne(find.text('new.txt'));
  });

  testWidgets('a file copies whole and wraps its long lines on demand', (
    tester,
  ) async {
    final copied = recordClipboard(tester);
    final session = FakeSession()
      ..files['notes.txt'] = '${'word ' * 80}\nsecond\n';
    await _pump(tester, session, FilesController()..open('notes.txt'));
    await tap(tester, find.byTooltip('Copy contents'));
    expect(copied, [session.files['notes.txt']]);
    expectOne(find.byTooltip('Copied'));
    await tester.pump(const Duration(seconds: 3));
    expectOne(find.byTooltip('Copy contents'));

    final editor = find.byKey(const Key('file editor'));
    Rect first() => linesIn(tester, editor).rectOfLines(0, 0);
    double second() => tester
        .getTopLeft(
          find.descendant(
            of: find.byType(FileEditor),
            matching: find.text('2'),
          ),
        )
        .dy;
    final flat = first();
    expect(flat.height, WsMetrics.lhMono);
    final flatSecond = second();
    await tap(tester, find.byTooltip('Enable word wrap'));
    expect(first().height, greaterThan(flat.height));
    expect(second() - flatSecond, first().height - flat.height);
    expect(first().width, lessThanOrEqualTo(tester.getSize(editor).width));
  });

  testWidgets('Find in file steps through the matches of code and of rendered '
      'Markdown', (tester) async {
    final session = FakeSession()
      ..files.addAll({
        'a.txt': [
          for (var line = 0; line < 300; line++)
            line % 100 == 0 ? 'Needle' : 'hay',
        ].join('\n'),
        'b.md': 'one needle\n\ntwo needles\n',
      });
    final focus = FocusNode();
    addTearDown(focus.dispose);
    final files = FilesController()..open('a.txt');
    await _pump(tester, session, files, contentFocus: focus);
    Future<void> openFind() async {
      focus.requestFocus();
      await tester.pump();
      await tester.sendKeyDownEvent(.metaLeft);
      await tester.sendKeyEvent(.keyF);
      await tester.sendKeyUpEvent(.metaLeft);
      await tester.pumpAndSettle();
    }

    final field = find.byKey(const Key('document find field'));
    await openFind();
    await tester.enterText(field, 'needle');
    await tester.pumpAndSettle();
    expectOne(find.text('1/3'));
    final view = downIn(tester);
    expect(view.pixels, 0);
    await tap(tester, find.byTooltip('Next match'));
    expectOne(find.text('2/3'));
    expect(view.pixels, greaterThan(0));
    await tap(tester, find.byTooltip('Previous match'));
    await tap(tester, find.byTooltip('Previous match'));
    expectOne(find.text('3/3'));
    await tap(tester, find.byTooltip('Close find'));
    expectNone(field);

    files.open('b.md');
    await tester.pumpAndSettle();
    await openFind();
    await tester.enterText(field, 'needle');
    await tester.pumpAndSettle();
    expectOne(find.text('1/2'));
    await tester.enterText(field, 'absent');
    await tester.pumpAndSettle();
    expectOne(find.text('0/0'));
  });

  testWidgets('a CSV file shows as a table with its source one press away', (
    tester,
  ) async {
    final session = FakeSession()
      ..files['sales.csv'] = 'City,Sold\nLinz,1204\n"Graz, West",7\n';
    final files = FilesController();
    await _pump(tester, session, files);
    files.open('sales.csv');
    await tester.pumpAndSettle();
    expectOne(find.text('2 rows · 2 columns'));
    expectOne(find.text('City'));
    expectOne(find.text('Graz, West'));
    expectNone(find.byType(FileEditor));
    expectNone(find.byTooltip('Enable word wrap'));

    await tap(tester, find.byTooltip('Show source'));
    await edit(tester, 'City,Sold\nWien,3\n');
    expect(session.files['sales.csv'], 'City,Sold\nWien,3\n');
    await tap(tester, find.byTooltip('Show table'));
    expectOne(find.text('Wien'));
    expectOne(find.text('1 row · 2 columns'));

    files.open('sales.csv', line: 2);
    await tester.pumpAndSettle();
    expectOne(find.byType(FileEditor));
    await tap(tester, find.byTooltip('Show table'));
    expectOne(find.text('1 row · 2 columns'));
  });

  testWidgets('Find in file steps through the cells of a long table', (
    tester,
  ) async {
    final session = FakeSession()
      ..files['log.tsv'] = [
        'Id\tEvent',
        for (var row = 1; row <= 400; row++)
          row.isOdd ? '$row' : '$row\t${row % 200 == 0 ? 'needle' : 'hay'}',
      ].join('\n');
    final focus = FocusNode();
    addTearDown(focus.dispose);
    await _pump(
      tester,
      session,
      FilesController()..open('log.tsv'),
      contentFocus: focus,
    );
    expectOne(find.text('400 rows · 2 columns'));
    expectNone(find.text('needle'));
    focus.requestFocus();
    await tester.pump();
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyF);
    await tester.sendKeyUpEvent(.metaLeft);
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const Key('document find field')),
      'needle',
    );
    await tester.pumpAndSettle();
    expectOne(find.text('1/2'));
    final cell = find.descendant(
      of: find.byKey(const Key('table rows')),
      matching: find.text('needle'),
    );
    expectOne(cell);
    await tap(tester, find.byTooltip('Next match'));
    expectOne(cell);
    expectOne(find.text('Event'));
  });

  testWidgets('a table finds only in the cells its rows have', (tester) async {
    final reads = _Reads();
    addTearDown(reads.dispose);
    await tester.pumpWidget(
      MaterialApp(
        theme: liquidTheme(.light),
        home: Scaffold(
          body: FileTable(
            name: 'a.csv',
            text: 'a,b,c\n1\n2,x\n',
            delimiter: ',',
            find: reads,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(reads.texts, ['a', 'b', 'c', '1', '2', 'x']);
  });

  group('a media file', () {
    late List<({String document, String label, VoidCallback fail})> pages;
    setUp(() {
      pages = [];
      final view = SealedPage.view;
      SealedPage.view = (document, label, onFailure) {
        pages.add((document: document, label: label, fail: onFailure));
        return const SizedBox.expand();
      };
      addTearDown(() => SealedPage.view = view);
    });

    Future<FakeSession> show(
      WidgetTester tester,
      String path, [
      Uint8List? bytes,
    ]) async {
      final session = FakeSession()
        ..assets[path] = FileAsset(
          mimeType: 'application/octet-stream',
          bytes: bytes ?? utf8.encode('tone'),
        );
      await _pump(tester, session, FilesController()..open(path));
      expect(session.calls, contains('read asset $path'));
      return session;
    }

    testWidgets('that cannot be played says so', (tester) async {
      await show(tester, 'tone.opus');
      pages.last.fail();
      await tester.pumpAndSettle();
      expectOne(find.text('Unable to load audio.'));
    });

    testWidgets('that is a font shows its letters up to 10 MB', (tester) async {
      await show(tester, 'Inter.woff2');
      expect(pages.last.document, contains('Font preview'));
      expect(pages.last.document, contains("default-src 'none';"));
      expect(pages.last.document, contains('data:font/woff2;base64,'));
      expect(pages.last.document, isNot(contains('<script')));
      pages.clear();
      await show(tester, 'Huge.ttf', Uint8List(maxFontBytes + 1));
      expect(pages, isEmpty);
      expectOne(find.text('Font previews are limited to 10 MB.'));
    });
  });

  testWidgets('selected lines are quoted or commented to the chat', (
    tester,
  ) async {
    final comments = ValueNotifier<List<BridgeReviewComment>>([]);
    addTearDown(comments.dispose);
    final session = FakeSession()..files['a.dart'] = 'one\ntwo\nthree\nfour\n';
    await _pump(
      tester,
      session,
      FilesController()..open('a.dart'),
      comments: comments,
    );
    final editor = find.byKey(const Key('file editor'));
    Future<void> select(int from, int to) async {
      await tapText(tester);
      final text = codeIn(tester, editor);
      text.selection = TextSelection(baseOffset: from, extentOffset: to);
      await tester.pumpAndSettle();
    }

    expectNone(find.text('Quote'));
    await select(4, 14);
    await tap(tester, find.text('Quote'));
    expect(comments.value.single.rangeLabel, 'L2 to L3');
    expect(comments.value.single.diff, 'two\nthree');
    expect(comments.value.single.text, '');
    expect(comments.value.single.fenceLanguage, 'dart');
    expectNone(find.text('Quote'));

    await select(0, 3);
    await tap(tester, find.text('Comment'));
    await typeInto(
      tester,
      find.byKey(const Key('diff-comment-field')),
      'Rename this.',
    );
    await tap(tester, find.text('Comment'));
    expect(comments.value.last.rangeLabel, 'L1');
    expect(comments.value.last.text, 'Rename this.');
    expectNone(find.byKey(const Key('diff-comment-field')));

    await select(0, 3);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();
    expectNone(find.text('Quote'));

    await select(4, 7);
    await tap(tester, find.text('Comment'));
    await tester.enterText(
      find.byKey(const Key('diff-comment-field')),
      'Half a tho',
    );
    await tap(tester, find.widgetWithText(GhostButton, 'Quote'));
    expect(comments.value.last.text, 'Half a tho');
  });

  group('comments of a file', () {
    final lines = [for (var n = 1; n <= 12; n++) 'line $n'].join('\n');
    final editor = find.byKey(const Key('file editor'));
    final block = find.byType(ReviewCommentBlock);
    late ValueNotifier<List<BridgeReviewComment>> comments;
    late TextEditingController text;

    BridgeReviewComment comment(
      int start,
      int end,
      String about, [
      String? on,
    ]) => fileReviewComment(on ?? 'a.dart', Lines(lines), (
      start: start,
      end: end,
    ), about);

    Future<void> show(
      WidgetTester tester,
      List<BridgeReviewComment> saved, {
      String? disk,
    }) async {
      comments = ValueNotifier(saved);
      addTearDown(comments.dispose);
      final session = FakeSession()..files['a.dart'] = disk ?? lines;
      await _pump(
        tester,
        session,
        FilesController()..open('a.dart'),
        comments: comments,
      );
      text = codeIn(tester, editor);
    }

    int caretLine() =>
        '\n'
            .allMatches(text.text.substring(0, text.selection.extentOffset))
            .length +
        1;

    Offset under(WidgetTester tester, double by) =>
        tester.getBottomLeft(block.first) + Offset(4, by);

    testWidgets('follow an edit above them', (tester) async {
      await show(tester, [comment(2, 3, 'Why?')]);
      text.text = 'new\n$lines';
      await tester.pumpAndSettle();
      expectOne(find.text('L3 to L4'));
      expect(comments.value.single.startIndex, 2);
      expect(comments.value.single.diff, 'line 2\nline 3');
      text.text = text.text.replaceFirst('line 3', 'line three');
      await tester.pumpAndSettle();
      expect(comments.value.single.diff, 'line 2\nline three');
      expect(comments.value.single.text, 'Why?');
      text.text = text.text.replaceFirst('line three', 'added\nline three');
      await tester.pumpAndSettle();
      expect(comments.value.single.diff, 'line 2\nadded\nline three');
    });

    testWidgets('keep their excerpt and say so once their lines are gone', (
      tester,
    ) async {
      final gone = comment(2, 3, 'Why?');
      final after = comment(11, 12, 'Still?');
      await show(tester, [gone, after], disk: 'line 1\nother\nline 4');
      expect(block, findsNWidgets(2));
      expect(find.text(linesChanged), findsNWidgets(2));
      text.text = 'new\n${text.text}';
      await tester.pumpAndSettle();
      expect(comments.value, [gone, after]);
      expect(find.text(linesChanged), findsNWidgets(2));

      text.text = 'line 1\nadded\nline 2\nline 3\nline 4';
      await tester.pumpAndSettle();
      expect(comments.value.first.rangeLabel, 'L3 to L4');
      expect(comments.value.first.diff, gone.diff);
      expect(comments.value.last, after);
      expectOne(find.text(linesChanged));
      expect(tester.takeException(), isNull);
      await tap(tester, find.byTooltip('Delete comment').first);
      expect(comments.value, hasLength(1));
    });

    testWidgets('find their lines again when the file opens', (tester) async {
      await show(tester, [comment(2, 3, 'Why?')], disk: 'new\n$lines');
      expectOne(find.text('L3 to L4'));
    });

    testWidgets('leave the undo history of the file', (tester) async {
      await show(tester, []);
      await enterCode(tester, editor, 'mine');
      comments.value = [comment(2, 3, 'Why?')];
      await tester.pumpAndSettle();
      await undo(tester);
      expect(text.text, lines);
    }, variant: TargetPlatformVariant.only(.macOS));

    testWidgets('let the caret, typing and a selection pass them', (
      tester,
    ) async {
      await show(tester, [comment(2, 3, 'Why?')]);
      await tester.tapAt(tester.getTopLeft(block) - const Offset(-4, 14));
      await tester.pumpAndSettle();
      await key(tester, .arrowDown);
      expect(caretLine(), 4);
      await key(tester, .arrowDown);
      expect(caretLine(), 5);
      final after = text.selection.extentOffset;
      tester.testTextInput.updateEditingValue(
        text.value.replaced(.collapsed(after), 'x'),
      );
      await tester.pumpAndSettle();
      expect(text.text.split('\n')[4], contains('x'));

      final from = tester.getTopLeft(block) - const Offset(-1, 14);
      final drag = await tester.startGesture(from, kind: .mouse);
      await tester.pump(const Duration(milliseconds: 50));
      await drag.moveTo(from + const Offset(0, 8));
      await drag.moveTo(under(tester, 14));
      await tester.pump();
      await drag.moveTo(under(tester, 15));
      await tester.pump();
      await drag.up();
      await tester.pumpAndSettle();
      final picked = text.selection.textInside(text.text);
      expect(picked, startsWith('line 3\n'));
      expect(caretLine(), 4);
    });

    testWidgets('stay while the code beside them slides as one', (
      tester,
    ) async {
      await show(tester, [comment(2, 3, 'Why?')]);
      text.text = '$lines\n${'wide ' * 80}';
      await tester.pumpAndSettle();
      final off = find.byTooltip('Disable word wrap');
      if (off.evaluate().isNotEmpty) await tap(tester, off);
      final at = tester.getTopLeft(block);
      double left(int line) {
        final field = linesIn(tester, editor);
        return field.rectAt(field.lines.startOf(line))!.left;
      }

      final before = left(0);
      final wheel = TestPointer(1, .mouse)..hover(under(tester, 14));
      await tester.sendEventToBinding(wheel.scroll(const Offset(120, 0)));
      await tester.pumpAndSettle();
      expect(left(0), lessThan(before - 50));
      expect(left(4), left(0));
      expect(tester.getTopLeft(block), at);
    });
  });

  testWidgets('a key in a long file lays out a bounded number of lines', (
    tester,
  ) async {
    final session = FakeSession()
      ..files['a.dart'] = [
        for (var line = 0; line < 5000; line++) 'final value$line = $line;',
      ].join('\n');
    await _pump(tester, session, FilesController()..open('a.dart'));
    final editor = find.byKey(const Key('file editor'));
    final field = linesIn(tester, editor);
    expect(field.linesLaidOut, lessThan(200));
    for (final line in [3, 4990]) {
      expect(await linesLaidOutByKey(tester, editor, line, 'a'), lessThan(4));
      expect(await linesLaidOutByKey(tester, editor, line, '/*'), lessThan(80));
    }
    await tester.pump(const Duration(seconds: 1));
  });

  testWidgets('a comment being written waits in place while the file is '
      'scrolled away and back', (tester) async {
    final comments = ValueNotifier<List<BridgeReviewComment>>([]);
    addTearDown(comments.dispose);
    final session = FakeSession()
      ..files['a.dart'] = [for (var n = 1; n <= 400; n++) 'line $n'].join('\n');
    await _pump(
      tester,
      session,
      FilesController()..open('a.dart'),
      comments: comments,
    );
    final editor = find.byKey(const Key('file editor'));
    final field = linesIn(tester, editor);
    await tapText(tester);
    field.widget.controller.selection = const TextSelection(
      baseOffset: 0,
      extentOffset: 6,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Comment'));
    final box = find.byKey(const Key('diff-comment-field'));
    await tester.enterText(box, 'Half a tho');
    field.reveal(.collapsed(field.lines.startOf(390)));
    await tester.pumpAndSettle();
    expectNone(box.hitTestable());
    field.reveal(const .collapsed(0));
    await tester.pumpAndSettle();
    expectOne(box.hitTestable());
    expectOne(find.text('Half a tho'));
  });

  testWidgets('a file opens at its line, wrapped or not', (tester) async {
    final session = FakeSession()
      ..files['a.dart'] = [
        for (var n = 1; n <= 900; n++) n % 7 == 0 ? 'word ' * 60 : 'line $n',
      ].join('\n');
    final files = FilesController()..open('a.dart', line: 500);
    await _pump(tester, session, files);
    final editor = find.byKey(const Key('file editor'));
    double top(int line) =>
        linesIn(tester, editor).rectOfLines(line - 1, line - 1).top;
    expect(top(500), moreOrLessEquals(0, epsilon: 1));
    await tap(tester, find.byTooltip('Enable word wrap'));
    files.open('a.dart', line: 700);
    await tester.pumpAndSettle();
    expect(top(700), moreOrLessEquals(0, epsilon: 1));
  });

  testWidgets('a file cut off at its size limit marks the line it was opened '
      'at and is not edited', (tester) async {
    final session = FakeSession()
      ..files['a.dart'] = 'one\ntwo\nthree'
      ..truncatedFiles.add('a.dart');
    await _pump(
      tester,
      session,
      FilesController()..open('a.dart', line: 2),
      comments: ValueNotifier([]),
    );
    final text = find.byKey(const Key('file text'));
    final field = linesIn(tester, text);
    expect(field.widget.readOnly, isTrue);
    final ws = tester.element(text).ws;
    expect(
      [
        for (var line = 0; line < 3; line++)
          field.widget.look!(line, field.lines).color,
      ],
      [null, ws.accentSubtle, null],
    );
  });

  testWidgets('the file explorer beside a file can be hidden', (tester) async {
    addTearDown(() => fileExplorer.value = true);
    final session = FakeSession()
      ..files.addAll({'a.txt': 'a', 'other.txt': 'b'});
    await _pump(tester, session, FilesController()..open('a.txt'));
    expectOne(find.text('other.txt'));
    await tap(tester, find.byTooltip('Hide file explorer'));
    expectNone(find.text('other.txt'));
    await tap(tester, find.byTooltip('Show file explorer'));
    expectOne(find.text('other.txt'));
  });
}

Future<FilesController> _open(
  WidgetTester tester,
  FakeSession session,
  String path, {
  int? line,
  ValueChanged<String>? onSaved,
  ValueChanged<String>? onError,
}) async {
  final files = FilesController();
  await _pump(tester, session, files, onSaved: onSaved, onError: onError);
  files.open(path, line: line);
  await tester.pumpAndSettle();
  return files;
}
