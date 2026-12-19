# Bundled fonts

`roboto-Regular.ttf`, `roboto-Medium.ttf`, `roboto-SemiBold.ttf` and
`roboto-Bold.ttf` are builds of **Roboto** (Copyright 2011 The Roboto
Project Authors, https://github.com/googlefonts/roboto-classic),
licensed under the SIL Open Font License 1.1 (full text:
`ROBOTO-LICENSE.txt` in this folder; the license URL is also in
each file's name table). The SemiBold face is instanced at weight
600 from the Roboto variable font in the Google Fonts repository
(`https://github.com/google/fonts/raw/main/ofl/roboto/Roboto%5Bwdth%2Cwght%5D.ttf`,
version 3.015; 2026) and subsetted with fontTools to the same
codepoints as the sibling faces. Latin subsets as served by
Google Fonts. Roboto is the app's UI typeface, the family
WhatsApp uses on Android.

`bold.ttf` and `oblique.ttf` are builds of
**Liberation Sans Bold** and **Liberation Sans Italic**
(© 2007–2012 Red Hat, Inc.), licensed under the SIL Open Font License
1.1. Subsetted to Latin + common punctuation with fontTools for the
markdown renderer; the full OFL text ships with the Liberation fonts
package.

`inter-Regular.ttf`, `inter-Medium.ttf`, `inter-SemiBold.ttf` and
`inter-Bold.ttf` are subset builds of **Inter 4.1** (© 2016 The Inter
Project Authors, https://github.com/rsms/inter), licensed under the
SIL Open Font License 1.1 (full text: `INTER-LICENSE.txt` in this
folder). Subsetted to Latin + common punctuation with fontTools.
Inter is the fallback face behind Roboto in every family: it
carries symbols the Roboto Latin subset does not.

`noto-arabic-Regular.ttf` and `noto-arabic-Bold.ttf` are subset
builds of **Noto Sans Arabic** (© The Noto Sans Arabic Project
Authors, https://github.com/notofonts.github.io), and
`noto-hebrew-Regular.ttf` and `noto-hebrew-Bold.ttf` are subset
builds of **Noto Sans Hebrew** (© The Noto Sans Hebrew Project
Authors), both licensed under the SIL Open Font License 1.1 (full
texts: `NOTO-ARABIC-LICENSE.txt` and `NOTO-HEBREW-LICENSE.txt` in
this folder). Instanced from the variable fonts at weight 400 and
700 and subsetted with fontTools to the Arabic and Hebrew blocks
(including the presentation forms the display shaper produces).
They are fallback faces only: Latin text keeps Inter, and these
cover the scripts Inter and egui's built-ins do not have.

`noto-color-emoji-reactions.ttf` is a subset build of **Noto
Color Emoji** 2.051 (Copyright 2022 Google Inc.,
https://github.com/googlefonts/noto-emoji), licensed under the
SIL Open Font License 1.1 (full text:
`NOTO-COLOR-EMOJI-LICENSE.txt` in this folder). Subsetted with
fontTools to the six quick-reaction codepoints (U+2764,
U+1F44D, U+1F602, U+1F62E, U+1F622, U+1F64F) plus anchor glyphs
U+0023 (remapped onto `m` in the subset cmap, so the Linux
text backend keeps the face instead of dropping it),
U+002A and U+0030. It is a last
resort for a device with no color emoji font installed: the
device's own emoji font always registers ahead of it.
