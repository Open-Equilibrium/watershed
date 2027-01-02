import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_files.dart';
import 'package:liquid/src/file_types.dart';
import 'package:liquid/src/workspace/app_address.dart';
import 'package:liquid/src/workspace/css/css_files.dart';
import 'package:liquid/src/workspace/css/css_limits.dart';
import 'package:liquid/src/workspace/css/css_view.dart';

import 'css_kit.dart';
import 'focus_kit.dart';

const _block = {'display': 'block', 'font-size': 10, 'line-height': 1};

final class _Dialog() {
  var chosen = <String>[];
  Completer<void>? held;
  final asked = <(bool, XTypeGroup?)>[];

  void place() {
    final usual = fileDialog;
    addTearDown(() => fileDialog = usual);
    fileDialog = (types, {required many}) async {
      asked.add((many, types.firstOrNull));
      await held?.future;
      return [for (final path in chosen) XFile(path)];
    };
  }
}

final class _Field(final WidgetTester tester) {
  this : kit = CssKit(tester);

  final CssKit kit;
  final dialog = _Dialog();
  late final folder = Directory.systemTemp.createTempSync('liquid-files');
  var _ask = 0;

  Future<void> show() async {
    dialog.place();
    addTearDown(() => folder.deleteSync(recursive: true));
    const tall = {..._block, 'width': 100, 'height': 20};
    await kit.show(
      el('main', 0, 0, [
        el('input', 1, 1, [], {'type': 'file', 'ref': 7}),
        el('label', 2, 1, ['Choose']),
        el(
          'div',
          3,
          1,
          ['Other'],
          {
            'onClick': {'handler': 9},
          },
        ),
        el('input', 4, 1, [], {'type': 'file', 'ref': 8, 'disabled': true}),
      ]),
      [_block, tall],
    );
  }

  String file(String name, List<int> bytes) =>
      (File('${folder.path}/$name')..writeAsBytesSync(bytes)).path;

  Future<void> press(int row) async {
    await tester.tapAt(
      tester.getTopLeft(find.byType(CssView)) + Offset(20, 20.0 * row + 10),
    );
    await tester.pump();
  }

  Future<void> ask({bool many = false, String accept = ''}) async {
    final (opened, got) = (dialog.asked.length, given.length);
    kit.tell({
      'asks': [
        [++_ask, 7, 'choose', many, accept],
      ],
    });
    await tester.pump();
    await tester.pump();
    if (dialog.asked.length == opened || dialog.held != null) return;
    await answer(tester, 'The chosen files', () => given.length > got);
  }

  Future<void> choose(List<String> paths, {bool many = false}) async {
    dialog.chosen = paths;
    await press(0);
    await ask(many: many);
  }

  List<Object?> get given => [
    for (final event in kit.events('onFiles')) event['files'],
  ];

  Future<Map<String, Object?>> read(List<int> wanted) async {
    final before = kit.asked('read').length;
    kit.tell({'read': wanted});
    await answer(
      tester,
      'The part of the file',
      () => kit.asked('read').length > before,
    );
    return kit.asked('read')[before];
  }
}

int _idOf(Object? files, [int at = 0]) =>
    ((files! as List)[at] as Map)['id'] as int;

