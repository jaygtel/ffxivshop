# Licences and notices

© 2026 Jason Telford. This repository holds material under different terms,
and the [BSD 3-Clause License](../LICENSE) covers only the software:

| Material | Terms |
| --- | --- |
| Rust application code | [BSD 3-Clause License](#software-bsd-3-clause-license) |
| JavaScript and development tools | [BSD 3-Clause License](#software-bsd-3-clause-license) |
| CSS implementation | [BSD 3-Clause License](#software-bsd-3-clause-license) |
| Original logos and artwork | [All rights reserved](#logos-artwork-and-branding-all-rights-reserved) |
| Original branding and visual identity | [All rights reserved](#logos-artwork-and-branding-all-rights-reserved) |
| Third-party fonts | [Their own SIL Open Font License 1.1](#fonts-sil-open-font-license) |
| Third-party marks | [Their owners' trademarks](#discords-xs-and-youtubes-marks-their-owners-trademarks) |
| Third-party game data and assets | [Their respective terms](#final-fantasy-xiv-game-data-and-assets-their-respective-terms) |

## Software: BSD 3-Clause License

Everything in this repository is under the BSD 3-Clause License in
[`LICENSE`](../LICENSE), apart from what the sections below list. That includes:

- the Rust application code: [`src/`](../src), the code the site and its
  services share in [`core/`](../core), and the Cargo files;
- the JavaScript and development tools:
  [`assets/js/intro.js`](../assets/js/intro.js), shop-tools in [`tools/`](../tools),
  the orders service in [`orders/`](../orders), the tales service in
  [`tales/`](../tales),
  the [`Dockerfile`](../Dockerfile), [`compose.yaml`](../compose.yaml),
  [`deploy/`](../deploy), the build check in [`.github/`](../.github), the git hook
  in [`.githooks/`](../.githooks), and the dev container and editor settings in
  [`.devcontainer/`](../.devcontainer) and [`.zed/`](../.zed);
- the CSS implementation, written in Sass: [`assets/scss/`](../assets/scss).

## Logos, artwork and branding: all rights reserved

© 2026 Jason Telford. All rights reserved. The BSD 3-Clause License does not
cover any of these, and they may not be copied, changed or reused without
Jason Telford's written permission:

- the crystal emblem and favicon: [`assets/img/logo.svg`](../assets/img/logo.svg),
  [`assets/img/favicon.svg`](../assets/img/favicon.svg),
  [`assets/img/favicon.ico`](../assets/img/favicon.ico) and
  [`assets/img/apple-touch-icon.png`](../assets/img/apple-touch-icon.png);
- the hero picture, [`assets/img/hero.svg`](../assets/img/hero.svg), and the link
  preview image, [`assets/img/og-card.png`](../assets/img/og-card.png), which is
  also the README's banner;
- the Tales card, [`assets/img/tales-card.png`](../assets/img/tales-card.png),
  the link preview image for Tales From Eorzea;
- the emblem, corner pieces and divider drawn inline in
  [`src/components/hero.rs`](../src/components/hero.rs) (`EMBLEM`, `CORNERS` and
  `DIVIDER`), and the window corner pieces drawn in
  [`assets/scss/components/_window.scss`](../assets/scss/components/_window.scss)
  (`.window::before`);
- the emails' pictures in [`assets/img/email/`](../assets/img/email), used in
  the order receipt and the contact page's messages: the emblem, the divider,
  the diamond and the frame's corner pieces, drawn from the pieces above;
- Sigrid's picture on the homepage,
  [`assets/img/sigrid.webp`](../assets/img/sigrid.webp), as Aether & Allure's
  picture of her. It is made from a screenshot of the game, which is Square
  Enix's: see
  [below](#final-fantasy-xiv-game-data-and-assets-their-respective-terms);
- the screenshots of the site in [`docs/images/`](images), which show its
  design, such as the footer in [`docs/images/footer/`](images/footer). The
  picture of the newest tale in them is a screenshot of the game, which is
  Square Enix's: see
  [below](#final-fantasy-xiv-game-data-and-assets-their-respective-terms);
- the Aether & Allure name, and the brand and visual identity made from it and
  the pieces above.

The code that draws or loads them stays under the BSD licence. If you reuse
it, put your own name, logo and artwork in their place, and don't present your
site as Aether & Allure.

The lettering in `hero.svg`, `og-card.png`, `tales-card.png` and the intro is
drawn from Cinzel and Cormorant Garamond. The fonts' licence covers the fonts,
not the artwork drawn with them.

## The tales: all rights reserved

© Jason Telford. All rights reserved. The tales on Tales From Eorzea, and
Sigrid Halvorsen's profile shown with them, are written and kept in Ghost, not
in this repository. The BSD 3-Clause License does not cover them, and they may
not be copied, changed or reused without Jason Telford's written permission.
Screenshots of the game in them are Square Enix's: see
[below](#final-fantasy-xiv-game-data-and-assets-their-respective-terms).

The same goes for Sigrid's introduction on the homepage, which is written in
her voice as the tales are. Its words are in this repository, in
[`src/pages/home.rs`](../src/pages/home.rs) (`MEET_SIGRID`). If you reuse that
file, write your own in their place.

The tales service in [`tales/`](../tales) only reads the published tales from
Ghost and passes them on. Its code stays under the BSD licence.

## The livestreams: all rights reserved

© Jason Telford. All rights reserved. The livestreams, videos and Shorts on
the Live page, Tales From Eorzea: Live, with their titles and pictures, are
kept on the shop's YouTube channel, not in this repository. The BSD 3-Clause
License does not cover them, and they may not be copied, changed or reused
without Jason Telford's written permission. The game shown in them is Square
Enix's: see
[below](#final-fantasy-xiv-game-data-and-assets-their-respective-terms).

The tales service only reads what the channel shows publicly, through
YouTube's Data API, and passes it on. The Live page plays each video in
YouTube's own player, which a visitor's browser loads from YouTube when they
press play, and shows each video's picture from YouTube's servers. The player
and YouTube's services are YouTube's, under
[YouTube's own terms](https://www.youtube.com/t/terms). YouTube is a trademark
of Google LLC. The site names YouTube only to say where its videos are kept
and to link to them, shows none of YouTube's marks, and is not affiliated with
or endorsed by YouTube or Google.

The code that reads the channel
([`tales/src/youtube.rs`](../tales/src/youtube.rs)) and shows the page
([`src/pages/live.rs`](../src/pages/live.rs)) stays under the BSD licence. So
does the sample content the service sends until a channel is set, which is
made up.

## Fonts: SIL Open Font License

The fonts in [`assets/fonts/`](../assets/fonts) are not under the BSD licence.
Each keeps its own SIL Open Font License 1.1, in the file beside it:

| Font | Files | Copyright | Licence |
| --- | --- | --- | --- |
| Cinzel | `cinzel.woff2` | Copyright 2020 The Cinzel Project Authors (https://github.com/NDISCOVER/Cinzel) | [`OFL-Cinzel.txt`](../assets/fonts/OFL-Cinzel.txt) |
| Cormorant Garamond | `cormorant-garamond-italic.woff2` | Copyright 2015 the Cormorant Project Authors (github.com/CatharsisFonts/Cormorant) | [`OFL-Cormorant-Garamond.txt`](../assets/fonts/OFL-Cormorant-Garamond.txt) |
| Alegreya Sans | `alegreya-sans-latin-*.woff2` | Copyright 2013 The Alegreya Sans Project Authors (https://github.com/huertatipografica/Alegreya-Sans) | [`OFL-Alegreya-Sans.txt`](../assets/fonts/OFL-Alegreya-Sans.txt) |

## Discord's, X's and YouTube's marks: their owners' trademarks

The footer links to the shop's profiles on Discord and X with each site's
mark, and the homepage links to Sigrid's X profile and the YouTube channel
with theirs. The marks are drawn inline in
[`src/components/glyphs.rs`](../src/components/glyphs.rs) (`DiscordIcon`,
`XIcon` and `YouTubeIcon`). The drawings come from
[Simple Icons](https://simpleicons.org), which releases them to the public
domain under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).
The marks themselves are trademarks of their owners: Discord's of
Discord Inc., X's of X Corp., and YouTube's of Google LLC. Neither the BSD
licence nor Jason Telford's copyright covers them. The site shows them only
to link to the shop's own profiles and channel, and the shop is not
affiliated with or endorsed by any of these companies.
The footer screenshots in [`docs/images/footer/`](images/footer) show both
marks too, and the same terms apply to them there.

The other icons, a profile card for the link to the Lodestone, an envelope
for the email and the arrow on the footer's Subscribe button, are drawn for
the shop in the same file. Like
the shop's other small icons, they are under the BSD licence.

## FINAL FANTASY XIV game data and assets: their respective terms

FINAL FANTASY XIV © SQUARE ENIX CO., LTD. All Rights Reserved. FINAL FANTASY
is a registered trademark of Square Enix Holdings Co., Ltd. This is an
unofficial fan site and isn't affiliated with or endorsed by Square Enix.

The game's material belongs to Square Enix. Neither the BSD licence nor Jason
Telford's copyright covers:

- the item names, and the in-game IDs, Eorzea Database IDs, icon numbers,
  item levels, jobs, stack sizes and recipe yields that shop-tools writes
  into the shop folder's item files (`shop-data/stock/`, which isn't kept in
  this repository);
- the names of the crafting and gathering jobs, and other game terms;
- the item icons, which visitors' browsers load from
  [XIVAPI](https://v2.xivapi.com) and which aren't kept in this repository;
- screenshots of the game in the tales, which the tales service passes on from
  Ghost and which aren't kept in this repository either;
- the game as it's shown in the livestreams, videos and Shorts on the Live
  page, which are kept on YouTube;
- the screenshot of the game shown as the newest tale's picture in the footer
  screenshots in [`docs/images/footer/`](images/footer);
- the [Eorzea Database](https://eu.finalfantasyxiv.com/lodestone/playguide/db/)
  that item names link to, and its tooltips, which load from Square Enix's
  own servers.

The site uses this material under Square Enix's FINAL FANTASY XIV Materials
Usage Policy, which Square Enix publishes for each region where accounts are
registered, such as
[Europe](https://support.eu.square-enix.com/rule.php?id=5383&la=2&tag=authc)
and
[North America](https://support.na.square-enix.com/rule.php?id=5382&la=1&tag=authc).

shop-tools downloads its item data while it runs and keeps it in Cargo's
target folder, not in this repository. The data comes from:

- [FFXIV Teamcraft](https://github.com/ffxiv-teamcraft/ffxiv-teamcraft)'s
  game-data files. The project is under the MIT License; the game data in it
  is Square Enix's.
- [Asvel's Eorzea Database ID list](https://github.com/Asvel/ffxiv-lodestone-item-id),
  released to the public domain apart from the FINAL FANTASY XIV content in
  it, which is Square Enix's.

shop-tools' `prices` command also reads current market board prices from
[Universalis](https://universalis.app) each time it runs, and keeps none of
them. Players upload those prices from the game. Universalis's own software is
under the MIT License, and it states no terms for its price data. The gil
prices the command writes, into the shop folder's item files, are worked out
from them and from the recipes in FFXIV Teamcraft's game data.

The sample shop in [`core/tests/sample-shop/`](../core/tests/sample-shop),
which the tests read, is made up: its items aren't in the game, and its
prices are invented. It is under the BSD licence, like the code it tests.

## Other software

The Rust crates listed in [`Cargo.lock`](../Cargo.lock), and the tools that build
and serve the site (such as Trunk, wasm-bindgen, Binaryen, Dart Sass and nginx,
set in the `Dockerfile`), keep their own licences. So do Ghost, where the tales
are written, and the MySQL database it keeps them in, both set in
[`deploy/ghost/compose.yaml`](../deploy/ghost/compose.yaml).
