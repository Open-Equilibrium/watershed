import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/sealed_engine.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

import 'fake_backend.dart';
import 'steps_kit.dart';

class FakePage(
  final String document,
  final ValueChanged<EngineMessage> tell,
  final ValueChanged<String> gone,
) implements SealedEngine {
  final calls = <String>[];
  var presses = 0;
  var closed = false;

  @override
  void call(String name, List<Object?> arguments) =>
      calls.add('$name ${jsonEncode(arguments)}');

  @override
  Future<bool> pressed() async => presses > 0 && presses-- > 0;

  @override
  Widget view(String label) => Text('page of $label');

  @override
  void close() => closed = true;
}

List<FakePage> fakePages() {
  final pages = <FakePage>[];
  final start = SealedEngine.start;
  addTearDown(() => SealedEngine.start = start);
  SealedEngine.start = (document, {required onMessage, required onGone}) {
    pages.add(FakePage(document, onMessage, onGone));
    return pages.last;
  };
  return pages;
}

FileAsset assetFile(String text) =>
    FileAsset(bytes: utf8.encode(text), mimeType: 'application/octet-stream');

Future<void> say(WidgetTester tester, FakePage page, EngineMessage said) async {
  page.tell(jsonDecode(jsonEncode(said)) as EngineMessage);
  await tester.pumpAndSettle();
}

Future<FilesController> openFile(
  WidgetTester tester,
  FakeSession session,
  String path, {
  FocusNode? focus,
}) async {
  final files = FilesController()..open(path);
  addTearDown(files.dispose);
  fileExplorer.value = false;
  addTearDown(() => fileExplorer.value = true);
  await showAlone(
    tester,
    Scaffold(
      body: FilesPanel(
        session: session,
        files: files,
        contentFocus: focus,
        onSaved: (_) {},
        onError: (_) {},
      ),
    ),
  );
  await tester.pumpAndSettle();
  return files;
}

Finder iconButton(String tooltip) => find.byWidgetPredicate(
  (widget) => widget is LiquidIconButton && widget.tooltip == tooltip,
);

bool buttonEnabled(WidgetTester tester, String tooltip) =>
    tester.widget<LiquidIconButton>(iconButton(tooltip)).onPressed != null;
