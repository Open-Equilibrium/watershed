import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/panel_tabs.dart';

void main() {
  late PanelTabs tabs;
  List<String> ids() => [for (final tab in tabs.all) tab.id];

  setUp(() => tabs = PanelTabs());

  void openAll(List<PanelTab> all) => all.forEach(tabs.open);

  const files = SinglePanelTab(.files);
  const diff = SinglePanelTab(.diff);

  test('a restored panel is not maximized once it was hidden', () {
    tabs.maximize(true);
    expect((tabs.shown, tabs.maximized), (true, true));
    tabs.hide();
    tabs.show();
    expect(tabs.maximized, isFalse);
  });

  test('several picked tabs move together in their order, and a moved file '
      'opened to look at is kept', () {
    openAll([files, diff, const ServerPanelTab('1')]);
    tabs.openFile('a.dart', kept: false);
    openAll([const ServerPanelTab('2')]);
    expect(ids(), ['diff', 'server/1', 'file/a.dart', 'server/2']);

    const both = {'server/1', 'file/a.dart'};
    tabs.move('file/a.dart', 3, both);
    expect(ids(), ['diff', 'server/2', 'server/1', 'file/a.dart']);
    expect((tabs.of('file/a.dart')! as FilePanelTab).kept, isTrue);
    tabs.move('file/a.dart', 0, both);
    expect(ids(), ['server/1', 'file/a.dart', 'diff', 'server/2']);
    tabs.move('diff', 3, both);
    expect(ids(), ['server/1', 'file/a.dart', 'server/2', 'diff']);
    expect(tabs.active?.id, 'server/2');
  });
}
