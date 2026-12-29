import 'package:flutter/widgets.dart' show Axis;
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/panel_tabs.dart';

void main() {
  late PanelTabs tabs;
  List<String> ids() => [for (final tab in tabs.all) tab.id];

  setUp(() => tabs = PanelTabs());

  void openAll(List<PanelTab> all) => all.forEach(tabs.open);

  const files = SinglePanelTab(.files);
  const diff = SinglePanelTab(.diff);

  test('opening an open surface shows its tab instead of a second one', () {
    openAll([diff, const ServerPanelTab('1'), diff]);
    expect(ids(), ['diff', 'server/1']);
    expect(tabs.active, diff);
    expect(tabs.shown, isTrue);
  });

  test('closing the shown tab shows the one that takes its place, else the '
      'last, and closing the last tab hides the panel', () {
    openAll([diff, const ServerPanelTab('1'), const ServerPanelTab('2')]);
    tabs.select('server/1');
    tabs.close(['server/1']);
    expect(tabs.active?.id, 'server/2');
    tabs.close(['server/2']);
    expect(tabs.active, diff);
    tabs.close(['diff']);
    expect(tabs.shown, isFalse);
    expect(tabs.active, isNull);
  });

  test('a file opened to look at takes the place of the one before it until '
      'it is kept, and replaces the empty Files tab', () {
    openAll([files, diff]);
    tabs.openFile('a.dart', kept: false);
    expect(ids(), ['diff', 'file/a.dart']);
    tabs.openFile('b.dart', kept: false);
    expect(ids(), ['diff', 'file/b.dart']);
    tabs.keep('b.dart');
    tabs.openFile('a.dart', kept: false);
    expect(ids(), ['diff', 'file/b.dart', 'file/a.dart']);
    tabs.openFile('a.dart');
    tabs.openFile('a.dart', kept: false);
    expect((tabs.active! as FilePanelTab).kept, isTrue);
  });

  test('a restored panel is not maximized once it was hidden', () {
    tabs.maximize(true);
    expect((tabs.shown, tabs.maximized), (true, true));
    tabs.hide();
    tabs.show();
    expect(tabs.maximized, isFalse);
  });

  test('host browser tabs come and go with the host’s list; the panel stays '
      'as it is unless the last tab went', () {
    tabs.listServers(['t1']);
    expect(ids(), ['server/t1']);
    expect(tabs.shown, isFalse);
    tabs.open(diff);
    tabs.select('server/t1');
    tabs.listServers(['t2']);
    expect(ids(), ['diff', 'server/t2']);
    expect(tabs.active?.id, 'server/t2');
    tabs.close(['diff']);
    tabs.listServers([]);
    expect(tabs.shown, isFalse);
  });

  test('a terminal closed in a group shows the one beside it, and its number '
      'is free again', () {
    var group = TerminalPanelTab.of(tabs.freeTerminal());
    tabs.open(group);
    expect(tabs.freeTerminal(), 'term-2');
    group = group.splitWith('term-2', Axis.vertical);
    tabs.update(group);
    expect(tabs.freeTerminal(), 'term-3');
    final left = group.without('term-2')!;
    expect(left.active, 'term-1');
    expect(left.without('term-1'), isNull);
    expect(left.id, group.without('term-1')!.id);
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