void main() {
  test('Apps recognize TSV by extension, MIME type and text family', () {
    for (final accept in ['.tsv', 'text/tab-separated-values', 'text/*']) {
      expect(takes(typesOf(accept), 'table.TSV'), isTrue);
    }
    expect(typeOf('.tsv'), 'text/tab-separated-values');
    expect(typeOf('table.unknown'), isEmpty);
  });

  testWidgets('only a press on the field or a label opens the dialog, once', (
    tester,
  ) async {
    final field = _Field(tester);
    await field.show();
    await field.ask();
    await field.press(2);
    await field.ask();
    await field.press(3);
    await field.ask();
    expect(field.dialog.asked, isEmpty);
    expect(field.given, isEmpty);
    await field.press(0);
    await field.ask(accept: '.csv, image/*, application/json, nonsense');
    await field.ask();
    final (many, types) = field.dialog.asked.single;
    expect(many, isFalse);
    expect(types!.extensions, ['csv', 'CSV']);
    expect(types.uniformTypeIdentifiers, ['public.image']);
    expect(types.mimeTypes, ['image/*', 'application/json']);
    await BrowserFiles.pick(multiple: false, accept: 'image/*');
    expect(field.dialog.asked.removeLast().$2?.mimeTypes, ['image/*']);
    await field.press(1);
    await field.ask(many: true);
    expect(field.dialog.asked.last, (true, null));
    expect(field.given, [isEmpty, isEmpty]);
  });

  testWidgets('a key on the field opens the dialog, an old press does not', (
    tester,
  ) async {
    final field = _Field(tester);
    await field.show();
    for (final key in [LogicalKeyboardKey.enter, LogicalKeyboardKey.space]) {
      await field.press(0);
      await field.press(2);
      field.kit.state.input
          .focusOf(
            field.kit.state.scene.root!.all.firstWhere((box) => box.id == 1),
          )
          .requestFocus();
      await tester.pump();
      await tester.sendKeyEvent(key);
      await field.ask();
    }
    expect(field.dialog.asked, hasLength(2));
    pressLife = .zero;
    addTearDown(() => pressLife = const Duration(seconds: 5));
    await field.press(0);
    await field.ask();
    expect(field.dialog.asked, hasLength(2));
  });

  testWidgets('the App learns name, size, type and time but never a path', (
    tester,
  ) async {
    final field = _Field(tester);
    await field.show();
    final paths = [
      field.file('ä b.csv', [1, 2, 3]),
      field.file('none', const []),
    ];
    await field.choose(paths, many: true);
    final files = (field.given.single! as List).cast<Map<String, Object?>>();
    final first = files.first;
    expect(first.keys, {'id', 'source', 'name', 'size', 'type', 'modified'});
    expect(
      (first['name'], first['size'], first['type']),
      ('ä b.csv', 3, 'text/csv'),
    );
    expect(
      first['modified'],
      File(paths.first).lastModifiedSync().millisecondsSinceEpoch,
    );
    expect((files.last['type'], files.last['size']), ('', 0));
    expect(
      jsonEncode([for (final (_, value) in field.kit.workspace.sent) value]),
      isNot(contains(field.folder.path)),
    );
    await field.choose(paths, many: true);
    final again = (field.given.last! as List).cast<Map<String, Object?>>();
    expect(again.first['source'], first['source']);
    expect(again.first['id'], isNot(first['id']));
  });

  testWidgets('content is read in parts, only from files a person chose', (
    tester,
  ) async {
    final field = _Field(tester);
    await field.show();
    final bytes = List.generate(filePart + 5, (at) => at % 251);
    final path = field.file('a.bin', bytes);
    await field.choose([path]);
    final id = _idOf(field.given.single);
    expect(field.kit.asked('read'), isEmpty);
    final first = await field.read([1, id, 0]);
    expect(base64Decode(first['data']! as String), bytes.take(filePart));
    expect(first['read'], [1, id, 0]);
    expect(first['more'], isTrue);
    field.kit.tell({
      'read': [1, id, 0],
    });
    final last = await field.read([1, id, filePart]);
    expect(last['read'], [1, id, filePart]);
    expect(base64Decode(last['data']! as String), bytes.skip(filePart));
    expect(last['more'], isFalse);
    for (final wanted in [
      [2, id + 1, 0],
      [3, id, filePart + 6],
    ]) {
      final refused = await field.read(wanted);
      expect(refused['read'], wanted);
      expect(refused.containsKey('data'), isFalse);
    }
    File(path).writeAsBytesSync([1]);
    expect((await field.read([4, id, 0])).containsKey('data'), isFalse);
    expect(field.kit.asked('read'), hasLength(5));
  });

  testWidgets('an App that opens again asks nothing more for the one before', (
    tester,
  ) async {
    final field = _Field(tester);
    await field.show();
    await field.press(0);
    field.kit.tell({
      'asks': [
        [1, 7, 'choose', false, ''],
      ],
    });
    field.kit.reopen(el('main', 0, 0), [_block]);
    await tester.pump();
    await tester.pump();
    expect(field.dialog.asked, isEmpty);
  });

  testWidgets('a reopened or closed App has lost its files', (tester) async {
    final field = _Field(tester);
    await field.show();
    await field.choose([
      field.file('a.txt', [1]),
    ]);
    final id = _idOf(field.given.single);
    field.kit.reopen(el('main', 0, 0), [_block]);
    await tester.pump();
    field.kit.answer(
      el('main', 0, 0, [
        el('input', 1, 0, [], {'type': 'file', 'ref': 7}),
      ]),
      [
        {..._block, 'width': 100, 'height': 20},
      ],
    );
    await tester.pump();
    final gone = await field.read([1, id, 0]);
    expect(gone.containsKey('data'), isFalse);

    field.dialog
      ..chosen = []
      ..held = Completer();
    await field.press(0);
    await field.ask();
    expect(field.dialog.asked, hasLength(2));
    final sent = field.kit.workspace.sent.length;
    await tester.pumpWidget(const SizedBox());
    field.dialog.held!.complete();
    await tester.pump();
    expect(CssFiles.asking, isFalse);
    expect(field.kit.workspace.sent, hasLength(sent));
  });

  testWidgets('a file too large never reaches the App, an unknown accept takes '
      'every file and a made-up read stops the App', (tester) async {
    for (final accept in ['*, */, .a/b', 'image/*, */*', '.zip, .tar.gz']) {
      expect(takes(typesOf(accept), 'a.exe'), isTrue);
    }
    final field = _Field(tester);
    await field.show();
    final large = '${field.folder.path}/large.bin';
    File(large).openSync(mode: .write)
      ..truncateSync(maxFileBytes + 1)
      ..closeSync();
    await field.choose([large]);
    expect(field.given, [isEmpty]);
    expect(field.kit.reported.single, contains('is larger than 10 MB'));
    field.kit.tell({
      'read': [1, '/etc/passwd', 0],
    });
    await tester.pump();
    await tester.pump();
    expect(find.byKey(const Key('refused')), findsOneWidget);
  });
}
