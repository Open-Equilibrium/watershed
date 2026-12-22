part of 'session_state.dart';

extension SessionPastedKeys on ThreadSession {
  bool fillSecret(String value) =>
      secretFields.reversed.any((fill) => fill(value));

  void takeKeys(List<PastedKey> keys) =>
      _state.composerDrafts.keysOf(draftOfThread(key)).add(keys);

  Future<void> secureKeys(
    PastedKeys keys, {
    bool Function(Map<PastedKey, String> files)? into,
  }) async {
    if (keys.saving) return;
    final environment = this.environment;
    final files = <PastedKey, String>{};
    keys.saving = true;
    try {
      for (final pasted in keys.items) {
        final file = await _state
            ._in(environment)
            .storePastedKey(key.thread, pasted.value);
        if (file == null) {
          _state.notify(
            NoticeLevel.error,
            'This agent host cannot store keys. Update it, remove the key or '
            'paste it as is.',
          );
          break;
        }
        files[pasted] = file;
      }
    } on Object catch (_) {
      _state.notify(NoticeLevel.error, 'Could not secure all keys. Try again.');
    }
    keys.saving = false;
    if (this.environment != environment) return;
    if (into?.call(files) ?? false) return;
    _state.composerDrafts.secured(files, environment);
  }
}
