import 'dart:async';

import 'package:flutter/material.dart';

import '../../dialog_form.dart';
import '../../owned_subtree.dart';
import '../../ticked.dart';

class WebQuestions() {
  DialogRoute<String>? _route;
  bool _asked = false;
  bool _stopped = false;

  void cancel({bool reset = false}) {
    if (reset) _asked = _stopped = false;
    final route = _route;
    _route = null;
    if (route != null) {
      scheduleMicrotask(() {
        if (route.isActive) route.navigator?.removeRoute(route);
      });
    }
  }

  Future<String?> ask(
    BuildContext? context,
    String host,
    Map<Object?, Object?> said,
  ) async {
    if (_stopped ||
        _route != null ||
        host.isEmpty ||
        context == null ||
        !context.mounted ||
        !Visibility.of(context) ||
        ModalRoute.of(context)?.isCurrent != true) {
      return null;
    }
    final repeat = _asked && said['pressed'] != true;
    _asked = true;
    final text = said['kind'] == 'prompt'
        ? TextEditingController(text: said['before'] as String?)
        : null;
    final route = _route = DialogRoute<String>(
      context: context,
      builder: (_) => FormDialog<String>(
        title: 'Website · $host',
        action: 'OK',
        fields: [?text],
        send: () async => text?.text ?? '',
        children: (_, form) => [
          Text(said['message'] as String),
          if (text != null)
            DialogField(
              label: 'Response',
              controller: text,
              autofocus: true,
              submit: form.submit,
            ),
          if (repeat)
            Ticked(
              label: 'Stop questions from this page until it reloads',
              on: _stopped,
              onChanged: (on) {
                _stopped = on;
                form.changed();
              },
            ),
        ],
      ),
    );
    final answer = Navigator.of(context, rootNavigator: true).push(route);
    ownTopRoute(context);
    final value = await answer;
    if (_route != route) return null;
    _route = null;
    return value;
  }
}
