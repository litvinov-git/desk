// A new draft = a copy of this file + one <script> line in ../index.html. Rules (they keep the port to egui mechanical):
//  - Only what egui draws: rectangles, 1px strokes, text. No shadows, blur, gradients (a .cover is a stand-in picture).
//  - Colours and sizes come from kit.css variables (the theme tokens) and egui's own numbers (body 13, item spacing 8x3).
//  - Put data-el="name" on every part that matters: "Copy layout spec" measures them, and that is what you port.
//  - The window is 900x420 like the gallery's specimens, so `just deskkit::compare "<specimen name>"` can diff the real thing.
draft({
  id: 'my-element',          // = the gallery specimen's name with dashes, when there is one
  title: 'My element',
  html: `<div class="label">hello</div>`,
});
