import 'dart:io';

class ThreadFolders(final String root, {DateTime Function()? clock}) {
  this : _clock = clock ?? DateTime.now;

  final DateTime Function() _clock;
  Future<void> _queue = Future.value();

  static final _layout = RegExp(
    r'[/\\](Documents|Library[/\\]Application Support)[/\\]Liquid[/\\]Threads[/\\][^/\\]+$'
    r'|/liquid/Threads/[^/]+$'
    r'|[/\\]t3[/\\]scratch$',
  );

  static bool isNoProjectFolder(String folder) => _layout.hasMatch(folder);

  bool holds(String folder) {
    final prefix = '$root/';
    return folder.startsWith(prefix) &&
        !folder.substring(prefix.length).contains('/');
  }

  Future<String> create() {
    final made = _queue.then((_) => _makeFolder());
    _queue = made.then((_) {}, onError: (Object _) {});
    return made;
  }

  Future<void> discardIfEmpty(String folder) async {
    final dir = Directory(folder);
    if (await dir.exists() && await dir.list().isEmpty) await dir.delete();
  }

  Future<String> _makeFolder() async {
    final now = _clock();
    final stamp =
        '${now.year.toString().padLeft(4, '0')}-${_two(now.month)}-${_two(now.day)} '
        '${_two(now.hour)}${_two(now.minute)}';
    await Directory(root).create(recursive: true);
    for (var n = 1; ; n++) {
      final folder = '$root/${n == 1 ? stamp : '$stamp $n'}';
      if (await Directory(folder).exists()) continue;
      await Directory(folder).create();
      return folder;
    }
  }

  static String _two(int value) => value.toString().padLeft(2, '0');
}
