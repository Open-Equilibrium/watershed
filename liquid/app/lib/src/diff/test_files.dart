// T3 Code's rule for test files (packages/shared/src/changedFileKind.ts): a changed file counts as
// a test or a mock by its name or its folders alone, and a generated file never does.

const _generatedFiles = {
  'bun.lock',
  'bun.lockb',
  'cargo.lock',
  'composer.lock',
  'deno.lock',
  'flake.lock',
  'gemfile.lock',
  'go.sum',
  'gradle.lockfile',
  'mix.lock',
  'npm-shrinkwrap.json',
  'package-lock.json',
  'packages.lock.json',
  'pipfile.lock',
  'pnpm-lock.yaml',
  'podfile.lock',
  'poetry.lock',
  'pubspec.lock',
  'uv.lock',
  'yarn.lock',
};

final _generatedName = RegExp(
  r'(\.generated\.|\.gen\.|\.g\.dart$|\.pb\.go$|_pb2(_grpc)?\.py$|\.pb\.(cc|h)$|\.min\.(js|css)$|\.([cm]?js|jsx|d\.[cm]?ts|css)\.map$)',
  caseSensitive: false,
);

const _generatedDirs = {'__generated__', '_generated', 'generated'};

final _mockName = RegExp(
  r'(\.snap$|\.(mocks?|fixtures?|stubs?|fakes?)\.[^.]+$)',
  caseSensitive: false,
);

// Case-sensitive after the prefix: `MockClock.ts` is a mock, `Mockup.ts` is not.
final _mockPrefix = RegExp(
  r'^([Mm]ocks?|[Ff]ixtures?|[Ss]tubs?|[Ff]akes?)([-_.A-Z]|$)',
);

const _mockDirs = {
  '__fixtures__',
  '__mocks__',
  '__snapshots__',
  'fakes',
  'fixture',
  'fixtures',
  'mock',
  'mocks',
  'stubs',
  'testdata',
};

final _testName = RegExp(
  r'(\.(test|spec|e2e|eval|stories)\.[^.]+$|\.(test|spec)-d\.[cm]?[jt]sx?$|\.cy\.[cm]?[jt]sx?$|_(tests?|spec)\.[^.]+$|^test_.+\.py$|^conftest\.py$|^(vitest|jest)\.setup\.[^.]+$)',
  caseSensitive: false,
);

// Case-sensitive: `FooTest.java` is a test class, `Latest.java` is not.
final _classTestName = RegExp(
  r'(Tests?|Spec)\.(java|kt|kts|scala|groovy|cs|php|swift|m)$',
);

const _testDirs = {
  '__tests__',
  '__test__',
  'cypress',
  'e2e',
  'evals',
  'spec',
  'specs',
  'test',
  'tests',
};

/// Whether a changed file, by its path, is a test or a test mock.
bool isTestFile(String path) {
  final folders = path.split('/');
  final name = folders.removeLast();
  final dirs = [for (final dir in folders) dir.toLowerCase()];
  bool inDir(Set<String> set) => dirs.any(set.contains);
  if (_generatedFiles.contains(name.toLowerCase()) ||
      _generatedName.hasMatch(name) ||
      inDir(_generatedDirs)) {
    return false;
  }
  if (_mockName.hasMatch(name) ||
      _mockPrefix.hasMatch(name) ||
      inDir(_mockDirs)) {
    return true;
  }
  return _testName.hasMatch(name) ||
      _classTestName.hasMatch(name) ||
      inDir(_testDirs);
}
