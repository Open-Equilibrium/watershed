import '../session/session_state.dart';

Future<void> installLiquidSkills(
  SessionState state, {
  required Future<void> Function() install,
}) async {
  try {
    await install();
  } on Object catch (error) {
    state.notify(
      NoticeLevel.error,
      'Could not install Liquid’s agent skills: $error',
    );
  }
}
