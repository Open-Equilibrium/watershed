import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../controls.dart' show SmallIcon, focusRing;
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

class const CheckHost(final String name, final CheckText check);

const noHost = BridgeCheck(
  checked: false,
  reason: 'No agent host reachable',
  diagnostics: [],
);

class CodeChecks({
  required final List<CheckHost> Function() hosts,
  final ValueListenable<List<BridgeCodeReview>>? unkept,
}) extends ChangeNotifier {
  this {
    unkept?.addListener(notifyListeners);
  }

  final opened = ValueNotifier<(String, int)?>(null);

  final _results = <String, BridgeCheck>{};
  final _revisions = <String, int>{};
  final _answered = <String, int>{};
  final _files = <String, CodeFile>{};
  bool _disposed = false;

  BridgeCheck? of(String item) => _results[item];

  List<BridgeDiagnostic> errorsOf(String item) =>
      _results[item]?.diagnostics ?? const [];

  List<BridgeDiagnostic> errorsIn(String item, String text) =>
      _files[item]?.text == text && !_pending(item) ? errorsOf(item) : const [];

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
      if (_files[file.item] == file &&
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
    _files[item] = (item: item, file: file, text: text, mcpServer: mcpServer);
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

class const CheckSlot({
  super.key,
  required final CodeChecks checks,
  required final String item,
}) extends StatelessWidget {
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

class const _Slot({required final Widget child, final Color? fill})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    height: 24,
    padding: const .symmetric(horizontal: WsMetrics.space2),
    decoration: BoxDecoration(
      color: fill,
      borderRadius: .circular(WsMetrics.radiusRound),
    ),
    alignment: .center,
    child: child,
  );
}

class const _ErrorButton({
  super.key,
  required final String label,
  required final String semantics,
  required final VoidCallback onPressed,
}) extends StatefulWidget {
  @override
  State<_ErrorButton> createState() => _ErrorButtonState();
}

class _ErrorButtonState() extends State<_ErrorButton> {
  bool _hover = false;
  bool _focus = false;

  @override
  Widget build(BuildContext context) {
    final ws = context.ws;
    return Semantics(
      button: true,
      label: widget.semantics,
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
          child: ExcludeSemantics(
            child: DecoratedBox(
              decoration: BoxDecoration(
                borderRadius: .circular(WsMetrics.radiusRound),
                boxShadow: _focus ? focusRing(ws) : null,
              ),
              child: _Slot(
                fill: _hover ? ws.hoverCard : null,
                child: Row(
                  mainAxisSize: .min,
                  spacing: 6,
                  children: [
                    SmallIcon(LucideIcons.triangleAlert, ws.danger),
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
      ),
    );
  }
}
