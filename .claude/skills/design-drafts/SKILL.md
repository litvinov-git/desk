---
name: design-drafts
description: How to draft looks for the user to choose between in the desk project, as browser preview pages switched by keyboard. Use whenever asked to draft, mock up, redesign, restyle or propose designs, looks, layouts or variants of any screen or app here (hub, player, lock, prompt, panels), or to show design drafts in the browser. Porting a chosen look to egui is the deskkit skill's.
---

# Design drafts

The user picks a look by flipping between options on one page. Pages live in `deskkit/mockup/free/`, plain HTML with
fake data, no build, no server. `switcher.js` there gives the panel and the keys; do not write them per page.

## Which page
**Variants of one design** (the default): one page, one look, a few groups that each change one practical thing.

    <script src="switcher.js"></script>
    <script>switcher({ groups: [
      { key: 'g', name: 'Ground', options: [['', 'Black'], ['charcoal', 'Charcoal'], ['warm', 'Warm dark']] },
    ] });</script>

The user presses the group's letter, then a number: `g2`. The option's first field is a class put on `<body>`; style
it with CSS variables. `free/ground.html` is the model.

**Completely different designs**: each is a page of its own, and a chooser page shows them. A number alone picks one,
with no letter first.

    <body><script src="switcher.js"></script>
    <script>switcher({ designs: [['look-ridges.html', 'Ridges'], ['look-clay.html', 'Clay']] });</script>

The designs are shown without pointer input (so keys stay with the chooser): draw hover and selection states into them.

## Rules
- Group names say exactly what changes, in one word: "Boldness" for size and weight of type, not "Hierarchy". The key
  is a letter of the name, the first where free; `h` is taken (hides the panel).
- Start from the look as built: render it (`just deskkit::shot "hub" /abs/out.png 1.0 1920x1080`, read the PNG) and copy
  its sizes and `theme::oled` colours. Option 1 of every group is "as built".
- Variants differ in practical things (ground, boldness, spacing, width), not a theme or concept each: the user found
  five themed looks "too stylized". Different concepts only when asked for completely different designs.
- What egui can draw (rectangles, 1px strokes, text, simple polygons), unless the user frees you from that. No boxes
  around pages or lists (deskkit skill, "Look").
- The user likes an option or a design: it can be ported (deskkit skill, "New or changed look"). Asked to put designs
  aside or save them: `git mv` to `free/saved/` and fix their `../fonts/` paths. Do not delete drafts.

## Before showing
Screenshot with headless Chromium and read it, in the first option and in the most crowded combination (nothing
wrapped, clipped or pushed off the screen):

    chromium --headless --hide-scrollbars --window-size=1920,1080 --allow-file-access-from-files \
      --virtual-time-budget=3000 --screenshot=/abs/out.png "file:///abs/page.html#2-1-3"

After `#` is the option number of each group (or the design's number), joined by `-`. Then `xdg-open` the page and say
in a few lines what each switch changes and how close the page is to the real thing.
