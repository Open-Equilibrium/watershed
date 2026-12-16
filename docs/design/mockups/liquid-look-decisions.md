# Liquid look: maintainer decisions

Status: APPROVED by the maintainer 2026-12-16 and handed to the implementer thread (Liquid M3b) for its scope; final round 8b — design-look-final.html and design-look-card.html (A r2 changed, O r3 AGREE unchanged; both 10/10), shared-parts fingerprint 324b415eb95a283b. Private artifact: https://claude.ai/artifact/8QKmuGgZ5L7B2CLBMeWiUG (card + final.html).

## Decided
- 2026-12-15 · Inbox stays in the rail (ADR-0239 unchanged). Reason: it collects across all Workspaces and agent hosts; inside one Workspace the others' items would be hidden.
- 2026-12-15 · Sidebar follows the accepted ADRs: agents (Tide included) are Chats, no Agents section (ADR-0239); Pages and Tables sections (ADR-0244).
- 2026-12-15 · Popups and the composer use glass like Apple's and T3's prompt input; the designers set the transparency. Floating layers only; opaque under Reduce Transparency.
- 2026-12-15 · Target: about 8 h a day for practically everyone — delightful, easy to read, easy on the eyes, inclusive.
- 2026-12-15 · Icons: the "Tumbled" set from Sea Glass is approved. Shipping (custom set or Phosphor base) still open.
- 2026-12-15 · Light theme: warm paper (never pure white), as in Sea Glass, approved.
- 2026-12-15 · Rail as in Meniscus (logo, Inbox, Pages, Chats; settings and avatar at the foot) liked.
- 2026-12-15 · No search field in the sidebar; ⌘K opens the PowerBar (glass), where you search. A visible replacement entry is still to be decided (maintainer's idea: Ask Tide next to the avatar).
- 2026-12-16 · Workspace switcher sits directly above the Pages section (top of the sidebar; ADR-0239 stays valid). Collapse stayed at the foot (2026-12-15); designers may propose otherwise.
- 2026-12-15 · All floating layers are glass, including the composer's suggestion list (as in T3).
- 2026-12-15 · First tab aligns with the Page card's left edge; Tide panel top aligns with the Page card's top; tabs are plain rounded, no wave.
- 2026-12-15 · Selection: the Confluence wave (flat meniscus tail), not Meniscus's pinched join.
- 2026-12-15 · Review: Meniscus's ledge rejected; comment-style bar without wave preferred, glass popup to be compared; Keep neutral, never cyan.

- 2026-12-16 · Selected tab joins the Page card with a flowing transition (no seam); not the sidebar's wave.
- 2026-12-16 · Diff values without arrows: old struck through, new marked.
- 2026-12-16 · One radius family for window, cards, prompt input, review UI and popups.
- 2026-12-16 · Glass means visible T3-like transparency (content behind clearly visible, blurred) on every floating layer, PowerBar included.
- 2026-12-16 · PowerBar input has no magnifier: it runs actions, opens things and asks Tide, not only search.
- 2026-12-16 · Review form compared as two full versions: inline bar (mix-3) vs one floating glass popup over the Page, content scrolling beneath (mix-4).

- 2026-12-16 · Base: mix-4 (Popup) liked; mix-3 (Bar) not pursued.
- 2026-12-16 · Collapse-sidebar button in the title bar next to the window controls (replaces 2026-12-15 "foot").
- 2026-12-16 · Proposed by the maintainer, in mix-5: PowerBar renamed "Command Center"; its entry is a search-field-shaped button in the top row next to the collapse icon; the rail loses its PowerBar item. Needs GLOSSARY, guidelines and ADR-0236 updates when built.
- 2026-12-16 · Open bar placeholder: "Search, open a Page or Table, run an action or ask Tide".
- 2026-12-16 · Too many rounded shapes read as AI slop; rounding and typography decided by studies. Typography may move away from the system font.

- 2026-12-16 · Typography: Ledger (Charis Bold for the Page title and headings, system font elsewhere).
- 2026-12-16 · Command Center opens as a centred popup (not in place at the entry).
- 2026-12-16 · The Command Center entry shows its shortcut (⌘K; Ctrl K off macOS). Exception to guidelines principle 6, like ADR-0295; record there when built.
- 2026-12-16 · Rounding: every popup gets a subtle radius like Ledger's Page; Pages keep it; the open tab and the sidebar selection take the same subtle radius and stay round.
- 2026-12-16 · Collapsed review keys become a glass popup with four icon keys (no step to the next change).
- 2026-12-16 · Buttons have no fill at rest; hovered, focused or primary they are fully round, as in T3.
- 2026-12-16 · The composer loses its @ button; its placeholder names the prefixes, as T3's does.
- 2026-12-16 · Less space between the Page title and its content.
- 2026-12-16 · Round-6 picks: 1C review keys (glass, violet rim, orb); 2D violet change numbers, current one underlined; 3B entry "Search, run or ask ⌘K"; 4B Command Center placeholder with prefixes; 5B composer placeholder, round Send; 6B bare buttons, round on hover, focus and primary; 7 one 6 px radius; 8C soft pool behind the selected rail icon; 10B compact title; 11B one Tide tab joined to its card.
- 2026-12-16 · Two mix-6 versions to hill-climb: one with 9A (wave), one with 9C (wave with a soft start) at the corresponding places.
- 2026-12-16 · Revert glyph ↶. Tide's composer gets / commands.
- 2026-12-16 · @ finds people and agents: Command Center "Search or ask Tide. / blocks, > actions, @ people and agents"; composer "Ask Tide. @ mention, / commands".
- 2026-12-16 · Two final variants: list highlight as row fill (14A) and as a pool behind the icon with a bold row (14B); proposed pairing 9A+14A and 9C+14B.
- 2026-12-16 · No per-heading font switching: headings use one face consistently across the app, or everything uses one face. A subset font is renamed "Liquid Serif".
- 2026-12-16 · Colour code kept (13C): violet rim on glass that belongs to Tide, cyan on a person's, neutral on menus, tooltips and the Command Center; colour never alone. Its value shows once Tide and colleagues edit the same Page.
- 2026-12-16 · Pairing: mix-6a = 9A + 14A, mix-6b = 9C + 14B. 9C's soft start applies to the selected Page and Chat rows, not to tabs.
- 2026-12-16 · Heading face: an OFL serif with full Latin, Greek and Cyrillic replaces Charis, chosen by measurement as closest to Ledger's Charis Bold, shipped as a renamed subset "Liquid Serif"; other scripts use the system's serif-style face, so headings are serif in every language.
- 2026-12-16 · Settings in the rail foot: a gear in the Tumbled style (sliders read as filters), no visible label, accessible name and tooltip "Settings".
- 2026-12-16 · Final base: mix-6a, plus 9C's soft start on the selected Page and Chat rows; list highlight stays the row fill (14A); the current change number is bold only, no underline.
- 2026-12-16 · Title to content must shrink further (vertical, Page card top to first Block).
- 2026-12-16 · Capabilities icon: C · Hammer (in the rail foot above the gear), to be brought to 10/10.
- 2026-12-16 · Code Block look approved; Liquid shows syntax errors where it can parse the language, without running the code.
- 2026-12-16 · Deliverables: the final look plus a design card, also published as a private artifact.

- 2026-12-16 · Round 8 (feedback-r8/): title zone reverts to mix-6a's (66 px; 139 px at 200 %). Code Block header drops "runs on the agent host"; the space holds the check status. One pool size and a visible hover for every rail item. The comparison strip drops the slanted r6 hammer. SKILL.md never embeds a script, only references it. Syntax/compile check runs on the agent host with the interpreter (V-Spec, ADR-0360), not in Liquid; no button; error display must not move lines.

- 2026-12-16 · Round 8 picks: 15A skill as a folder (SKILL.md references its scripts; no Scripts section); 16A error marker in the number lane + glass popup with message and "Fix with Tide" (Tide on click only).

- 2026-12-16 · Scripts and MCP servers are Code Blocks kept in their own document, like Tables (variant A): own sidebar row under the skill folder, own full editor surface (file name as title, no Page wrapper), on Pages only as a synced View; Page Code Blocks stay never-run snippets. Needs an ADR-0360 / GLOSSARY amendment when built.

- 2026-12-16 · Round 8b: one frame for code on Pages, the snippet's recessed box with its header inside; a Script View uses it too ("Script view · in sync"); Table Views keep their title row. Error popup keeps the shared glass with a neutral rim (violet rim only on Tide's own surfaces).

- 2026-12-16 · Round 8b: a selected rail item shows a solid ink glyph (inner lines cut out) on the soft pool, ≥ 12.99:1 to the chrome; hover keeps the outline glyph on a round fill; no Increase Contrast bar.

## Open
- Host status in the Code Block header (my recommendation, built in round 8, awaiting the maintainer's OK): silent when all hosts pass; "1 error" when any host fails; host name only when hosts disagree; "Not checked" when none is reachable; per-host list in the options menu.
- Nothing open for round 6.
- Own typeface (maintainer asked 2026-12-16). Recommendation: not now; pick a direction with OFL fonts first, later a renamed modification of an OFL family or a custom Latin display face, other scripts via system/Noto.
- Font (system font so far), icon shipping (custom set or a licensed base set), motion beyond the orb, light seam, review form (popup, bar or margin), reach into the content canvas.
