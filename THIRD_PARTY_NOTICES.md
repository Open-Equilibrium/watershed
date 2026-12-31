# Third-Party Notices

Watershed-authored files remain licensed under `AGPL-3.0-only` unless otherwise stated. Vendored third-party material retains its own license.

## OpenClaw Agent Skills

- Purpose: vendored development/repository tooling; not Watershed product runtime.
- License: MIT.
- License text is bundled with the vendored material.
- Copyright notice: `Copyright (c) 2026 openclaw`.
- Upstream/source: `openclaw/agent-skills`.

## Lucide

- Purpose: icon font bundled into the Liquid app; `lucide-static` 1.61.0, `font/lucide.ttf`.
- License: ISC; icons derived from Feather are MIT.
- License text is bundled with the vendored material in `liquid/app/assets/fonts/LICENSE-lucide` and shipped as an app asset.
- Copyright notice: `Copyright (c) 2026 Lucide Icons and Contributors`; `Copyright (c) 2013-present Cole Bemis`.
- Upstream/source: `lucide-icons/lucide`.

## Ahem

- Purpose: test font with simple metrics that Liquid and Chromium lay out alike (`liquid/app/test/css_conformance/Ahem.ttf`); used by tests only, never shipped.
- License: public domain; CC0 1.0 where that is not recognized.
- Upstream/source: `www.w3.org/Style/CSS/Test/Fonts/Ahem`; this copy is version 1.1 from the Flutter SDK.

## Excalifont

- Purpose: the hand-drawn typeface of Liquid's Whiteboard Blocks (ADR-0306); the 2024 release's `Excalifont-Regular.woff2`, converted to TrueType unchanged.
- License: SIL Open Font License 1.1, with no Reserved Font Name.
- License text is bundled with the vendored material in `liquid/app/assets/fonts/LICENSE-excalifont` and shipped as an app asset.
- Copyright notice: `Copyright (c) 2024 by Excalidraw`.
- Upstream/source: `plus.excalidraw.com/excalifont`.

## Liquid Serif

- Purpose: the face of Liquid's Page titles and section headings; a Modified Version of Gentium Book Bold 7.000, subset to Latin, Greek and Cyrillic with hinting removed, renamed because "Gentium" and "SIL" are Reserved Font Names; every kept glyph's outline and advance equal the upstream file's.
- License: SIL Open Font License 1.1, with Reserved Font Names "Gentium" and "SIL".
- License text is bundled in `liquid/app/assets/fonts/LICENSE-liquid-serif` and shipped as an app asset.
- Copyright notice: `Copyright (c) 2003-2025 SIL Global`.
- Upstream/source: `software.sil.org/gentium` (`GentiumBook-7.000.zip`, also `silnrsi/font-gentium` v7.000).

## rough.js

- Purpose: the hand-drawn lines of Liquid's Whiteboard Blocks, ported to Dart in `liquid/app/lib/src/whiteboard/rough.dart` (ADR-0306).
- License: MIT.
- License text is bundled in `liquid/app/assets/licenses/LICENSE-roughjs` and shipped as an app asset.
- Copyright notice: `Copyright (c) 2019 Preet Shihn`.
- Upstream/source: `rough-stuff/rough` 4.6.6.

## QuickJS-NG

- Purpose: JavaScript engine that runs App code in the App worker (ADR-0337, ADR-0340), vendored as C in `rquickjs-sys` 0.15.0.
- License: MIT.
- License text: `quickjs/LICENSE` in the `rquickjs-sys` 0.15.0 crate, which the App worker compiles.
- Copyright notice: `Copyright (c) 2017-2026 Fabrice Bellard`; `Copyright (c) 2017-2024 Charlie Gordon`; `Copyright (c) 2023-2026 Ben Noordhuis`; `Copyright (c) 2023-2026 Saúl Ibarra Corretgé`.
- Upstream/source: `quickjs-ng/quickjs` v0.18.0, the version `rquickjs-sys` 0.15.0 vendors.

## hexane

- Purpose: the compressed columns under Automerge, which holds Liquid's documents; `hexane` 1.0.0-alpha.6 from crates.io. `liquid/hexane` replaces its `RawColumn` with a type written after it (ADR-0409).
- License: MIT; the published crate holds no license file, so the text is that of its repository.
- License text: `liquid/app/assets/licenses/LICENSE-hexane`, shipped as an app asset and shown in Settings → General → Licenses.
- Copyright notice: `Copyright (c) 2019-2021 the Automerge contributors`.
- Upstream/source: `automerge/automerge`, `rust/hexane` at `5d528e77734afda035495be74805fbf32004ee8f`.

