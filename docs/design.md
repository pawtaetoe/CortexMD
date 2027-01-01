# CortexMD design brief: Two hands

## Idea
A notebook that two kinds of hand write in. **Ink is people. Blueprint blue with dashes is agents. Blue and dashes are used for nothing else.** Three words: plain, exact, attributed. This brief sets the look of the Flutter app in `app/`; rules of craft (target sizes, reduced motion, text scaling) apply on top of it.

## Type
- People and the interface: **Atkinson Hyperlegible Next**, bundled as static files (400, 400 italic, 600, 700). Agents and code: **Atkinson Hyperlegible Mono** (400, 700), at the size of the text around it. Both SIL OFL 1.1. Interface 14, small 12, body 16 at line height 1.65, title 34 at 700; all sizes follow the text-size setting. Button labels are semi-bold.
- **Mono alone means nothing. A grey box means code. Blueprint with dashes means an agent. Where both apply, both show:** code an agent writes or proposes keeps its box and is set in Blueprint with the agent's dashes. Code is always boxed (Code fill and a 1 px Rule outline, as a block or an inline chip); an agent's words are never boxed. This holds on a page whose own font is set to Mono.
- The agent's own voice (comments, notes, captions, its half of the hands line) and the text it proposes are Mono. Agent text that has landed in the page is set in the page's own type and Ink, and marked by the rail and a caption, so long pages are never read in Mono.

