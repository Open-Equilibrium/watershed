import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_device_toolbar.dart';
import 'package:liquid/src/browser/browser_viewport.dart';

import 'focus_kit.dart';

void main() {
  late DeviceViewport viewport;

  Future<void> show(WidgetTester tester) async {
    viewport = (width: 800, height: 600, preset: null, aspectRatio: null);
    await pumpApp(
      tester,
      Scaffold(
        body: StatefulBuilder(
          builder: (context, setState) => BrowserDeviceToolbar(
            viewport: viewport,
            onChanged: (next) => setState(() => viewport = next!),
          ),
        ),
      ),
      size: const Size(1000, 600),
    );
  }

  Future<void> typeIn(WidgetTester tester, String key, String text) async {
    await tap(tester, find.byKey(Key(key)));
    await tester.enterText(find.byKey(Key(key)), text);
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
  }

  Future<void> pick(WidgetTester tester, String preset) async {
    await tap(tester, find.byKey(const Key('device preset')));
    await tap(tester, find.text(preset));
  }

  testWidgets('a typed size counts on Enter unless it is out of range, and '
      'Rotate keeps the preset', (tester) async {
    await show(tester);
    await typeIn(tester, 'viewport width', '700');
    await typeIn(tester, 'viewport height', '100');
    expect((viewport.width, viewport.height), (700, 600));
    await pick(tester, 'iPhone SE');
    expect((viewport.width, viewport.height), (375, 667));
    await tap(tester, find.byTooltip('Rotate viewport'));
    expect((viewport.width, viewport.height), (667, 375));
    expect(viewport.preset?.label, 'iPhone SE');
  });

  testWidgets('the lock keeps the ratio of the size or the preset chosen', (
    tester,
  ) async {
    await show(tester);
    await tap(tester, find.byTooltip('Lock aspect ratio'));
    await typeIn(tester, 'viewport width', '400');
    expect((viewport.width, viewport.height), (400, 300));
    await pick(tester, 'iPad Mini');
    await typeIn(tester, 'viewport width', '300');
    expect((viewport.width, viewport.height), (300, 400));
  });
}
