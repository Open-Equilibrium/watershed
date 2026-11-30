import 'dart:io';

class ThreadFolders {
  ThreadFolders(this.root, {DateTime Function()? clock})
    : _clock = clock ?? DateTime.now;

  final String root;
  final DateTime Function() _clock;

  bool holds(String folder) {
    final prefix = '$root/';
    return folder.startsWith(prefix) &&
        !folder.substring(prefix.length).contains('/');
  }

  Future<String> create() async {
    final now = _clock();
    final stamp =
        '${now.year.toString().padLeft(4, '0')}-${_two(now.month)}-${_two(now.day)} '
        '${_two(now.hour)}${_two(now.minute)}';
    for (var n = 1; ; n++) {
      final folder = '$root/${n == 1 ? stamp : '$stamp $n'}';
      final dir = Directory(folder);
      if (await dir.exists()) continue;
      await dir.create(recursive: true);
      return folder;
    }
  }

  static String _two(int value) => value.toString().padLeft(2, '0');
}