## Colour
Tokens, light / dark:
- Surfaces: Paper `#FFFFFF` / `#17191B` (page); Raised `#FFFFFF` / `#1F2225` (menus, dialogs, sheets); Graphite `#F3F4F4` / `#101213` (sidebar); Code fill `#F3F4F4` / `#1F2225`; Hover `#E9EBEC` / `#202326`; Selected `#E0E3E5` / `#2B2F33` (current row, text selection, a person's comment range). Lines: Rule `#DFE2E4` / `#2D3134` (dividers, box edges); Outline `#767D84` / `#737B82` (fields, checkboxes, tags, outlined buttons).
- People: Ink `#15181A` / `#ECEEF0` (text, filled buttons, focus, links, current-item bars); On ink `#FFFFFF` / `#17191B`; Pencil `#4E555B` / `#B6BCC1` (secondary text, struck text); Faint `#5C646A` / `#939BA2` (hints, timestamps).
- Agents: Blueprint `#0A6577` / `#72CDDF` (agent text, rail, underline, mark); Blueprint wash `#E3F2F5` / `#103037` (the range an agent comments on).
- Status, always with an icon and words: Danger `#B3261E` / `#FF9086`; Warn `#8A5200` / `#F0B95A`; OK `#1C7046` / `#74D3A0`. Status chips have no fill.
- Calendar colours are the calendars' own, clear of Blueprint and of each other. Two are redrawn under their stored names: `teal` is a deep emerald `#007A41` / `#0E9F6E`, `blue` is cobalt `#1D4ED8` / `#3B82F6`.
- Checked contrast (WCAG, by script, on every surface the colour can sit on; first figure on Paper, second the lowest). Light: Ink 17.8, 13.8. Pencil 7.6, 5.9. Faint 6.0, 4.7. Blueprint 6.7, 5.2 (5.8 on wash, 6.1 on Code fill). Danger 6.5, 5.1. Warn 6.4, 4.9. OK 6.1, 4.7. On ink on Ink 17.8, on Danger 6.5. Outline 4.2, 3.2. Dark: Ink 15.2, 11.6. Pencil 9.2, 7.0. Faint 6.3, 4.8. Blueprint 9.7, 7.4 (7.7 on wash, 8.8 on Code fill). Danger 8.1, 6.2. Warn 9.9, 7.6. OK 9.7, 7.4. On ink on Ink 15.2, on Danger 8.1. Outline 4.1, 3.1.
- Blueprint and Pencil are almost the same lightness (1.1 : 1 against each other), and Code fill and the washes are faint (1.1 to 1.3 : 1 on Paper). So colour and fills never carry meaning alone: the dashes, the box outline and a label do.

## Shape and depth
- Radius 3 for marks, tags, checkboxes and inline code; 6 for controls, rows, menus and code blocks; 12 for dialogs, sheets and panels. Checkboxes are square. Tags are a thin Outline with no fill.
- Depth is drawn with Rule lines. Only floating things (menus, dialogs, sheets, the capture button) have a shadow, and they keep a Rule edge too. Focus is a 2 px Ink ring with a 2 px gap on every control, never blue, never dashed.
- The current item is shown by shape, not hue: an Ink bar and semi-bold text on a tab or bottom-bar item, Selected fill and semi-bold on a sidebar row. Links are Ink with a solid underline. A page's own sub-page, linked alone on a line or listed after the text, is a row instead: its icon and medium-weight title at body size, no underline.
- Every line that is not an agent's is solid: drop targets, placeholders and empty states too. Spelling marks are a wavy Danger line.

## Icons
- Tabler Icons, outline set (MIT), as shipped: stroke 2 on a 24 grid with round ends. Icons take the colour of their text; Blueprint only when the icon stands for an agent. Every icon is named in one map, `app/lib/src/ui/kit/app_icons.dart`, and no other file refers to an icon set.

## Signature
- **The agent's hand** (device one): Mono type, a dashed rail beside the block, a dotted underline under changed words, and a dashed square mark. A person is a solid Ink disc with an initial. Each mark carries a label ("You", a name, "Your agent"), read out by screen readers. On a page others reach (in a space, or shared either way) the comments do not say whose agent wrote, so there it is "An agent".
- **The hands line** (device two, and there is no third on any screen) under the page title: who last wrote, and when, one entry per hand ("You, yesterday 18:40", "Your agent, today 09:12").
- A suggestion: old words struck in Pencil, new words in Mono Blueprint with the dotted underline, the agent's note below, then an Ink "Accept change" and an outlined "Dismiss". Acting is always a person, so buttons are never blue.
- A comment range: an agent's is Blueprint wash with a dotted underline; a person's is Selected fill with a solid underline. The hand also shows small: a count beside the dashed mark on a sidebar row with open agent notes, and the mark on History entries an agent wrote.
- Open comments do not cover the page where there is room: it moves over beside them, then narrows, and the lines on screen stay in place. Where too little would be left (under about 800 px of page) they lie over it, as on a phone.
- **After accept or edit, the text is the person's.** Accepted words turn Ink in the page's type and lose rail and underline. A block a person changes loses its rail. Dismissed words go back as they were. The rail therefore means: an agent wrote this, and no person has changed or accepted it since. The earlier version stays in History.

## States
- No agent connected: no blue or dashes anywhere, and the hands line shows the person only; the app is then plain on purpose. Empty: one Pencil sentence and one Ink action, no picture, no dashed box. Loading: Hover-fill blocks that do not move.
- Search: matches are semi-bold on Selected fill. Settings: plain rows under small Pencil headings; a switch that is on is Ink-filled. Disabled controls are Faint with no fill.
- Dialogs and sheets: Raised, one filled button (Ink, or Danger when it destroys something), the rest outlined. Menus: Raised, Hover fill under the pointer, a tick on the current choice.
- Notices are plain boxes with a Rule edge and no fill, with a Warn icon, or a muted info icon for news that is no warning. Where more lie below the edge, a touch screen says how many ("1 more notice") and a computer shows its scrollbar.
- Conflict and offline: a Warn icon with words, never Blueprint. Compared versions are labelled with the disc or the mark, and differences are struck and underlined, not red and green. Errors: a Danger icon and a sentence under the field, and a 2 px Danger field outline.

## Motion and voice
- Menus and sheets fade or slide in 120 to 160 ms. One expressive moment: accepted words fade from Blueprint to Ink in 200 ms. With reduced motion, everything is instant.
- Plain, short, sentence case. A person is "You" or their name; an agent is "Your agent", or "An agent" where it may be someone else's. Buttons say what happens. Never "AI", "bot", "assistant" or a sparkle.

## Never
- Blueprint, or a dashed or dotted line, for anything that is not an agent: not links, focus, selection, buttons, tabs, notices, tags or calendar colours. Mono Blueprint on text a person wrote or accepted. A box around an agent's words.
- Colour as the only cue; red and green for changes in prose; gradients, glows, robots or sparkles; a third signature device; sizes that break at 200% text or on a 320 px wide screen.

## Open
1. Icon ends. The chosen sketch showed square-ended 1.8 px strokes; Tabler ships round ends at 2. Recommended: Tabler as shipped (about 1.7 px at 20 px size); square ends would mean redrawing every icon.
2. Other scripts. Atkinson covers Latin and Latin Extended only. Recommended: keep the bundled Inter as the fallback for Cyrillic and Greek.
3. Colours near Blueprint: the `teal` and `blue` calendar colours and the blue tag tone. Settled: the stored names stay, both are redrawn (see Colour), and the blue tag tone is gone.
4. Where a suggestion shows. Recommended: in the page, as sketched, with the side panel kept for comment threads; the panel alone if the in-page strip proves costly.
5. The agent's name, and marking agent text "checked" without editing it. Recommended: "Your agent" and "An agent" until writes record which agent made them; a "Looks right" action comes with per-block authorship.
6. Code. A page set to Mono tells code apart only by its faint box, and the GitHub views show code diffs. Recommended: accept the first; keep added and removed as OK and Danger with plus and minus signs, since the no-red-green rule is for prose.
7. The public-link web view and the `.md` ending in the path. Recommended: the web view takes these tokens and fonts later, without agent marks; hide `.md`.
8. Not yet seen in the real app: the sketches used stand-in fonts and hand-drawn icons. Confirm type sizes and icon weight on the first screenshots.
