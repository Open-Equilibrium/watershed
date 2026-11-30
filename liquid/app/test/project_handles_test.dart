import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/project_handles.dart';

void main() {
  late List<String> opened;
  late List<String> disposed;
  late ProjectHandles<String> handles;

  setUp(() {
    opened = [];
    disposed = [];
    handles = ProjectHandles<String>(
      open: (root) async {
        opened.add(root);
        return 'handle of $root';
      },
      dispose: (handle) async => disposed.add(handle),
    );
  });

  test('operations on one root share one handle', () async {
    final first = handles.use('/work/a', (handle) async => handle);
    final second = handles.use('/work/a', (handle) async => handle);

    expect(await first, 'handle of /work/a');
    expect(await second, 'handle of /work/a');
    expect(opened, ['/work/a']);
  });

  test('close disposes every handle that was opened, once', () async {
    await handles.use('/work/a', (handle) async {});
    await handles.use('/work/b', (handle) async {});

    await handles.close();

    expect(
      disposed,
      unorderedEquals(['handle of /work/a', 'handle of /work/b']),
    );
  });

  test('an operation that fails drops its handle, so the next one opens the project again', () async {
    await handles.use('/work/a', (handle) async {});
    await expectLater(
      handles.use('/work/a', (handle) async => throw StateError('gone')),
      throwsStateError,
    );

    await handles.use('/work/a', (handle) async {});

    expect(opened, ['/work/a', '/work/a']);
  });

  test('a handle a failure dropped is disposed once nothing uses it', () async {
    final slow = Completer<void>();
    final other = handles.use('/work/a', (handle) => slow.future);
    await expectLater(
      handles.use('/work/a', (handle) async => throw StateError('gone')),
      throwsStateError,
    );
    expect(disposed, isEmpty, reason: 'the other operation still uses it');

    slow.complete();
    await other;
    await pumpEventQueue();

    expect(disposed, ['handle of /work/a']);
  });

  test('close also disposes a handle an earlier failure dropped', () async {
    await expectLater(
      handles.use('/work/a', (handle) async => throw StateError('gone')),
      throwsStateError,
    );
    await handles.use('/work/a', (handle) async {});

    await handles.close();

    expect(disposed, ['handle of /work/a', 'handle of /work/a']);
  });

  test('a project that fails to open is not kept', () async {
    var failing = true;
    final flaky = ProjectHandles<String>(
      open: (root) async {
        if (failing) throw StateError('the host is busy');
        return 'handle of $root';
      },
      dispose: (handle) async {},
    );
    await expectLater(
      flaky.use('/work/a', (handle) async => handle),
      throwsStateError,
    );

    failing = false;

    expect(
      await flaky.use('/work/a', (handle) async => handle),
      'handle of /work/a',
    );
  });
}
