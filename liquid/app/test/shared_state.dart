import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_item.dart';
import 'package:liquid/src/agent/command_output.dart';
import 'package:liquid/src/agent/diagram_file.dart';
import 'package:liquid/src/agent/diagram_page.dart';
import 'package:liquid/src/agent/file_table.dart';
import 'package:liquid/src/agent/files_panel.dart';
import 'package:liquid/src/agent/issue_views.dart';
import 'package:liquid/src/agent/notebook_preview.dart';
import 'package:liquid/src/agent/pull_request_artifacts.dart';
import 'package:liquid/src/agent/sealed_engine.dart';
import 'package:liquid/src/agent/sealed_page.dart';
import 'package:liquid/src/browser/browser_files.dart';
import 'package:liquid/src/downloads_folder.dart';
import 'package:liquid/src/format.dart';
import 'package:liquid/src/reveal_file.dart' hide runOpener;
import 'package:liquid/src/system_open.dart';
import 'package:liquid/src/theme/font_probe.dart';
import 'package:liquid/src/theme/glass.dart';
import 'package:liquid/src/whiteboard/board_controller.dart';
import 'package:liquid/src/whiteboard/ink_text.dart';
import 'package:liquid/src/workspace/local_model.dart';
import 'package:liquid/src/workspace/markdown_export.dart';
import 'package:liquid/src/workspace/markdown_view.dart';
import 'package:liquid/src/workspace/media_block.dart';
import 'package:liquid/src/workspace/moved_rows_notice.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';
import 'package:liquid/src/workspace/section/section_editor.dart';
import 'package:liquid/src/workspace/section/section_links.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

typedef _Shared = ({
  String name,
  Object? Function() read,
  void Function() Function() keep,
});

_Shared _shared<T>(String name, T Function() read, void Function(T) write) => (
  name: name,
  read: read,
  keep: () {
    final kept = read();
    return () => write(kept);
  },
);

