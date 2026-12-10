# Aether & Allure: the tales service

Gives [Aether & Allure](https://aetherandallure.com), a FINAL FANTASY XIV (FFXIV) crafting shop, its Tales From Eorzea pages: [aetherandallure.com/tales](https://aetherandallure.com/tales), Sigrid Halvorsen's journal of her journey through Evercold. The tales are written in [Ghost](https://ghost.org), which runs beside the shop. This service reads them from Ghost's Content API and gives the site everything its Tales pages show.

It's one of four images that run the shop, with [`jgtel/aether-allure-site`](https://hub.docker.com/r/jgtel/aether-allure-site), [`jgtel/aether-allure-prices`](https://hub.docker.com/r/jgtel/aether-allure-prices) and [`jgtel/aether-allure-orders`](https://hub.docker.com/r/jgtel/aether-allure-orders). Inside is `shop-tales`, a small Rust web service, with the site's built `index.html`. The shop's name and the site's address come from `shop.toml` in the shop folder on the server, mounted at `/shop-data`, read-only. It uses the same Rust code as the site for the Tales pages' addresses, cards and tales, so the two always agree. Ghost and its MySQL database aren't in this image: they run as a Compose project of their own, from [`deploy/ghost/`](https://github.com/jaygtel/ffxivshop/tree/main/deploy/ghost).

## Running it

Run it with the other three from a release's `compose.yaml`, beside your shop folder, `shop-data/`, with `GHOST_CONTENT_API_KEY` in your `.env`:

```sh
curl -fsSLO https://github.com/jaygtel/ffxivshop/releases/latest/download/compose.yaml
docker compose up -d
```

It listens on port 8080. The site reaches it on the project's own network, and the site's nginx passes it everything under `/tales` and `/api/tales`. It also joins the `traefik_proxy` network, to reach Ghost by its container's name. Traefik has no route to it, so nothing reaches it from outside.

## What it does

- Answers the Tales pages, `/tales` and `/tales/<slug>`, with the site's own `index.html` and each page's link-preview tags written in: the title and description, Open Graph and X card tags, the canonical address and structured data. For a tale with spoilers, previews only use a picture chosen for sharing, never the tale's feature image.
- Gives the site's code the cards, newest first and 12 to a page, and each tale, cleaned of anything the site doesn't show, with the tales before and after it (`/api/tales/posts`).
- Serves the tales' pictures from Ghost (`/tales/images/…`), in the sizes the page asks for, and lets browsers keep them for a year.
- Keeps each answer from Ghost for a minute, so a newly published tale shows within a minute. If Ghost can't be reached, it keeps serving the last copy it had, up to a day old. With nothing to serve, the Tales pages say the tales can't be loaded.
- Only reads published tales: previews, and everything else in Ghost, stay there.
- Reads `shop.toml` when it starts, and nothing else in the shop folder, so a change to it needs `docker compose restart tales`.
- Runs as a non-root user (10003), and only reaches out to Ghost. With the release's `compose.yaml`, it also runs on a read-only filesystem (with a tmpfs at `/tmp`) and no Linux capabilities, with a health check (`shop-tales --check`).
- `docker compose logs tales` shows where it reads Ghost from, and anything that went wrong.

## Settings

The image holds nothing secret. Its settings come from the environment each time it starts:

| Variable | What it does |
| --- | --- |
| `GHOST_CONTENT_API_KEY` | The Content API key of a custom integration you make in Ghost (Settings → Advanced → Integrations). Until it's set, the Tales pages say the tales can't be loaded |
| `GHOST_URL` | Where to read Ghost: `http://aether-allure-ghost:2368` unless set |

Its command line, where the image's default is `--listen 0.0.0.0:8080 --page /app/index.html /shop-data`:

```text
shop-tales [--listen ADDRESS] [--page FILE] [--check] [SHOP_FOLDER]
```

Without `--page`, it answers the cards, the tales and the pictures, but not the pages.

## Tags

Each release has its own tag, such as `v0.7.0`. A tag is never moved or replaced, and there's no `latest` tag: use a release's `compose.yaml`, or a version tag. A version with a hyphen, such as `v0.7.0-rc.1`, is a release candidate: it's for development and never goes live, and `releases/latest` in the commands above always skips it. The [releases](https://github.com/jaygtel/ffxivshop/releases) list them all, with what changed.

## Source and support

- Source: [github.com/jaygtel/ffxivshop](https://github.com/jaygtel/ffxivshop), the `tales` stage of its `Dockerfile`. GitHub Actions builds and pushes the image for each release.
- Documentation: the wiki's [Tales](https://github.com/jaygtel/ffxivshop/wiki/Tales), [The tales service](https://github.com/jaygtel/ffxivshop/wiki/Hosting-on-your-server#the-tales-service), [Ghost](https://github.com/jaygtel/ffxivshop/wiki/Hosting-on-your-server#ghost) and [Settings and secrets](https://github.com/jaygtel/ffxivshop/wiki/Settings-and-secrets#tales-from-eorzea)
- Questions: [Website help](https://github.com/jaygtel/ffxivshop/discussions/categories/website-help), in the project's discussions
- Ideas: [Website ideas](https://github.com/jaygtel/ffxivshop/discussions/categories/website-ideas)
- Bugs: [GitHub issues](https://github.com/jaygtel/ffxivshop/issues)
- Contact: [aetherandallure.com/contact](https://aetherandallure.com/contact)

## Licence

The software is under the [BSD 3-Clause License](https://github.com/jaygtel/ffxivshop/blob/main/LICENSE). It doesn't cover the Aether & Allure logos, artwork, branding or visual identity, which are © 2026 Jason Telford, all rights reserved. Nor does it cover the tales, which are kept in Ghost, not in this image: they're © Jason Telford, all rights reserved too. [NOTICE.md](https://github.com/jaygtel/ffxivshop/blob/main/docs/NOTICE.md) lists what falls under each.

Screenshots of the game in the tales are Square Enix's. FINAL FANTASY XIV © SQUARE ENIX CO., LTD. All Rights Reserved. FINAL FANTASY is a registered trademark of Square Enix Holdings Co., Ltd. This is an unofficial fan site and isn't affiliated with or endorsed by Square Enix.
