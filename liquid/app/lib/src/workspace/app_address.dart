import 'dart:async';

import 'package:flutter/material.dart';

import '../after_build.dart';
import '../controls.dart';
import '../owned_subtree.dart';
import '../rust/api/address.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'section/section_links.dart';

const _maxAddress = 2048;
const openDelay = Duration(milliseconds: 500);

Duration pressLife = const Duration(seconds: 5);

abstract final class AppLinks() {
  static var _asking = false;

  static bool get asking => _asking;

  static Future<void> visit(
    BuildContext context,
    String href, {
    required void Function(String message) refused,
  }) async {
    if (_asking) return;
    final BridgeWebAddress address;
    try {
      address = webAddress(text: href);
    } on BridgeUnread catch (why) {
      if (why == .notWeb) return;
      return refused('This link holds no address a browser can open.');
    }
    if (address.text.length > _maxAddress) {
      return refused(
        'This link is longer than 2,048 characters, so Liquid does not open it.',
      );
    }
    _asking = true;
    try {
      final open = await showOwnedDialog<bool>(
        context: context,
        builder: (_) => _Question(address),
      );
      if (open ?? false) await Links.browse(address.text);
    } finally {
      _asking = false;
    }
  }
}

class const _Question(final BridgeWebAddress address) extends StatefulWidget {
  @override
  State<_Question> createState() => _QuestionState();
}

class _QuestionState() extends State<_Question> {
  final _cancel = FocusNode(debugLabel: 'Cancel opening an address');
  late final Timer _wait;
  var _ready = false;

  @override
  void initState() {
    super.initState();
    afterBuild(_cancel.requestFocus);
    _wait = Timer(openDelay, () => _ready = true);
  }

  @override
  void dispose() {
    AppLinks._asking = false;
    _wait.cancel();
    _cancel.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    final BridgeWebAddress(:before, :host, :after) = widget.address;
    final muted = DangerDialog.text(context);
    return ActionDialog(
      title: 'Open this address in your browser?',
      cancelled: false,
      dismissFocus: _cancel,
      actions: [
        PrimaryButton(
          label: 'Open',
          onPressed: () {
            if (_ready) Navigator.of(context).pop(true);
          },
        ),
      ],
      children: [
        Text.rich(
          TextSpan(
            style: muted,
            children: [
              TextSpan(text: before),
              TextSpan(
                text: host,
                style: TextStyle(
                  color: ws.text,
                  fontWeight: WsMetrics.fwSemibold,
                ),
              ),
              TextSpan(text: after),
            ],
          ),
          textDirection: .ltr,
        ),
        Text('The address can contain data from this App.', style: muted),
      ],
    );
  }
}