final _all = [
  _shared(
    'clockIs24Hour',
    () => clockIs24Hour,
    (value) => clockIs24Hour = value,
  ),
  _shared(
    'usageShownAsUsed',
    () => usageShownAsUsed,
    (value) => usageShownAsUsed = value,
  ),
  _shared('runOpener', () => runOpener, (value) => runOpener = value),
  _shared(
    'moveToDownloads',
    () => moveToDownloads,
    (value) => moveToDownloads = value,
  ),
  _shared(
    'writeClipboard',
    () => writeClipboard,
    (value) => writeClipboard = value,
  ),
  _shared('writeCells', () => writeCells, (value) => writeCells = value),
  _shared(
    'readClipboard',
    () => readClipboard,
    (value) => readClipboard = value,
  ),
  _shared(
    'boardTools.tool',
    () => boardTools.tool,
    (value) => boardTools.tool = value,
  ),
  _shared(
    'boardTools.pen',
    () => boardTools.pen,
    (value) => boardTools.pen = value,
  ),
  _shared(
    'boardTools.shape',
    () => boardTools.shape,
    (value) => boardTools.shape = value,
  ),
  _shared(
    'boardTools.wholeEraser',
    () => boardTools.wholeEraser,
    (value) => boardTools.wholeEraser = value,
  ),
  _shared(
    'boardTools.highlighterOnly',
    () => boardTools.highlighterOnly,
    (value) => boardTools.highlighterOnly = value,
  ),
  _shared(
    'renderTable.value',
    () => renderTable.value,
    (value) => renderTable.value = value,
  ),
  _shared(
    'renderMarkdown.value',
    () => renderMarkdown.value,
    (value) => renderMarkdown.value = value,
  ),
  _shared(
    'renderMermaid.value',
    () => renderMermaid.value,
    (value) => renderMermaid.value = value,
  ),
  _shared(
    'fileExplorer.value',
    () => fileExplorer.value,
    (value) => fileExplorer.value = value,
  ),
  _shared(
    'reduceTransparency.value',
    () => reduceTransparency.value,
    (value) => reduceTransparency.value = value,
  ),
  _shared(
    'increaseContrast.value',
    () => increaseContrast.value,
    (value) => increaseContrast.value = value,
  ),
  _shared(
    'issueViews.value',
    () => issueViews.value,
    (value) => issueViews.value = value,
  ),
  _shared(
    'issueViews.remembered',
    () => issueViews.remembered,
    (value) => issueViews.remembered = value,
  ),
  _shared(
    'BrowserFiles.pick',
    () => BrowserFiles.pick,
    (value) => BrowserFiles.pick = value,
  ),
  _shared(
    'ChatMarkdown.grow',
    () => ChatMarkdown.grow,
    (value) => ChatMarkdown.grow = value,
  ),
  _shared(
    'ChatMarkdown.read',
    () => ChatMarkdown.read,
    (value) => ChatMarkdown.read = value,
  ),
  _shared(
    'ChatMarkdown.tasks',
    () => ChatMarkdown.tasks,
    (value) => ChatMarkdown.tasks = value,
  ),
  _shared(
    'DiagramPage.shared',
    () => DiagramPage.shared,
    (value) => DiagramPage.shared = value,
  ),
  _shared(
    'ExportPlatform.saveLocation',
    () => ExportPlatform.saveLocation,
    (value) => ExportPlatform.saveLocation = value,
  ),
  _shared(
    'ExportPlatform.write',
    () => ExportPlatform.write,
    (value) => ExportPlatform.write = value,
  ),
  _shared(
    'FontProbe.installed',
    () => FontProbe.installed,
    (value) => FontProbe.installed = value,
  ),
  _shared(
    'FontProbe.monospace',
    () => FontProbe.monospace,
    (value) => FontProbe.monospace = value,
  ),
  _shared(
    'InkPlatform.recognize',
    () => InkPlatform.recognize,
    (value) => InkPlatform.recognize = value,
  ),
  _shared(
    'ItemTile.renderView',
    () => ItemTile.renderView,
    (value) => ItemTile.renderView = value,
  ),
  _shared('Links.browse', () => Links.browse, (value) => Links.browse = value),
  _shared(
    'MediaPlatform.fileSize',
    () => MediaPlatform.fileSize,
    (value) => MediaPlatform.fileSize = value,
  ),
  _shared(
    'MediaPlatform.pickFiles',
    () => MediaPlatform.pickFiles,
    (value) => MediaPlatform.pickFiles = value,
  ),
  _shared(
    'MediaPlatform.saveLocation',
    () => MediaPlatform.saveLocation,
    (value) => MediaPlatform.saveLocation = value,
  ),
  _shared(
    'ModelOffers.now',
    () => ModelOffers.now,
    (value) => ModelOffers.now = value,
  ),
  _shared(
    'NotebookPreview.htmlView',
    () => NotebookPreview.htmlView,
    (value) => NotebookPreview.htmlView = value,
  ),
  _shared(
    'PdfPages.opener',
    () => PdfPages.opener,
    (value) => PdfPages.opener = value,
  ),
  _shared(
    'PdfPages.rangedOpener',
    () => PdfPages.rangedOpener,
    (value) => PdfPages.rangedOpener = value,
  ),
  _shared(
    'PullRequestArtifacts.view',
    () => PullRequestArtifacts.view,
    (value) => PullRequestArtifacts.view = value,
  ),
  _shared(
    'SealedEngine.start',
    () => SealedEngine.start,
    (value) => SealedEngine.start = value,
  ),
  _shared(
    'SealedPage.view',
    () => SealedPage.view,
    (value) => SealedPage.view = value,
  ),
  _shared(
    'SectionMarkdown.read',
    () => SectionMarkdown.read,
    (value) => SectionMarkdown.read = value,
  ),
  _shared(
    'SectionMarkdown.write',
    () => SectionMarkdown.write,
    (value) => SectionMarkdown.write = value,
  ),
  _shared(
    'SourcePlatform.pick',
    () => SourcePlatform.pick,
    (value) => SourcePlatform.pick = value,
  ),
  _shared(
    'SourcePlatform.pickFolder',
    () => SourcePlatform.pickFolder,
    (value) => SourcePlatform.pickFolder = value,
  ),
  _shared(
    'SourcePlatform.watch',
    () => SourcePlatform.watch,
    (value) => SourcePlatform.watch = value,
  ),
  _shared(
    'SourcePlatform.watchFolder',
    () => SourcePlatform.watchFolder,
    (value) => SourcePlatform.watchFolder = value,
  ),
  _shared(
    'StoredCommandOutput.read',
    () => StoredCommandOutput.read,
    (value) => StoredCommandOutput.read = value,
  ),
  _shared(
    'SystemOpener.run',
    () => SystemOpener.run,
    (value) => SystemOpener.run = value,
  ),
  _shared(
    'movedRowsNotice',
    () => movedRowsNotice.noticed,
    (noticed) => movedRowsNotice.restore({'noticed': noticed}),
  ),
];

Object _windowSize() {
  if (BindingBase.debugBindingType() == null) return const Size(800, 600);
  final binding = TestWidgetsFlutterBinding.instance;
  final view = binding.renderViews.firstOrNull;
  return view == null
      ? const Size(800, 600)
      : binding.createViewConfigurationFor(view).logicalConstraints.biggest;
}

Future<void> sizeWindow(WidgetTester tester, Size size) {
  addTearDown(() => tester.binding.setSurfaceSize(null));
  return tester.binding.setSurfaceSize(size);
}

void giveBackAfterTest() {
  for (final shared in _all) {
    addTearDown(shared.keep());
  }
}

void checkSharedState() {
  Map<String, Object?> now() => {
    for (final shared in _all) shared.name: shared.read(),
    'the window size': _windowSize(),
  };
  var before = now();
  tearDown(() {
    final after = now();
    final changed = [
      for (final MapEntry(:key, :value) in after.entries)
        if (value != before[key]) key,
    ];
    before = after;
    expect(
      changed,
      isEmpty,
      reason:
          'giveBackAfterTest() and sizeWindow() restore what a test changes',
    );
  });
}
