import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart' show focusRing;
import '../rust/api/capabilities.dart';
import '../rust/api/capabilities_area.dart';
import '../theme/icons.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';

typedef CheckText = Future<BridgeCheck> Function(
  String file,
  String text,
  bool mcpServer,
);

typedef CodeFile = ({String item, String file, String text, bool mcpServer});

class CheckHost {
  const CheckHost(this.name, this.check);

  final String name;
  final CheckText check;
}

const noHost = BridgeCheck(
  checked: false,
  reason: 'No agent host reachable',
  diagnostics: [],
);

class CodeChecks extends ChangeNotifier {
  CodeChecks({required this.hosts, this.unkept}) {
    unkept?.addListener(notifyListeners);
  }

  final List<CheckHost> Function() hosts;
  final ValueListenable<List<BridgeCodeReview>>? unkept;

  final opened = ValueNotifier<(String, int)?>(null);

  final _results = <String, BridgeCheck>{};
  final _revisions = <String, int>{};
  final _answered = <String, int>{};
  final _texts = <String, String>{};
  bool _disposed = false;

  BridgeCheck? of(String item) => _results[item];

  List<BridgeDiagnostic> errorsOf(String item) =>
      _results[item]?.diagnostics ?? const [];

  List<BridgeDiagnostic> errorsIn(String item, String text) =>
      _texts[item] == text && !_pending(item) ? errorsOf(item) : const [];

  bool _pending(String item) =>
      (_revisions[item] ?? 0) != (_answered[item] ?? 0);

  bool _unkept(String item) =>
      unkept?.value.any((review) => review.code == item) ?? false;

  bool _unchecked(String item) => _results[item]?.checked == false;

  bool isHeldBack(String item) =>
      _pending(item) ||
      _unkept(item) ||
      _unchecked(item) ||
      errorsOf(item).isNotEmpty;

  String? holdReason(String item) => _unkept(item)
      ? 'Not sent until kept'
      : errorsOf(item).isNotEmpty
      ? 'Not sent until the error is fixed'
      : _unchecked(item)
      ? 'Not sent until it is checked'
      : null;

  String holdReasonBy(String file, String name) => _unkept(file)
      ? 'Not sent until $name is kept'
      : errorsOf(file).isNotEmpty
      ? 'Not sent until the error in $name is fixed'
      : 'Not sent until $name is checked';

  void edited(String item) {
    _revisions[item] = (_revisions[item] ?? 0) + 1;
    notifyListeners();
  }

  void checkAll(Iterable<CodeFile> files, {bool retryUnchecked = false}) {
    for (final file in files) {
      if (_texts[file.item] == file.text &&
          !(retryUnchecked && _unchecked(file.item))) {
        continue;
      }
      unawaited(
        check(file.item, file.file, file.text, mcpServer: file.mcpServer),
      );
    }
  }

  Future<void> check(
    String item,
    String file,
    String text, {
    required bool mcpServer,
  }) async {
    final revision = (_revisions[item] ?? 0) + 1;
    _revisions[item] = revision;
    _texts[item] = text;
    var result = noHost;
    for (final host in hosts()) {
      try {
        result = await host.check(file, text, mcpServer);
        break;
      } on Object {
        continue;
      }
    }
    if (_disposed || _revisions[item] != revision) return;
    _answered[item] = revision;
    _results[item] = result;
    notifyListeners();
  }

  void open(String item, [int index = 0]) {
    opened.value = null;
    opened.value = (item, index);
  }

  @override
  void dispose() {
    _disposed = true;
    unkept?.removeListener(notifyListeners);
    opened.dispose();
    super.dispose();
  }
}

String errorLabel(BridgeDiagnostic error) =>
    'line ${error.line}, ${error.message}';

class CheckSlot extends StatelessWidget {
  const CheckSlot({super.key, required this.checks, required this.item});

  final CodeChecks checks;
  final String item;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: checks,
    builder: (context, _) {
      final result = checks.of(item);
      if (result == null) return const SizedBox.shrink();
      final ws = context.ws;
      if (!result.checked) {
        return Tooltip(
          message: result.reason ?? noHost.reason!,
          child: Focus(
            child: _Slot(
              child: Text(
                'Not checked',
                style: TextStyle(
                  fontSize: WsMetrics.fsCompact,
                  fontWeight: WsMetrics.fwMedium,
                  color: ws.textFaint,
                ),
              ),
            ),
          ),
        );
      }
      final errors = result.diagnostics;
      if (errors.isEmpty) return const SizedBox.shrink();
      final count = errors.length == 1 ? '1 error' : '${errors.length} errors';
      return _ErrorButton(
        key: const Key('check errors'),
        label: count,
        semantics: errors.length == 1
            ? '$count: ${errorLabel(errors.single)}'
            : count,
        onPressed: () => checks.open(item),
      );
    },
  );
}

class _Slot extends StatelessWidget {
  const _Slot({required this.child, this.fill});

  final Widget child;
  final Color? fill;

  @override
  Widget build(BuildContext context) => Container(
    height: 24,
    padding: const EdgeInsets.symmetric(horizontal: WsMetrics.space2),
    decoration: BoxDecoration(
      color: fill,
      borderRadius: BorderRadius.circular(WsMetrics.radiusRound),
    ),
    alignment: Alignment.center,
    child: child,
  );
}

class _ErrorButton extends StatefulWidget {
  const _ErrorButton({
    super.key,
    required this.label,
    required this.semantics,
    required this.onPressed,
  });

  final String label;
  final String semantics;
  final VoidCallback onPressed;

  @override
  State<_ErrorButton> createState() => _ErrorButtonState();
}

class _ErrorButtonState extends State<_ErrorButton> {
  bool _hover = false;
  bool _focus = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: true,
      label: widget.semantics,
      excludeSemantics: true,
      child: FocusableActionDetector(
        mouseCursor: SystemMouseCursors.click,
        onShowHoverHighlight: (on) => setState(() => _hover = on),
        onShowFocusHighlight: (on) => setState(() => _focus = on),
        actions: {
          ActivateIntent: CallbackAction<ActivateIntent>(
            onInvoke: (_) {
              widget.onPressed();
              return null;
            },
          ),
        },
        child: GestureDetector(
          onTap: widget.onPressed,
          child: DecoratedBox(
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(WsMetrics.radiusRound),
              boxShadow: _focus ? focusRing(ws) : null,
            ),
            child: _Slot(
              fill: _hover ? ws.hoverCard : null,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                spacing: 6,
                children: [
                  Icon(
                    LucideIcons.triangleAlert,
                    size: WsMetrics.iconSm,
                    color: ws.danger,
                  ),
                  Text(
                    widget.label,
                    style: TextStyle(
                      fontSize: WsMetrics.fsCompact,
                      fontWeight: WsMetrics.fwSemibold,
                      color: ws.danger,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
