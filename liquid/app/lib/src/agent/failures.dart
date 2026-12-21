import '../session/session_state.dart';

extension Failures on SessionState {
  void failed(String what, Object error) =>
      notify(NoticeLevel.error, '$what. $error');

  Future<bool> reported(String failure, Future<void> Function() call) async {
    try {
      await call();
      return true;
    } on Object catch (error) {
      failed(failure, error);
      return false;
    }
  }

  Future<T?> tryRead<T>(Future<T> read, String failure) => read.then<T?>(
    (value) => value,
    onError: (Object error) {
      failed(failure, error);
      return null;
    },
  );
}
