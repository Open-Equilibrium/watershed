import '../settings_file.dart';

class GitHosts([Set<String> value = const {}, SettingsFile? file])
    extends SavedSettings<Set<String>> {
  this
    : super(
        value,
        file == null ? null : (hosts) => file.save({'hosts': hosts.toList()}),
        'the agent hosts with Git projects',
      );

  static Future<GitHosts> load(SettingsFile file) async {
    final hosts = (await file.load())?['hosts'];
    return GitHosts({
      if (hosts is List)
        for (final host in hosts)
          if (host is String) host,
    }, file);
  }

  bool get any => value.isNotEmpty;

  Future<void> mark(String? address, bool git) {
    final key = address ?? '';
    if (value.contains(key) == git) return Future.value();
    return change({
      for (final host in value)
        if (host != key) host,
      if (git) key,
    });
  }
}