## AWS-LC

- Purpose: the C cryptography library under aws-lc-rs: rustls's provider for every TLS connection of Meta-Harness, and the encryption of Liquid's private texts; vendored as C in `aws-lc-sys` 0.48.0 (AWS-LC 5.16.0) and compiled into the Rust binaries.
- License: ISC, Apache-2.0, MIT and BSD-3-Clause by component, with public-domain (CC0) reference code; `aws-lc/LICENSE` says which component carries which license.
- License text: `aws-lc/LICENSE` in the `aws-lc-sys` 0.48.0 crate.
- Copyright notice: `Copyright Amazon.com, Inc. or its affiliates`; `Copyright (c) 2014-2024 Google Inc.`; `Copyright (c) 2025-2026 Google Inc.`; `Copyright (c) 1998-2011 The OpenSSL Project`; `Copyright (c) 1995-1998 Eric Young`; `Copyright (c) The mlkem-native project authors`; `Copyright (c) The mldsa-native project authors`; `Copyright (c) 2015-2020 the fiat-crypto authors`; `Copyright (C) 2017 - 2025, Stephan Mueller`.
- Upstream/source: `aws/aws-lc-rs` v1.20.0 (`aws-lc-sys` 0.48.0), and `aws/aws-lc` v5.16.0, the AWS-LC release it vendors.

## Ghostty (libghostty-vt)

- Purpose: the terminal engine of Liquid's terminal, compiled from the pinned source with Zig (ADR-0351); the prebuilt library is never used.
- License: MIT.
- License text is bundled in `liquid/app/assets/licenses/LICENSE-ghostty` and shipped as an app asset.
- Copyright notice: `Copyright (c) 2024 Mitchell Hashimoto, Ghostty contributors`.
- Upstream/source: `ghostty-org/ghostty` at the commit `libghostty` pins in its `ghostty.version`.

## libghostty and flterm

- Purpose: Dart bindings and the Flutter terminal widget that draw Liquid's terminal (ADR-0351); pub packages, not vendored.
- License: MIT; the `LICENSE` file of each package.
- Copyright notice: `Copyright (c) 2026 Elias Andualem`.
- Upstream/source: `elias8/libghostty`, packages `libghostty` 0.0.13 and `flterm` 0.0.6.

## webview_flutter

- Purpose: the macOS WebKit view of agent-written HTML, artifacts and notebooks: `webview_flutter` 4.14.1 with `webview_flutter_wkwebview` 3.27.2, and their transitive `webview_flutter_platform_interface` 2.15.1 and `webview_flutter_android` 4.14.1; pub packages, not vendored.
- License: BSD-3-Clause; the `LICENSE` file of each package.
- Copyright notice: `Copyright 2013 The Flutter Authors`.
- Upstream/source: `flutter/packages`, the `webview_flutter` directory.

## T3 Code

- Purpose: the pinned agent server that the Meta-Harness bundle carries and its service runs (ADR-0281, ADR-0296); its release archive is shipped unchanged.
- License: MIT; the archive lists its own components' licenses in `client/third-party-licenses.json`; the one for Linux also carries GCC's `libatomic` (GPL-3.0-or-later WITH GCC-exception-3.1) with `lib/libatomic.so.1.LICENSE`.
- License text: `meta-harness/LICENSE-t3code`, shipped in the bundle.
- Copyright notice: `Copyright (c) 2026 T3 Tools Inc.`
- Upstream/source: `pingdotgg/t3code`, the release that `meta-harness/t3.lock` pins.

## BetterOffice

- Purpose: the engines of Liquid's Office previews (ADR-0379): files of `@betteroffice/docx`, `xlsx` and `pptx` 0.6.1 and `@betteroffice/fonts` 0.5.0, unchanged, repacked by `scripts/install-viewers.mjs`.
- License: Apache-2.0; the WebAssembly includes ruzstd, twox-hash and wuff (MIT), lol_alloc (MIT) and Zstandard (BSD-3-Clause).
- License text: `liquid/app/assets/office/engine/LICENSE`, shipped as an app asset and shown in Settings → General → Licenses.
- Upstream/source: `openooxml/betteroffice`, the versions that `liquid/viewers.lock` pins.

