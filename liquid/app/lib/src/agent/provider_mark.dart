import 'package:flutter/material.dart';

import '../theme/svg_path.dart';
import '../theme/tokens.g.dart';
import 'provider_logos.dart';
import 'usage_providers.dart';

const _usageKeys = {'claudeAgent': 'claude'};

String providerInitials(String name) {
  final words = name
      .replaceAllMapped(RegExp(r'([a-z])([A-Z])'), (m) => '${m[1]} ${m[2]}')
      .split(RegExp(r'[^A-Za-z0-9]+'))
      .where((word) => word.isNotEmpty)
      .toList();
  if (words.isEmpty) return '';
  if (words.length == 1) {
    return words.single
        .substring(0, words.single.length.clamp(0, 2))
        .toUpperCase();
  }
  return '${words[0][0]}${words[1][0]}'.toUpperCase();
}

class ProviderMark extends StatelessWidget {
  const ProviderMark({
    super.key,
    required this.instance,
    required this.name,
    this.size = WsMetrics.iconMd,
  });

  final String instance;
  final String name;
  final double size;

  @override
  Widget build(BuildContext context) {
    final logo = providerLogos[instance];
    return Semantics(
      label: name,
      child: ExcludeSemantics(
        child: logo == null ? _initials(context) : _logo(context, logo),
      ),
    );
  }

  Widget _logo(BuildContext context, ProviderLogo logo) {
    final box = logo.viewBox.size;
    final scale = size / box.longestSide;
    final drawn = Size(
      (box.width * scale).clamp(logo.minimum.width, double.infinity),
      (box.height * scale).clamp(logo.minimum.height, double.infinity),
    );
    return SizedBox(
      width: drawn.width.clamp(size, double.infinity),
      height: drawn.height.clamp(size, double.infinity),
      child: Center(
        child: CustomPaint(
          size: drawn,
          painter: _LogoPainter(
            logo,
            dark: Theme.of(context).brightness == Brightness.dark,
          ),
        ),
      ),
    );
  }

  Widget _initials(BuildContext context) {
    final tint = providerColor(context, _usageKeys[instance] ?? instance);
    final on = tint.computeLuminance() > 0.4 ? Colors.black : Colors.white;
    return Container(
      width: size,
      height: size,
      alignment: Alignment.center,
      decoration: BoxDecoration(color: tint, shape: BoxShape.circle),
      child: Text(
        providerInitials(name),
        maxLines: 1,
        style: TextStyle(
          color: on,
          fontSize: size * 0.45,
          height: 1,
          fontWeight: WsMetrics.fwSemibold,
        ),
      ),
    );
  }
}

class _LogoPainter extends CustomPainter {
  const _LogoPainter(this.logo, {required this.dark});

  final ProviderLogo logo;
  final bool dark;

  @override
  void paint(Canvas canvas, Size size) {
    final box = logo.viewBox;
    canvas.scale(size.width / box.width, size.height / box.height);
    canvas.translate(-box.left, -box.top);
    for (final shape in logo.shapes) {
      canvas.drawPath(
        svgPath(shape.path),
        Paint()
          ..isAntiAlias = true
          ..color = dark ? shape.dark : shape.light,
      );
    }
  }

  @override
  bool shouldRepaint(_LogoPainter old) => old.logo != logo || old.dark != dark;
}
