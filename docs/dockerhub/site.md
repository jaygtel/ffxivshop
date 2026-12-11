# Aether & Allure: the site

The website for [Aether & Allure](https://aetherandallure.com), a FINAL FANTASY XIV (FFXIV) crafting shop: wares made to order, tales told and adventures streamed, by Sigrid Halvorsen on Sagittarius (Chaos). Visitors look through the wares with this week's market board prices, then send an order by email or copy it for Discord. They can also read Tales From Eorzea, Sigrid's journal.

This image is the site itself: [unprivileged nginx](https://hub.docker.com/r/nginx/nginx-unprivileged) on Alpine, serving a site written in Rust with Leptos, which runs in the browser as WebAssembly. Nothing about the shop is built into it: the page asks the orders service for the shop each time it opens. It works with three other images:

- [`jgtel/aether-allure-orders`](https://hub.docker.com/r/jgtel/aether-allure-orders) answers the page with the shop, and emails the orders, and the messages from the contact page.
- [`jgtel/aether-allure-prices`](https://hub.docker.com/r/jgtel/aether-allure-prices) builds the shop's item files, and works out their prices from the market board every week.
- [`jgtel/aether-allure-tales`](https://hub.docker.com/r/jgtel/aether-allure-tales) gives it the Tales pages, read from Ghost, and the Live page's livestreams, read from YouTube.

The site and the three services share one Rust crate for what the page is sent, an order's sums and checks, and the Tales pages, so the page, the emailed receipts and the Tales pages always agree.

## Running it

Each published release comes with a `compose.yaml` that runs all four images, each pinned by its version and digest. Put it beside your `.env` and your shop folder, `shop-data/`, and start it:

```sh
curl -fsSLO https://github.com/jaygtel/ffxivshop/releases/latest/download/compose.yaml
docker compose up -d
```

The wiki's [Hosting on your server](https://github.com/jaygtel/ffxivshop/wiki/Hosting-on-your-server) page covers the rest: the shop folder, the `.env` settings, Traefik and Cloudflare.

To look at the site on its own, run a release's tag (written `<version>` here; the [releases](https://github.com/jaygtel/ffxivshop/releases) list them) and open http://localhost:8080:

```sh
docker run --rm -p 8080:8080 jgtel/aether-allure-site:<version>
```

On its own, the page says the shop cannot be loaded, as there's no orders service to ask for it.

## What it does

- Serves the pages (`/`, `/shop`, `/live` and `/contact`) on port 8080, and "not found" for any other address.
- Passes `/api/shop`, `/api/order` and `/api/contact` on to the orders service (`aether-allure-orders`, port 8080): the shop the page shows, the orders it sends and the contact page's messages. If the service can't be reached, the page says the shop cannot be loaded.
- Passes the Tales pages (`/tales` and `/tales/…`) and `/api/tales/…` on to the tales service (`aether-allure-tales`, port 8080). If the service can't be reached, the Tales pages still open, and say the tales can't be loaded.
- Passes `/api/live` on to the tales service too: what the Live page shows. If the service can't be reached, the Live page says the livestreams can't be loaded.
- Lets browsers keep the build files, which have hashed names, for a year, and has them check everything else on every visit, so a new release shows straight away. The shop, the Tales pages, their pictures and the Live page's livestreams get theirs from the services that send them.
- Runs as a non-root user. With the release's `compose.yaml`, it also runs on a read-only filesystem (with a tmpfs at `/tmp`), with no Linux capabilities, no ports published on the host, and a health check.

## Settings

None. The image holds nothing secret, nothing about the shop and no settings of its own. The shop's details, the `SHOP_` settings in `.env` included, reach the page through the [orders service](https://hub.docker.com/r/jgtel/aether-allure-orders).

## Tags

Each release has its own tag, such as `v0.7.0`. A tag is never moved or replaced, and there's no `latest` tag: use a release's `compose.yaml`, or a version tag. A version with a hyphen, such as `v0.7.0-rc.1`, is a release candidate: it's for development and never goes live, and `releases/latest` in the commands above always skips it. The [releases](https://github.com/jaygtel/ffxivshop/releases) list them all, with what changed.

## Source and support

- Source: [github.com/jaygtel/ffxivshop](https://github.com/jaygtel/ffxivshop), the `site` stage of its `Dockerfile`. GitHub Actions builds and pushes the image for each release.
- Documentation: [the wiki](https://github.com/jaygtel/ffxivshop/wiki)
- Questions: [Website help](https://github.com/jaygtel/ffxivshop/discussions/categories/website-help), in the project's discussions
- Ideas: [Website ideas](https://github.com/jaygtel/ffxivshop/discussions/categories/website-ideas)
- Bugs: [GitHub issues](https://github.com/jaygtel/ffxivshop/issues)
- Contact: [aetherandallure.com/contact](https://aetherandallure.com/contact)

## Licence

The software is under the [BSD 3-Clause License](https://github.com/jaygtel/ffxivshop/blob/main/LICENSE). It doesn't cover the Aether & Allure logos, artwork, branding or visual identity: website design © 2026 Jason Telford, all rights reserved. The fonts keep their own SIL Open Font License. [NOTICE.md](https://github.com/jaygtel/ffxivshop/blob/main/docs/NOTICE.md) lists what falls under each.

FINAL FANTASY XIV © SQUARE ENIX CO., LTD. All Rights Reserved. FINAL FANTASY is a registered trademark of Square Enix Holdings Co., Ltd. This is an unofficial fan site and isn't affiliated with or endorsed by Square Enix.
