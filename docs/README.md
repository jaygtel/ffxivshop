<!--
An exception to the rule for docs/: this file's banner and its links to
files in the repository are whole addresses, not relative paths.

GitHub shows this README in two places: on the repository's own page, and on
the page of each image in its container registry. Relative paths only work
in the first. On a package's page they point at files that are not there, so
the banner did not show and the links led nowhere.

The exception covers this one file's banner and its links to files in the
repository, as every one of them shows on a package's page. Every other file
in docs/ reaches other files with relative paths. When a file named here
moves, change its whole address to match.
-->

![Aether & Allure, Master Artisan: wares made to order, tales told and adventures streamed, in FINAL FANTASY XIV.](https://raw.githubusercontent.com/jaygtel/ffxivshop/main/assets/img/og-card.png)

# Aether & Allure

The website for **Aether & Allure**, Sigrid Halvorsen's crafting shop in
FINAL FANTASY XIV, at [aetherandallure.com](https://aetherandallure.com), and
for **Tales From Eorzea**, her journal of her journey through Evercold, with
its livestreams on the Live page.
It's written in Rust and compiled to WebAssembly with [Leptos](https://leptos.dev),
built with [Trunk](https://trunkrs.dev), and runs in Docker containers on your
own server. The tales are written in [Ghost](https://ghost.org), which runs
beside it, and the livestreams are read from YouTube. The code is kept on
GitHub.

© 2026 Jason Telford. The code is released under the
[BSD 3-Clause License](https://github.com/jaygtel/ffxivshop/blob/main/LICENSE); the logos, artwork and branding are not (see
[License and credits](#license-and-credits)).

## Documentation

How to edit the shop, write tales, work on the site and run it on your server
is in the [wiki][wiki].

### The shop

- [Editing the shop][]: the shop folder, `shop-data/`: what `shop.toml` and `stock.toml` control, and copying them to the server ([the sample shop](https://github.com/jaygtel/ffxivshop/tree/main/core/tests/sample-shop) shows the layout)
- [Adding items][]: looking items up, building their files and setting prices from the market board, with shop-tools
- [Settings and secrets][]: `.env`, your Discord name, email and profile links, and secrets
- [Item links and icons][]: Eorzea Database links, tooltips and icons
- [Visitor orders][]: how a visitor's order is kept in their browser

### Tales From Eorzea

- [Tales][]: writing, previewing and publishing a tale in Ghost, spoilers and link previews
- [Live][]: the Live page: the YouTube channel it shows, the key that reads it, and how a stream goes from scheduled to live

### Working on the site

- [Developing in the dev container][]: working in Zed, with every tool in a container
- [Running it without the container][]: installing Rust and Trunk yourself
- [Making changes][]: branches, pull requests and merging into `main`
- [Build check][]: the check GitHub runs on every pull request into `main`
- [Keeping up to date][]: Dependabot's pull requests, security alerts and the weekly versions check
- [Your own main branch][]: the git hook that guards `main` on your computer

### The server

- [Hosting on your server][]: what the server needs, the first deploy, and Ghost
- [Releases][]: making a release, the images on Docker Hub that the server runs, and their overviews there, which each full release sends from [`docs/dockerhub`](https://github.com/jaygtel/ffxivshop/tree/main/docs/dockerhub)
- [Updating the site][]: putting a new release live, and going back to an earlier one

### Reference

- [Site design][]: the look, fonts, logo, icons, buttons and fields, the welcome overlay and its intro, the pages, the navigation and the footer
- [Assets][]: where the site's files live, and where the build puts them
- [Project layout][]: what each file and folder is for
- [License and credits][]: which licence covers the code, the art and branding, the tales, the livestreams, the fonts, the Discord and X marks, and the game material

## License and credits

© 2026 Jason Telford. The [BSD 3-Clause License](https://github.com/jaygtel/ffxivshop/blob/main/LICENSE) covers the software
only. [`NOTICE.md`](https://github.com/jaygtel/ffxivshop/blob/main/docs/NOTICE.md) lists what falls under each of these:

| Material | Terms |
| --- | --- |
| Rust application code | BSD 3-Clause License |
| JavaScript and development tools | BSD 3-Clause License |
| CSS implementation | BSD 3-Clause License |
| Original logos and artwork | All rights reserved |
| Original branding and visual identity | All rights reserved |
| Third-party fonts: Cinzel, Cormorant Garamond and Alegreya Sans | Their own SIL Open Font License 1.1 (see [`assets/fonts`](https://github.com/jaygtel/ffxivshop/tree/main/assets/fonts)) |
| Third-party marks: Discord and X | Their owners' trademarks |
| Third-party game data and assets | Their respective terms |

The tales on Tales From Eorzea are kept in Ghost, not in this repository, and
all rights in them are reserved too (see
[`NOTICE.md`](https://github.com/jaygtel/ffxivshop/blob/main/docs/NOTICE.md#the-tales-all-rights-reserved)). So are the
livestreams, videos and Shorts on the Live page, which are kept on YouTube
(see [`NOTICE.md`](https://github.com/jaygtel/ffxivshop/blob/main/docs/NOTICE.md#the-livestreams-all-rights-reserved)).

FINAL FANTASY XIV © SQUARE ENIX CO., LTD. All Rights Reserved. FINAL FANTASY is a
registered trademark of Square Enix Holdings Co., Ltd. This is an unofficial fan
site and isn't affiliated with or endorsed by Square Enix. The game material is
used under Square Enix's FINAL FANTASY XIV Materials Usage Policy
([Europe](https://support.eu.square-enix.com/rule.php?id=5383&la=2&tag=authc),
[North America](https://support.na.square-enix.com/rule.php?id=5382&la=1&tag=authc)).

[wiki]: https://github.com/jaygtel/ffxivshop/wiki
[Editing the shop]: https://github.com/jaygtel/ffxivshop/wiki/Editing-the-shop
[Adding items]: https://github.com/jaygtel/ffxivshop/wiki/Adding-items
[Settings and secrets]: https://github.com/jaygtel/ffxivshop/wiki/Settings-and-secrets
[Item links and icons]: https://github.com/jaygtel/ffxivshop/wiki/Item-links-and-icons
[Visitor orders]: https://github.com/jaygtel/ffxivshop/wiki/Visitor-orders
[Tales]: https://github.com/jaygtel/ffxivshop/wiki/Tales
[Live]: https://github.com/jaygtel/ffxivshop/wiki/Live
[Developing in the dev container]: https://github.com/jaygtel/ffxivshop/wiki/Developing-in-the-dev-container
[Running it without the container]: https://github.com/jaygtel/ffxivshop/wiki/Running-it-without-the-container
[Making changes]: https://github.com/jaygtel/ffxivshop/wiki/Making-changes
[Build check]: https://github.com/jaygtel/ffxivshop/wiki/Build-check
[Keeping up to date]: https://github.com/jaygtel/ffxivshop/wiki/Keeping-up-to-date
[Your own main branch]: https://github.com/jaygtel/ffxivshop/wiki/Your-own-main-branch
[Hosting on your server]: https://github.com/jaygtel/ffxivshop/wiki/Hosting-on-your-server
[Releases]: https://github.com/jaygtel/ffxivshop/wiki/Releases
[Updating the site]: https://github.com/jaygtel/ffxivshop/wiki/Updating-the-site
[Site design]: https://github.com/jaygtel/ffxivshop/wiki/Site-design
[Assets]: https://github.com/jaygtel/ffxivshop/wiki/Assets
[Project layout]: https://github.com/jaygtel/ffxivshop/wiki/Project-layout
[License and credits]: https://github.com/jaygtel/ffxivshop/wiki/License-and-credits
