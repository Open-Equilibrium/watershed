import 'dart:async';

import 'package:liquid/src/workspace/markdown_view.dart';

import 'core_library.dart';
import 'fake_markdown.dart';

Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  CoreLibrary.instance;
  ChatMarkdown.grow = WholeMarkdown.new;
  await testMain();
}
