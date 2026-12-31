# Running a sync server

The server lets your devices sync, and it serves the web version. It stores only
what the devices have already encrypted. One server can hold several accounts,
for a family for example; each is by invitation.

You need Docker, and an address with **https**. The apps refuse plain http,
except to the same computer.

## Start it

In a folder for the server, `compose.yml`:

```yaml
services:
  pim-server:
    image: ghcr.io/eldergod1800/tenebrary-server:latest
    ports:
      - "127.0.0.1:8080:8080"   # only for the https proxy on this machine
    volumes:
      - ./data:/data
    # environment:
    #   PIM_WEB: "off"          # leaves out the web version
    read_only: true
    cap_drop: [ALL]
    security_opt: ["no-new-privileges:true"]
    mem_limit: 512m
    restart: unless-stopped
```

The server runs as user 65532, which has to own the data folder:

```sh
mkdir data && sudo chown 65532:65532 data && sudo chmod 700 data
docker compose up -d
```

The image is for 64-bit Intel, AMD and ARM computers. GitHub builds it from this
repository. To stay on one version, write its number in place of `latest`.

To build it yourself instead, which can take 10 minutes or more:

```sh
git clone https://github.com/eldergod1800/tenebrary.git && cd tenebrary
docker build -f Dockerfile.server -t pim-server .
```

Then use `image: pim-server` in `compose.yml`.

## Put https in front

Never expose port 8080 itself: it has no encryption of its own, and leaves slow or
endless connections to the proxy. Any of these will do; you don't need Tailscale.

| Way | What you need | Who can reach the server |
|---|---|---|
| [Domain name and Caddy](#domain-name-and-caddy) | A domain name; ports 80 and 443 open to the internet | Anyone, up to the sign-in |
| [Cloudflare Tunnel](#cloudflare-tunnel) | A domain name on Cloudflare; no open ports | Anyone, up to the sign-in |
| [Tailscale](#tailscale) | Tailscale on the server and on each device | Only your own devices |

If only your own devices use it, a private network such as Tailscale or WireGuard is
safer than the open internet.

**The certificate has to come from a publicly trusted provider**, such as Let's
Encrypt, which is free. The desktop and phone apps refuse self-signed certificates and
ones from your own certificate authority (Caddy's `tls internal`, for example), even
if you installed them on the device.

### Domain name and Caddy

Point the name at your server. Caddy gets the certificate itself:

```
sync.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Other proxies work too. Some limit uploads; allow 64 MB.

### Cloudflare Tunnel

Run `cloudflared` on the server, and give the tunnel a public hostname that leads to
`http://localhost:8080`. Cloudflare provides the certificate. It also handles the
connection, so it can see when and from where you sync, but your notes are encrypted
before they leave the device.

### Tailscale

Turn on HTTPS certificates in Tailscale's admin console (under DNS), then on the
server:

```sh
sudo tailscale serve --bg 8080
```

It prints the address to enter in the app, like `https://server.example.ts.net`. The
server's name appears in the public list of certificates; what is on it doesn't.

## Accounts

```sh
docker compose exec pim-server pim-server invite sam      # a code, good for 7 days, once
docker compose exec pim-server pim-server accounts        # who is there, and how much they store
docker compose exec pim-server pim-server sign-out sam    # ends all sessions
```

Create the vault in the desktop or phone app, then enter the address and the code
under **Settings → Sync**. Other devices, and the web version, sign in with the
account name and the vault password.

After 20 wrong passwords, signing in to that account pauses: one more try every 30
seconds. Devices that are signed in already aren't affected.
Someone who knows an account name can keep new sign-ins waiting this way. On a
public address, limit requests per visitor in your proxy as well, or keep the
server on a private network such as Tailscale. There is no storage
limit per account, so invite only people you trust with your disk space.

## Backups

```sh
docker compose exec pim-server pim-server snapshot        # writes data/snapshot.db
```

Then back up `snapshot.db` and the `blobs` folder. To restore, put them in an empty
data folder, rename `snapshot.db` to `pim-server.db`, and give everything back to the
server's user, or it won't start:

```sh
sudo chown -R 65532:65532 data && sudo chmod 700 data
```

Someone who gets a backup still needs the vault password, but can try guesses, so
keep backups private and passwords long.

### Try a restore before you need one

This starts a second server from your
backup, next to the real one, which keeps running. In a folder of its own, with your
backup in `backup/`:

```sh
mkdir -p drill/data
sudo cp -r backup/snapshot.db backup/blobs drill/data/
sudo mv drill/data/snapshot.db drill/data/pim-server.db
sudo chown -R 65532:65532 drill/data && sudo chmod 700 drill/data
docker run -d --name tenebrary-drill -p 127.0.0.1:8081:8080 \
  -v "$PWD/drill/data:/data" ghcr.io/eldergod1800/tenebrary-server:latest
docker exec tenebrary-drill pim-server accounts           # your accounts, with their records
```

Then sign in as a new device would: open `http://localhost:8081` in a private browser
window and use your account name and vault password. If the server is another computer,
run `ssh -L 8081:localhost:8081 you@your-server` on yours first and leave it open.

Check that your newest notes from before the backup are there, and open one with a
picture or file, because those are stored in `blobs`.

**Don't connect your apps to this copy.** It is older than your real data, and what you
write in it is thrown away at the end:

```sh
docker rm -f tenebrary-drill && sudo rm -r drill
```

Do it again now and then, and after changing how you make backups.

## Updating

Back up first, and update the server before the apps:

```sh
docker compose pull && docker compose up -d
```

If you build the image yourself, build the new one in place of `docker compose pull`.
