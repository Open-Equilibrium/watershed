import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

Future<void> main(List<String> args) async {
  await build(args, (input, output) async {
    if (!input.config.buildCodeAssets) return;
    final name = input.config.code.targetOS.dylibFileName('liquid_app_layout');
    output.assets.code.add(CodeAsset(
      package: input.packageName,
      name: 'src/rust/frb_generated.io.dart',
      linkMode: DynamicLoadingBundled(),
      file: input.packageRoot.resolve('drawdata/../$name'),
    ));
  });
}
