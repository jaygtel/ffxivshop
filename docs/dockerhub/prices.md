# Aether & Allure: the prices service

Keeps the item files of [Aether & Allure](https://aetherandallure.com), a FINAL FANTASY XIV (FFXIV) crafting shop: it builds each item's file from the game's data, and works out its prices from the market board on Sagittarius, so the shop's wares and prices keep up without a new release.

It's one of four images that run the shop, with [`jgtel/aether-allure-site`](https://hub.docker.com/r/jgtel/aether-allure-site), [`jgtel/aether-allure-orders`](https://hub.docker.com/r/jgtel/aether-allure-orders) and [`jgtel/aether-allure-tales`](https://hub.docker.com/r/jgtel/aether-allure-tales). Inside is `shop-tools`, a small Rust program. The shop itself isn't in the image: it's the shop folder on the server (`shop.toml`, `stock.toml` and one file per item under `stock/`), mounted at `/shop-data`. This is the only image that writes to it, and it reads and checks the folder with the same Rust code as the orders service, so the two always agree about what's in it.

## Running it

Run it with the other three from a release's `compose.yaml`, beside your shop folder, `shop-data/`:

```sh
curl -fsSLO https://github.com/jaygtel/ffxivshop/releases/latest/download/compose.yaml
docker compose up -d
```

That starts it as:

```sh
shop-tools prices --refresh --every-days 7 /shop-data
```

It needs no settings. To work the prices out once and stop, leave out `--every-days` (with a release's tag in place of `<version>`; the [releases](https://github.com/jaygtel/ffxivshop/releases) list them). With `--dry-run` it shows each price beside what it would become, and writes nothing:

```sh
docker run --rm -v "$PWD/shop-data:/shop-data" jgtel/aether-allure-prices:<version> \
  prices --refresh --dry-run /shop-data
```

## What it does

- When it starts, so after every update, then every 7 days: brings every item's file up to date with the game's data, and works out every item's prices again, writing them into the item files. The orders service picks the changes up within a minute.
- In between, looks at `stock.toml` every minute. When you copy a new one in, it builds the file of each new item and prices it straight away.
- Each item's standard price is the cheapest listing on the market board (HQ whenever the game makes the item in HQ), a little under it, and never under the item's floor: what all its materials cost there, plus the margin in `shop.toml`. With `max_rise` set in `shop.toml`, a price rises by no more than that percent from one run to the next; a fall is never held back. The price for buyers who bring their own materials takes off what the materials cost, apart from the crystals, which the shop supplies.
- Leaves hand-set items alone: their prices are the ones written in `stock.toml`.
- If a run fails, it tries again an hour later, and the shop keeps the prices it has.
- Only ever writes the item files under `stock/`: each one whole, under another name, then swapped into place, so nothing reads half a file. It never deletes one, and it takes a lock file in the folder while it works, so two runs never write at once.
- `shop-tools check /shop-data` says what needs fixing in the folder, and names each file.
- Only reaches out to [Universalis](https://universalis.app), for the market prices, and to GitHub, for FFXIV Teamcraft's game data and the Eorzea Database ID list, which `--refresh` downloads fresh.
- Runs as a non-root user (10001), with no ports, so the shop folder has to let that user write in it. With the release's `compose.yaml`, it also runs on a read-only filesystem (with a tmpfs at `/tmp`) and no Linux capabilities.
- `docker compose logs prices` shows the files it built and the prices it worked out.

## Tags

Each release has its own tag, such as `v0.8.0`. A tag is never moved or replaced, and there's no `latest` tag: use a release's `compose.yaml`, or a version tag. A version with a hyphen, such as `v0.8.0-rc.1`, is a release candidate: it's for development and never goes live, and `releases/latest` in the commands above always skips it. The [releases](https://github.com/jaygtel/ffxivshop/releases) list them all, with what changed.

## Source and support

- Source: [github.com/jaygtel/ffxivshop](https://github.com/jaygtel/ffxivshop), the `prices` stage of its `Dockerfile`. GitHub Actions builds and pushes the image for each release.
- Documentation: the wiki's [Adding items](https://github.com/jaygtel/ffxivshop/wiki/Adding-items) and [The prices service](https://github.com/jaygtel/ffxivshop/wiki/Hosting-on-your-server#the-prices-service)
- Questions: [Website help](https://github.com/jaygtel/ffxivshop/discussions/categories/website-help), in the project's discussions
- Ideas: [Website ideas](https://github.com/jaygtel/ffxivshop/discussions/categories/website-ideas)
- Bugs: [GitHub issues](https://github.com/jaygtel/ffxivshop/issues)
- Contact: [aetherandallure.com/contact](https://aetherandallure.com/contact)

## Licence

The software is under the [BSD 3-Clause License](https://github.com/jaygtel/ffxivshop/blob/main/LICENSE). It doesn't cover the Aether & Allure logos, artwork, branding or visual identity, which are © 2026 Jason Telford, all rights reserved. [NOTICE.md](https://github.com/jaygtel/ffxivshop/blob/main/docs/NOTICE.md) lists what falls under each.

The market prices come from Universalis, where players upload them from the game, and the items' details and recipes from [FFXIV Teamcraft](https://github.com/ffxiv-teamcraft/ffxiv-teamcraft)'s game data. The game data is Square Enix's.

FINAL FANTASY XIV © SQUARE ENIX CO., LTD. All Rights Reserved. FINAL FANTASY is a registered trademark of Square Enix Holdings Co., Ltd. This is an unofficial fan site and isn't affiliated with or endorsed by Square Enix.
