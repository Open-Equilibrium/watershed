import 'dart:async';

import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/moved_rows_notice.dart';

import 'core_library.dart';
import 'fake_markdown.dart';
import 'shared_state.dart';

Future<void> testExecutable(FutureOr<void> Function() testMain) async {
  CoreLibrary.instance;
  ChatMarkdown.grow = WholeMarkdown.new;
  movedRowsNotice.restore({'noticed': true});
  checkSharedState();
  await testMain();
}
