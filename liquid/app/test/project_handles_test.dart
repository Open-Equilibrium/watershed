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

  test('close also disposes a handle an earlier failure dropped', () async {
    await expectLater(
      handles.use('/work/a', (handle) async => throw StateError('gone')),
      throwsStateError,
    );
    await handles.use('/work/a', (handle) async {});

    await handles.close();

    expect(disposed, ['handle of /work/a', 'handle of /work/a']);
  });
}
