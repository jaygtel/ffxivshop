#!/bin/sh
# Writes /tmp/details.json each time the site's container starts: the shop
# details kept out of the code, such as the Discord name and email
# (shop.toml's ${SHOP_…} values), and whether the shop takes orders
# (SHOP_STATUS and SHOP_STATUS_NOTE), from the settings compose.yaml passes
# in from the server's .env. nginx serves the file (deploy/nginx.conf), and
# the page loads it when it opens (src/details.rs). nginx's image runs this
# from /docker-entrypoint.d, before nginx starts.
#
# Every setting whose name starts with SHOP_ goes in, as they're published on
# the page: never give a real secret that prefix. One that's empty is left
# out, and so is one with a line break or other control character in it. For
# a shop.toml value, the page then shows shop.toml's example, or on the live
# site (demo = false) leaves that detail out. Without SHOP_STATUS, the shop is
# open.
set -eu

file=/tmp/details.json

json=""
given=""
for name in $(env | sed -n 's/^\(SHOP_[A-Z0-9_]*\)=.*/\1/p' | sort -u); do
    value="$(printenv "$name")" || continue
    if [ -z "$value" ]; then
        echo "details.sh: $name is empty in .env, so the page isn't given it"
        continue
    fi
    case $value in
        *[[:cntrl:]]*)
            echo "details.sh: $name has a line break or other control character in it, so the page isn't given it"
            continue
            ;;
    esac
    # Inside a JSON string, \ and " need a \ before them.
    value="$(printf '%s' "$value" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g')"
    json="$json${json:+,}\"$name\":\"$value\""
    given="$given${given:+, }$name"
done

printf '{%s}\n' "$json" > "$file"
echo "details.sh: the page is given ${given:-no shop details}"
