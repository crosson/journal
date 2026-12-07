# Host a journal on the web

`journal-web` shows public journals as web pages. It has no keys. With
writing off (the usual), visitors can't change anything. It needs a computer
that stays on and a disk that is kept. No ports need to be open for syncing.

## 1. Build it

```
cargo build --release -p journal-web
sudo cp target/release/journal-web /usr/local/bin/
```

## 2. Get a link

Someone in the journal runs this, and keeps `journal serve` (or the app)
open until your site has fetched it:

```
journal "RC Club" link
```

Use a link with no invite in it. Only public journals work.

## 3. Write the settings

Save this as `/etc/journal-web.conf`:

```ini
name = RC Forums
journals = <LINK>
```

Add a `journals` line for each journal. Other settings, with their usual
values:

```ini
address = 127.0.0.1
port = 8080
path = /
data = /home/you/.journal-web
connections = 256
connections_each = 64
css =
header =
footer =
ad_top =
ad_side =
ad_bottom =
writing = off
public =
```

`writing = paired` lets people pair a browser with their app and post from
it. It needs HTTPS and a site of its own, so set `public` to the site's
address, like `public = https://forum.example.com`, and leave `path` as `/`.
To try it on your own computer, `public = http://localhost:8080` works too.
Each address may write 30 posts or comments an hour, and the whole site 500.

`writing = anyone` also lets newcomers sign up here, with no app, in a
journal anyone may join. Each address may sign up 5 times an hour, and the
whole site 100.

Each one can be a variable too, like `JOURNAL_WEB_PORT=9000`. Variables win.
`PORT` also works, since many hosts set it. The data folder must be its own:
never one that holds your seed or keys.

## 4. Run it

```
journal-web /etc/journal-web.conf
```

If a journal could not be fetched yet, the site says "Not reached yet"
and keeps trying, waiting longer each time (up to 10 minutes). Check that
its peers are online. There is no need to restart.

To keep it running on Linux, save this as
`/etc/systemd/system/journal-web.service`, then run
`sudo systemctl enable --now journal-web`:

```ini
[Unit]
Description=Journal web gateway
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=/usr/local/bin/journal-web /etc/journal-web.conf
Environment=JOURNAL_WEB_DATA=/var/lib/journal-web
StateDirectory=journal-web
StateDirectoryMode=0700
DynamicUser=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
NoNewPrivileges=yes
CapabilityBoundingSet=
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK
MemoryMax=1G
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

Or use Docker:

```
docker build -f crates/web/Dockerfile -t journal-web .
docker run -d --restart unless-stopped --read-only --cap-drop ALL \
  -p 127.0.0.1:8080:8080 -v journal-data:/data \
  -e JOURNAL_WEB_NAME="RC Forums" -e JOURNAL_WEB_JOURNALS="<LINK>" \
  -e JOURNAL_WEB_CONNECTIONS_EACH=0 journal-web
```

## 5. Add HTTPS

Put a web server in front. With Caddy this is the whole `Caddyfile`:

```caddy
forum.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

With nginx, inside your `server` block:

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
}
```

To live under a path, set `path = /forum` and send `/forum` on as it is.

- **Each visitor's share:** visitors who come through a proxy on another
  machine, or in another container, all look like one address. Set
  `connections_each = 0` and let the proxy do the limiting. A proxy on the
  same machine needs nothing.
- **Don't store pages** in the proxy or a CDN. They are sent as `no-store`,
  so that deleted words don't live on.
- **Big attacks** are a job for a DDoS service.

## 6. Make it yours

`css`, `header`, and `footer` are paths to files. They show on every page.
Start `journal-web` again after a change.

```css
:root {
  --ground: #fffdf7;
  --text: #222;
  --quiet: #666;
  --line: #ddd;
  --accent: #0a58ca;
  color-scheme: light;
}
```

`header` and `footer` are HTML. Scripts, pictures, `style="…"`, and anything
from another site won't load: that is what keeps readers safe. Put styles in
the `css` file.

## 7. Show ads, if you want

Ads are off until you set one. `ad_top`, `ad_side`, and `ad_bottom` are paths
to files. Paste the ad network's HTML into each file you want, then start
`journal-web` again. The top and bottom boxes are 100 pixels tall; the side
one is 160 wide and 600 tall. To change that, use your `css` file:

```css
.ad-top iframe { height: 250px; }
```

- Each ad is in a locked box. It can't see or change your pages. A click
  opens a new tab.
- **Use HTTPS.** Without it, a tab an ad opened can send the
  reader's page somewhere else.
- Some ad networks don't allow being in a box. Those won't work.
- The ad network still learns each reader's internet address and browser, and
  can learn your site's address, but not what page they are on.
