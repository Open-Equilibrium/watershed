# Writing a Liquid App

Write TSX and CSS as for a web page. Liquid draws them itself, with the look of Chromium, and adds no style of its own. `app check` names what is not supported, with its line and what to use instead, so try first; this guide holds only what differs without a message or costs you a round.

## Files

- `app.ts` holds the data, `ui.tsx` exports the view as default. Import from `liquid:app` only, never from `react`. Start from the files `app new` makes.
- An action's arguments are never optional: pass each one it declares, with `""` or `-1` for none.
- Set a link with a list of row IDs, or one row ID for a single link.
- Only an action that a person's press, key, choice or submit runs starts the person's Automations; one from an effect, a timer, arriving data, `onBlur` or `onFocus`, or after the handler waited for a timer or for a file's content, is saved and starts none.
- To add or change many rows, run one action once: it takes all or none, and one Undo takes them back. Pass a list as JSON in a `text()` argument. `list()` returns 100 rows unless you set `limit`, at most 500.
- Import every stylesheet (`import "./styles.css"`) and picture (`import photo from "./photo.png"`). In CSS write `url("./paper.png")`.
- Write a picture or font from its file: `liq app draft write <app> photo.png --file photo.png`. SVG and code are text, at most 256 KB per write. `liq app read <app> --save photo.png=copy.png` saves one from the App.
- In `writing-mode: vertical-rl`, wrap a short number in one span with `text-combine-upright: all`. It takes one character space.
- Use `text-emphasis: filled sesame red` or set `text-emphasis-style` and `text-emphasis-color` separately. Choose `filled` or `open` with `dot`, `circle` or `sesame`. Leave room above horizontal text or to the right of vertical text.
- Put one float before the prose and give it `shape-outside: circle(50%)`. The curve follows the margin box. Competing floats and floats inside a line keep rectangular wrapping.
- For a numeric fraction use `<math><mfrac><mn>3</mn><mn>8</mn></mfrac></math>`. It reads and copies as `3/8`. Use `display="block"` on `math` to centre a formula and `<mo>=</mo>` between fractions. Use plain text or numbers in `mn` and `mo`.
- System fonts exist only on some computers: add the font file, or name a fallback.

## The App is the window

- An App stands in a Page, often about 700 px wide, 340 px beside a chat, and grows with its content. `vw` and `@media (width)` mean the App; `vh`, `position: fixed` and `sticky` follow the visible height.
- In dark, text and fields without a colour of yours turn light on dark. Set `color` wherever you set `background`, and handle dark with `@media (prefers-color-scheme: dark)`; a design for light only sets `color` and `color-scheme: light` on its root element. To look like Liquid use `var(--liquid-background)`, `-surface`, `-border`, `-text`, `-text-muted`, `-accent`, `-success`, `-warning`, `-danger`, `-data1`, `-data2`, `-data3`.
- Motion and frames pause out of view and stop under reduced motion: the last keyframe must look right alone, and a game computes from the time it is given, never from a count of frames.
- Keys arrive only while the focus is inside the App; an element needs `tabIndex={0}` to take it. Liquid's own shortcuts win. `focus()`, `autoFocus` and `showModal()` take the focus only if the App has it or was just pressed.
- A person can select and copy the text of an App; set `user-select: none` where a drag or double click means something else.
- Date and time fields have the values, limits and events of the web and show the person's own date order and clock; code cannot learn which.

## What an App cannot do

- It has no internet, storage, sound, video or printing, and code cannot read or fill the clipboard; `onPaste` gets the plain text a person pastes. What must last goes into a table; state ends when the App closes.
- Code cannot open an address. Only a press on `<a href="https://…">` asks the person, then opens the browser. `<a href="#id">` scrolls. A press on `<a href="row:alias/id">` opens the row’s Page in Liquid for a readable connected Table.
- Only a person's press on `<input type="file">` or its `<label>` opens the file dialog. Read with `await file.text()`, `.bytes()` or `.arrayBuffer()`; a chosen picture cannot be shown.
- `Date` and `Intl` use the time zone of the person's computer. The only other one is `timeZone: "UTC"`.

## Drawn differently

- Inside `columns` a table, flex or grid box is never split, and one taller than its column comes out wrong. Use blocks there, or give small cards `break-inside: avoid`.
- Scroll bars lie over the content and take no room.
- `contentEditable` holds plain text only: read `event.currentTarget.textContent` in `onInput` or `onBlur`.

## Drawing

- Charts and icons: inline `<svg>`. Code that decides each frame: `<canvas animate draw={(c, { time, dt, width, height }) => …}>`, sized in CSS, seconds as unit, state in `useRef`. Do not call a state setter every frame; `useInterval` takes 50 ms or more.
- A view is limited in elements and bytes: draw a dense map as one `<path>` per colour or on a canvas.
- Give every field a `<label>` or `aria-label`, and every meaningful `svg` and `canvas` a `role="img"` and an `aria-label`. Screen readers and agents get only that text.

## Look at it

`app check` measures nothing. After it passes, render the draft and open the picture in light mode, with `--dark`, at `--width 340` and once with long names. Liquid must be running on macOS or Linux x86-64 (Wayland or X11). Its window can stay minimised.

`liq app render <app> shot.png --do "click:Add" --do "type:Name>Ada"` acts on a copy, as a person would, and then takes the picture. Steps, in order: `click:Label`, `hover:Label`, `type:Label>text` (a date as `2026-12-31`, a choice by its words), `key:Enter`, `key:ArrowLeft*3`, `key:Shift+ArrowLeft` or `hold:ArrowLeft>0.5` (seconds) to the element with the focus (click it first), `drag:Label>40,0`, `scroll:300` for the Page, `scroll:Label>200` inside an element, `wait:1` in seconds. Try every action once this way. A label is the element's text or `aria-label`; `.2` names the third element that reacts. Each render starts afresh. `file:Label>path` chooses a file of yours for that render only (`file:Label>a.csv>b.csv` for several); a link or folder is refused. `notes` names elements wider than the App.
