---
name: Loft
colors:
  canvas: "#08090a"
  surface: "#0d0e10"
  field: "#121316"
  raised: "#17191c"
  raised-hover: "#212328"
  scrollbar: "#2c2f35"
  line: "rgba(255,255,255,0.07)"
  line-strong: "rgba(255,255,255,0.12)"
  fg: "#eceae4"
  fg-2: "#a9a8a3"
  fg-3: "#85857f"
  primary: "#c8f26d"
  primary-dim: "#8fb04a"
  on-primary: "#08090a"
  good: "#7fd99a"
  warn: "#f2c46d"
  bad: "#f27d6d"
  info: "#8cb8ff"
  merged: "#b99bff"
  seq-0: "#17191c"
  seq-1: "#2e3a1c"
  seq-2: "#4f6a26"
  seq-3: "#86b33a"
  seq-4: "#c8f26d"
  series-user: "#78a326"
  series-auto: "#8c7cf0"
typography:
  body:
    fontFamily: Geist
    fontSize: 13.5px
    lineHeight: 1.5
  chat:
    fontFamily: Geist
    fontSize: 14px
    lineHeight: 1.625
  label:
    fontFamily: Geist
    fontSize: 13px
  eyebrow:
    fontFamily: Geist Mono
    fontSize: 10.5px
    letterSpacing: 0.14em
  mono:
    fontFamily: Geist Mono
    fontSize: 12.5px
  display:
    fontFamily: Instrument Serif
rounded:
  sm: 6px
  md: 12px
  lg: 16px
  full: 9999px
spacing:
  xs: 4px
  sm: 8px
  md: 12px
  lg: 16px
  xl: 24px
components:
  button:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.fg}"
    rounded: "{rounded.full}"
    padding: 6px 12px
    typography: "{typography.label}"
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.full}"
    padding: 6px 14px
    typography: "{typography.label}"
  button-ghost:
    textColor: "{colors.fg-2}"
    rounded: "{rounded.full}"
    padding: 6px 10px
  input:
    backgroundColor: "{colors.field}"
    textColor: "{colors.fg}"
    rounded: "{rounded.md}"
    padding: 8px 12px
    typography: "{typography.body}"
  panel:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.lg}"
  chip:
    textColor: "{colors.fg-2}"
    rounded: "{rounded.full}"
    padding: 2px 8px
    typography: "{typography.mono}"
  eyebrow:
    textColor: "{colors.fg-3}"
    typography: "{typography.eyebrow}"
  skeleton:
    backgroundColor: "{colors.raised}"
    rounded: "{rounded.sm}"
  run-indicator:
    textColor: "{colors.fg-2}"
    typography: "{typography.mono}"
---

## Overview
Loft is a dark command center for agents at work: calm near-black surfaces, warm off-white text, and one spring-green accent that marks what you can act on. It's dense like a terminal but soft at the edges: round pills, rounded panels, sticker avatars, and a faint film grain over everything. One look on the web, the iPhone and the Mac.

## Colors
- Surfaces step up from `{colors.canvas}` (the page) to `{colors.surface}` (panels), `{colors.field}` (inputs, composer) and `{colors.raised}` (buttons, raised rows). Borders are hairlines: `{colors.line}`, and `{colors.line-strong}` for controls.
- Text has three levels: `{colors.fg}`, `{colors.fg-2}` (secondary) and `{colors.fg-3}` (labels, times, eyebrows).
- `{colors.primary}` is the only accent: primary buttons, links, the live dot, focus rings and selection. Never more than one primary button per view.
- Status colours (`good`, `warn`, `bad`, `info`, `merged`) are reserved for state and always sit next to an icon or a label, never alone.
- Charts use the one-hue `seq-0`…`seq-4` ramp, and `series-user` / `series-auto` for the two-series pair.
- The web is dark only. The iPhone and Mac add a light appearance with the same warm greys inverted; it follows the system.

## Typography
Geist for everything you read, Geist Mono for machine things (ids, paths, times, chips, eyebrows), and Instrument Serif only for rare display moments. Sizes are small and exact: 13–14 px body, 10.5 px uppercase eyebrows.

## Layout
Three columns on wide screens (agent list, chat, side panel), collapsing to one at phone width. Gaps follow the spacing scale; a 16 px side gutter at phone width, with no horizontal page scroll.

## Elevation & Depth
No drop shadows. Depth comes from the surface steps, hairline borders and a light backdrop blur on panels. Modals sit over a dimmed page.

## Shapes
Pills (`{rounded.full}`) for buttons and chips, `{rounded.md}` for inputs and rows, `{rounded.lg}` for panels and cards.

## Motion & Micro-interaction
Short and soft: `rise` (0.5 s) for new content, `pulse-soft` for live things, a skeleton shimmer while loading, and avatars that tilt a little under the cursor.

## Voice & Content Strategy
Plain, short, present tense. Say what happened and what to do next. Use the glossary's terms (GLOSSARY.md).

## Components
- `button`, `button-primary`, `button-ghost`: pill buttons, 13 px. Disabled is 40 % opacity.
- `input`: a field on `{colors.field}`, with a primary-tinted border and ring on focus.
- `panel`: a card on `{colors.surface}` with a hairline border.
- `chip`: a small mono pill for tags, ids and counts.
- `eyebrow`: an uppercase mono label above a section.
- `skeleton`: a shimmering bar from `{colors.raised}` to `{colors.raised-hover}`, drawn where the real value will appear.
- `run-indicator`: the chat's live line while work runs: a spinning `{colors.primary}` star, a ticking timer and what is happening ("✻ 1m 55s · Writing…"); "✻ Done in 2m 23s" after.
- Message actions (`msg-act`): 28 px ghost pills with a 44 px hit area on touch.

## Do's and Don'ts
- **Never a frozen screen.** Wherever the user waits (an agent thinking, a round being prepared, a scan, a request), the screen shows that work is going on: a `run-indicator` when an agent works, `skeleton` bars where content will appear, and a line saying what is happening. A static icon or text alone isn't enough, and a wait that stopped says so instead of spinning forever.
- Do pair every status colour with an icon or a word.
- Do keep one primary action per view.
- Don't add new colours outside these tokens. Ask in a UI grill first.
- Do show a screen's layout with `skeleton` bars while it loads, each part filling in as its answer arrives, with one status line for long work instead of a spinner per row.
- Do keep one short hint per field at most; longer explanations go behind the (?) help.
- Don't use shadows or gradients for depth.
- Don't copy a value by hand into Swift without matching it here.
