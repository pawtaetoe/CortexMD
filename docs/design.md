# CortexMD design brief: Sheet on a desk

## Idea
One sheet of paper on a pale green desk. The page is the sheet; everything that leads to it (sidebar, tabs, a phone's bottom bar) lies on the desk. **What is open is paper: white, and lifted by a soft shadow.** Two kinds of hand write on it: **ink is people; Blueprint blue with dashes is agents, and is used for nothing else.** Three words: calm, soft, attributed. This brief sets the look of the Flutter app in `app/`; rules of craft (target sizes, reduced motion, text scaling) apply on top of it.

## Type
- People and the interface: **Figtree** (400, 400 italic, 500, 600, 700). Agents and code: **Atkinson Hyperlegible Mono** (400, 700). Both bundled, SIL OFL 1.1, with Inter as the fallback for Cyrillic and Greek. Interface 14, small 12, body 16 at line height 1.7, title 36 at 700; all sizes follow the text-size setting.
- **Mono alone means nothing. A tinted box means code. Blueprint with dashes means an agent. Where both apply, both show.** Code is always boxed; an agent's words never are. This holds on a page whose own font is Mono.
- The agent's own voice (comments, notes, captions, its half of the hands line) and the text it proposes are Mono. Agent text that has landed in the page is in the page's own type and Ink, marked by the rail and a caption.

## Colour
Tokens, light / dark, named in `app/lib/src/ui/kit/tokens.dart`:
- Surfaces: Paper `#FFFFFF` / `#1A1F1C`; Desk `#E8EEEA` / `#0F1311`; Raised `#FFFFFF` / `#232926` (menus, dialogs, cards); Lifted `#FFFFFF` / `#323A35` (the open row, the chosen part of a strip); Chip `#E8EEEA` / `#2A312D` (tags, strips, quiet buttons); Hover `#F0F4F1` / `#2A312D`; Selected `#DFE7E2` / `#323A35`; Code fill `#F2F6F3` / `#202622` (code, board columns).
- Lines: Rule `#E1E8E3` / `#323A35` (dividers only); Field line `#6E7B73` / `#7B8780` (fields and checkboxes, which keep an outline).
- People: Ink `#18211C` / `#E8EEEA`; Muted `#4C5851` / `#AFBAB3`; Faint `#5B6760` / `#98A49D`.
- Agents: Blueprint `#0A6577` / `#72CDDF`; Blueprint wash `#E3F2F5` / `#103037`.
- Status, always with an icon or words: Danger `#B3261E` / `#FF9086`; Warn `#8A5200` / `#F0B95A`; OK `#1C7046` / `#74D3A0`.
- Calendar colours are the calendars' own, clear of Blueprint and of each other, and at least 3 : 1 on the desk.
- Text is at least 4.5 : 1 and field lines 3 : 1 on every surface they sit on; `app/test/palette_contrast_test.dart` checks it. Colour and fills never carry meaning alone.

## Shape and depth
- Radius 5 for marks and checkboxes; 8 for controls and rows; 10 for cards and strips; 12 for the sheet, menus, dialogs and board columns; 18 for a phone's sheet.
- Depth is a shadow, in three steps: lift (the sheet, the open row, cards), raised (menus, a card being dragged), overlay (dialogs, search). No outlines on buttons, tags, cards or strips.
- The sheet has rounded top corners and runs off the foot of the window; 8 of desk shows at its right, and at its left while the sidebar is shut. On a phone it is rounded at the bottom, over the bar.
- Focus is a 2 px Ink ring with a 2 px gap, never blue, never dashed. Where focus stays in a search field, the row Enter will take has a thin Ink bar as well as its fill.
- Links are Ink with a solid underline. A page's own sub-page, alone on a line or listed after the text, is a row with its icon and no underline.
- The calendar's month has lines between weeks only. Days outside the month are Faint, today is an Ink disc.

## Getting around
- Computer: sidebar with the notes folder and New page, then Search, Calendar and Tasks, the page trees, and the Bin and Settings at the foot. Search opens the search panel, the one place to search. Each row is one pill, its fold arrow at the end. Tabs are words on the desk; the open one is Ink and semi-bold.
- Phone: bottom bar of Pages, Search, **New** (an Ink pill), Calendar, Tasks; the open one's icon is on a Lifted pill, its name Ink and semi-bold. New offers a page, a quick capture and the templates. The Bin and Settings are at the top of Pages. Nothing floats over the page. A long press opens a row's menu.
- Settings: short pages in three groups, You, This app and Connections, with a fixed list of them beside the open one. Rows have a Rule between them, the name at the left and its control, or its value and an arrow, at the right. Rare settings are a page one click deeper. On a phone and in a narrow window the list comes first, then the page.

## Widths
- Views fill the window: Settings, the Bin, New tab, Changes, lists and the agenda run from margin to margin, and the margin is a share of the space. No view stops at a fixed width or leaves one side empty. Only a page's text has a width of its own, the one chosen in Settings, Look.
- The sidebar takes a share of a large window, so long titles get more room.

## Icons
- Tabler Icons, outline set (MIT), stroke 2, in the colour of their text; 18 on rows and bars, 16 in tabs. Every icon is named in `app/lib/src/ui/kit/app_icons.dart`, and no other file refers to an icon set.

## Signature
- **The agent's hand:** Mono type, a dashed rail beside the block, a dotted underline under changed words, and a dashed square mark. A person is a solid Ink disc with an initial. Each mark carries a label ("You", a name, "Your agent"), read out by screen readers; on a page others reach it is "An agent".
- **The hands line** under the page title: who last wrote, and when, one entry per hand ("You, yesterday 18:40", "Your agent, today 09:12").
- A suggestion: old words struck in Muted, new words in Mono Blueprint with the dotted underline, the agent's note below, then an Ink "Accept change" and a quiet "Dismiss". Acting is always a person, so buttons are never blue.
- A comment range: an agent's is Blueprint wash with a dotted underline; a person's is Selected fill with a solid underline. Comments sit beside the page where there is room, and over it under about 800 px.
- **After accept or edit, the text is the person's:** it turns Ink and loses rail and underline. The rail means an agent wrote this and no person has changed or accepted it since.

## States
- No agent connected: no blue or dashes anywhere. Empty: one Muted sentence and one action, no picture. Loading: Hover-fill blocks that do not move.
- Search matches are semi-bold on Selected fill. A switch that is on is Ink-filled. Disabled controls are Faint with no fill.
- Dialogs: one filled button (Ink, or Danger when it destroys something), the rest quiet. Errors: an icon and a sentence under the field, and a 2 px Danger outline.
- Conflict and offline: a Warn icon with words, never Blueprint. Differences are struck and underlined, not red and green; code diffs may use OK and Danger with plus and minus signs.

## Motion and voice
- Menus, the sidebar and the paper under a strip's choice move on springs, which turn round where they are when interrupted. A change of page is a 150 ms crossfade. Accepted words fade from Blueprint to Ink in 200 ms. Heights are never animated. With reduced motion, everything is instant.
- Plain, short, sentence case. A person is "You" or their name; an agent is "Your agent" or "An agent". Buttons say what happens. Never "AI", "bot", "assistant" or a sparkle.

## Never
- Blueprint, or a dashed or dotted line, for anything that is not an agent. Mono Blueprint on text a person wrote or accepted. A box around an agent's words.
- Colour as the only cue; gradients, glows, robots or sparkles; a bar floating over the page; sizes that break at 200% text or on a 320 px wide screen.