## Office fonts

- Purpose: the faces Office previews draw with: the assets of `@betteroffice/fonts`, `fonts-latin` and `fonts-cjk` 0.5.0 without Noto Serif SC, unchanged.
- License: SIL Open Font License 1.1; several with Reserved Font Names.
- License text and every copyright notice: `liquid/app/assets/office/fonts/LICENSE`, shipped as an app asset and shown in Settings → General → Licenses.
- Upstream/source: `openooxml/betteroffice`; each font's own project is named in that file.

## PDF.js

Linux PDF previews use the main module, worker, character maps, standard fonts and image codecs of [Mozilla PDF.js](https://github.com/mozilla/pdf.js), unchanged from `pdfjs-dist` 6.5.438 (Apache-2.0). The Foxit Fixed and Serif families, Dingbats and Symbol use the PDFium BSD-3-Clause license. Adobe character maps use BSD-3-Clause. [License texts and notices](liquid/app/assets/licenses/LICENSE-pdfjs), including the bundled fonts and codecs, appear in Settings → General → Licenses.

## pele

- Purpose: draws Mermaid diagrams (ADR-0384): `dist/pele.global.js` of `pele` 1.8.0, unchanged, installed by `scripts/install-viewers.mjs`.
- License: MIT; one icon ISC.
- License text: `liquid/app/assets/licenses/LICENSE-pele`, shipped as an app asset and shown in Settings → General → Licenses.
- Copyright notice: `Copyright (c) 2026 kepano`; `Copyright (c) 2026 Lucide Icons and Contributors`
- Upstream/source: `obsidianmd/pele`, the version that `liquid/viewers.lock` pins.

## T3 Code and opencode preview code

- Purpose: `liquid/app/assets/office/viewer/` and parts of `liquid/app/assets/previews/`, adapted from T3 Code 0.1.17, whose Office viewer is adapted from opencode.
- License: MIT.
- License text: the `LICENSE` file of both folders, shipped as app assets and shown in Settings → General → Licenses.
- Copyright notice: `Copyright (c) 2026 T3 Tools Inc.`; `Copyright (c) 2025 opencode`.
- Upstream/source: `pingdotgg/t3code`, `apps/web/src/components/files`.

## Provider logos

- Purpose: the provider marks in Liquid's model chip and model picker, `liquid/app/lib/src/agent/provider_logos.dart`, which holds each source file's vector paths and colours unchanged; used only to identify the provider, as T3 Code does, never as Liquid's branding or to imply endorsement.
- Trademarks: each logo is a trademark of its owner and is not covered by Watershed's license.
- Codex: OpenAI's Blossom, `OAI_OpenAI-Blossom_Black.svg` and `_White.svg` from `OpenAI-logos.zip` at `openai.com/brand`, drawn without the file's built-in clear space, as T3 Code does, by the maintainer's decision of 2026-12-21; terms: OpenAI Brand Guidelines and Trademark Usage Terms (use as supplied, only where it relates directly to OpenAI services).
- Claude: the Claude mark, the vector path and colour of `ClaudeAI` in T3 Code 0.1.17's `apps/web/src/components/Icons.tsx`, unchanged; it only identifies the provider and implies no endorsement by Anthropic. Anthropic's Trademark Guidelines ask for prior approval of such use; no approval has been obtained, and the maintainer accepted this on 2026-12-21.
- Grok Build: Cursor's cube, `General Logos/Cube/SVG/CUBE_2D_LIGHT.svg` and `_DARK.svg` from `cursor-brand-assets.zip` at `cursor.com/brand` ("Cursor is now Grok Build"); terms: Cursor brand guidelines.
- OpenCode: `opencode-logo-transparent-light.svg` and `-dark.svg` at `opencode.ai/brand`, at least 16 × 20 points; terms: OpenCode brand guidelines, trademarks of Anomaly.
- Pi: the badge `favicon.svg` from the press kit at `pi.dev/press-kit`, light and dark fills; terms: none stated beyond the press kit.
- Initials instead: Antigravity (Google requires approval for product icons), Muse Code (Meta: "All usage of the Meta logo requires approval") and Grok (T3 Code shows no logo).
