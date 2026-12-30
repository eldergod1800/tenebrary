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
endless connections to the proxy. Any reverse proxy will do. With Caddy, which
gets the certificate itself:

```
sync.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Other proxies may limit uploads; allow 64 MB. If only your own devices use it, a
private network such as Tailscale or WireGuard is safer than the open internet.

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

## Updating

Back up first, and update the server before the apps:

```sh
docker compose pull && docker compose up -d
```

If you build the image yourself, build the new one in place of `docker compose pull`.
