import 'package:flutter/widgets.dart';

import 'workspace_state.dart';

bool focusAfterWait(
  Object? request,
  FocusNode focus, {
  VoidCallback? then,
  TextEditingController? text,
  TextSelection? selection,
}) {
  if (request is! NavigationRequest || !request.current) return false;
  then?.call();
  focus.requestFocus();
  if (text != null && selection != null) text.selection = selection;
  return true;
}
