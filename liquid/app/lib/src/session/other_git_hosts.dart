import '../settings_file.dart';

class OtherGitHosts extends SavedSettings<Set<String>> {
  OtherGitHosts([Set<String> value = const {}, SettingsFile? file])
    : super(
        value,
        file == null ? null : (hosts) => file.save({'hosts': hosts.toList()}),
        'the agent hosts with Git projects outside GitHub',
      );

  static Future<OtherGitHosts> load(SettingsFile file) async {
    final hosts = (await file.load())?['hosts'];
    return OtherGitHosts({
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
