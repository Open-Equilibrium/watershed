import 'dart:io';

import 'package:flutter/foundation.dart';

import '../settings_file.dart';

String projectName(String root) =>
    Directory(root).absolute.uri
        .normalizePath()
        .pathSegments
        .lastWhere((part) => part.isNotEmpty, orElse: () => '/');

class ProjectList {
  ProjectList({this.first, Iterable<String> remembered = const [], this.file})
    : _remembered = [...remembered] {
    roots.value = _merged();
  }

  static Future<ProjectList> load(SettingsFile file, {String? first}) async {
    final listed = (await file.load())?['projects'];
    return ProjectList(
      first: first,
      remembered: [
        if (listed is List)
          for (final root in listed)
            if (root is String) root,
      ],
      file: file,
    );
  }

  final String? first;
  final SettingsFile? file;
  final List<String> _remembered;

  final roots = ValueNotifier<List<String>>(const []);

  Future<void> _saving = Future.value();

  List<String> _merged() => [
    ?first,
    for (final root in _remembered)
      if (root != first) root,
  ];

  Future<void> _save() {
    final file = this.file;
    if (file == null) return Future.value();
    final json = {
      'projects': [..._remembered],
    };
    final write = _saving.then((_) => file.save(json));
    _saving = write.then((_) {}, onError: (Object _) {});
    return write;
  }

  Future<void> add(String root) async {
    if (roots.value.contains(root)) return;
    _remembered.add(root);
    roots.value = _merged();
    await _save();
  }

  bool canRemove(String root) => root != first && _remembered.contains(root);

  Future<void> remove(String root) async {
    if (!canRemove(root)) return;
    _remembered.removeWhere((listed) => listed == root);
    roots.value = _merged();
    await _save();
  }
}
