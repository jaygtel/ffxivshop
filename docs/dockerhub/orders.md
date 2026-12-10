# Aether & Allure: the orders service

The backend of [Aether & Allure](https://aetherandallure.com), a FINAL FANTASY XIV (FFXIV) crafting shop. It answers the site with the shop: its details and everything on sale, read from the shop folder on the server. It takes the orders that visitors send with **Send by email**, and the messages they send from the contact page, and emails each one to the shop through [Postmark](https://postmarkapp.com). Replying to the email answers whoever sent it.

It's one of four images that run the shop, with [`jgtel/aether-allure-site`](https://hub.docker.com/r/jgtel/aether-allure-site), [`jgtel/aether-allure-prices`](https://hub.docker.com/r/jgtel/aether-allure-prices) and [`jgtel/aether-allure-tales`](https://hub.docker.com/r/jgtel/aether-allure-tales). Inside is `shop-orders`, a small Rust web service. The shop itself isn't in the image: it's the shop folder (`shop.toml`, `stock.toml` and one file per item under `stock/`), mounted at `/shop-data`, read-only. One catalogue, held in memory, serves the page and prices every order, and each order is priced and checked with the same Rust code as the site's order panel, so the receipt always says what the panel said.

## Running it

Run it with the other three from a release's `compose.yaml`, beside your shop folder, `shop-data/`, with the settings below in your `.env`:

```sh
curl -fsSLO https://github.com/jaygtel/ffxivshop/releases/latest/download/compose.yaml
docker compose up -d
```

It listens on port 8080 on the project's own network, where only the site can reach it. The site's nginx passes `/api/shop`, `/api/order` and `/api/contact` on to it.

## What it does

- Reads and checks the shop folder when it starts, then looks at it every minute, and takes up a new `stock.toml` or item file by itself, with no restart. `shop.toml` is read when it starts, so a change to that needs `docker compose restart orders`.
- Keeps the last shop that checked out when a new one doesn't: a `stock.toml` with a mistake in it changes nothing, and one broken item file only shows that item with "Ask" until it's fixed. Its log names the file, as `shop-tools check` does.
- Answers `GET /api/shop` with everything the page shows, as JSON. Browsers always ask whether theirs is still current, and are only sent the shop again when it has changed.
- Checks each order and works its prices out again, from the same catalogue. Then it emails the order as a receipt, in HTML with a plain-text copy, and tells the page the order's number.
- If the price of something in an order has changed since the buyer's page loaded, or it can no longer be ordered, sends nothing: the page loads the shop again, and the buyer checks the order first. Nobody is charged a price they didn't see.
- Emails each message from the contact page the same way.
- Turns bots away with a hidden box, and keeps to limits: by default, at most 3 orders an hour from one visitor or to one address, and 20 a day for the whole shop. Messages have limits of their own.
- While the shop is closed (`SHOP_STATUS=closed`), turns orders away. The page still gets the shop, and messages still go through.
- Until its email settings are in place, it says so, and the page tells visitors that sending isn't ready yet.
- Never takes a file name from a request, and never writes to the shop folder.
- Runs as a non-root user (10002), and only reaches out to Postmark. With the release's `compose.yaml`, it also runs on a read-only filesystem (with a tmpfs at `/tmp`) and no Linux capabilities, with a health check (`shop-orders --check`).
- `docker compose logs orders` shows each shop it loaded, each order and message it sent, and any it turned away.

## Settings

The image holds nothing secret, and nothing about the shop. Its settings come from the environment each time it starts:

| Variable | What it does |
| --- | --- |
| `POSTMARK_SERVER_TOKEN` | Your Postmark server's token, used as the SMTP user name and password. The only secret |
| `ORDER_EMAIL_FROM`, `ORDER_EMAIL_TO` | Where orders come from and go to. Both must be on a domain, or have a sender signature, that you've confirmed in Postmark |
| `CONTACT_EMAIL_FROM`, `CONTACT_EMAIL_TO` | The same for messages from the contact page |
| `POSTMARK_SMTP_PORT` | `587`, or `2525` if your host blocks 587 |
| `ORDERS_PER_HOUR`, `ORDERS_PER_DAY` | The limits for orders: 3 and 20 unless set |
| `MESSAGES_PER_HOUR`, `MESSAGES_PER_DAY` | The limits for messages: 3 and 20 unless set |
| `SHOP_DISCORD` | The Discord name on the contact card |
| `SHOP_EMAIL` | The email address on the contact card |
| `SHOP_DISCORD_PROFILE` | Where the footer's Discord icon links: `https://discord.com/users/` and your user ID |
| `SHOP_X_PROFILE` | Where the footer's X icon links: your X profile |
| `SHOP_LODESTONE_PROFILE` | Where the footer's Lodestone icon links: your character's page |
| `SHOP_STATUS` | `open`, `busy` or `closed`. Left empty, the shop is open. While it's closed, the wares stay on show, but nobody can order |
| `SHOP_STATUS_NOTE` | A line beside the status, in your own words, such as `Back on 12 February` |

The `SHOP_` settings fill in the `${SHOP_…}` values in `shop.toml`, and the page shows them. A footer link left empty has no icon. Whatever is in a `SHOP_` variable is shown on the page, so never put a secret in one. To change them, edit `.env` and run `docker compose up -d` again. No new release is needed.

Its command line, where the image's default is `--listen 0.0.0.0:8080 /shop-data`:

```text
shop-orders [--listen ADDRESS] [--save-to FOLDER] [--assets ADDRESS] [--check] [SHOP_FOLDER]
```

`--save-to FOLDER` saves each email as files instead of sending it, for trying it out. `--check` asks whether the service is answering, for Docker's health check.

## Tags

Each release has its own tag, such as `v0.7.0`. A tag is never moved or replaced, and there's no `latest` tag: use a release's `compose.yaml`, or a version tag. A version with a hyphen, such as `v0.7.0-rc.1`, is a release candidate: it's for development and never goes live, and `releases/latest` in the commands above always skips it. The [releases](https://github.com/jaygtel/ffxivshop/releases) list them all, with what changed.

## Source and support

- Source: [github.com/jaygtel/ffxivshop](https://github.com/jaygtel/ffxivshop), the `orders` stage of its `Dockerfile`. GitHub Actions builds and pushes the image for each release.
- Documentation: the wiki's [Visitor orders](https://github.com/jaygtel/ffxivshop/wiki/Visitor-orders), [The orders service](https://github.com/jaygtel/ffxivshop/wiki/Hosting-on-your-server#the-orders-service) and [Settings and secrets](https://github.com/jaygtel/ffxivshop/wiki/Settings-and-secrets)
- Questions: [Website help](https://github.com/jaygtel/ffxivshop/discussions/categories/website-help), in the project's discussions
- Ideas: [Website ideas](https://github.com/jaygtel/ffxivshop/discussions/categories/website-ideas)
- Bugs: [GitHub issues](https://github.com/jaygtel/ffxivshop/issues)
- Contact: [aetherandallure.com/contact](https://aetherandallure.com/contact)

## Licence

The software is under the [BSD 3-Clause License](https://github.com/jaygtel/ffxivshop/blob/main/LICENSE). It doesn't cover the Aether & Allure logos, artwork, branding or visual identity, which are © 2026 Jason Telford, all rights reserved. [NOTICE.md](https://github.com/jaygtel/ffxivshop/blob/main/docs/NOTICE.md) lists what falls under each.

FINAL FANTASY XIV © SQUARE ENIX CO., LTD. All Rights Reserved. FINAL FANTASY is a registered trademark of Square Enix Holdings Co., Ltd. This is an unofficial fan site and isn't affiliated with or endorsed by Square Enix.
