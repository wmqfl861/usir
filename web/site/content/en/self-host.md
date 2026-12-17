# Run your own U社 server

Anyone can run U社 on their own server. The server an account is created on is the one that keeps the account; a community lives on the server of its owner's account. A self-hosted server is run by whoever sets it up: sign-ups, invite codes, retention, storage limits, reports and suspensions.

The one-step installer sets up a U社 server on a fresh Linux server: Synapse with the U社 modules, PostgreSQL, the ingress proxy and the relay, and checks the result. This is its first version; what is still missing is under [Not there yet](#not-yet).

## What you need {#requirements}

- A server running Debian 12 or 13, or Ubuntu 22.04 or 24.04, on x86_64, with a fixed public IPv4 address. Early measurements say 1 CPU core, 2 GB of memory and 20 GB of disk are enough to join communities of 5000 people; add disk for files, as much as the limits you set. The official minimum will be published later.
- A domain name as the server name, such as `chat.example.org`. It is part of every account ID on the server and cannot be changed after installing.
- DNS: an A record pointing the domain at the server's public IPv4 address. Add an AAAA record only if the server has IPv6; otherwise phones on IPv6 cannot connect.
- These ports open in the firewall or the cloud provider's security group:

  | Port | For |
  | --- | --- |
  | TCP 80, 443 | Certificates, and phones and other servers reaching the server |
  | UDP and TCP 3478 | The relay and address discovery |
  | UDP 49152 to 49999 | Data passed on by the relay |

- On a server in mainland China, set up a Docker registry mirror first; otherwise the images cannot be pulled from Docker Hub.

## Installing {#install}

Sign in to the server as root and run:

```sh
curl -fsSLO https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/install.sh
sudo bash install.sh --domain chat.example.org
```

The script checks the system, memory, disk, time sync, DNS and ports; installs Docker from Docker's own repository if it is missing; creates the keys; builds the images on the server; writes the configuration, starts the services and finally checks them. The ingress proxy gets and renews the certificate from Let's Encrypt by itself, usually in less than a minute the first time.

The first installation issues 5 invite codes, each good for 1 sign-up within 30 days. They are printed only this once, so write them down.

### Options {#options}

| Option | What it does |
| --- | --- |
| `--domain NAME` | The server name; required the first time |
| `--tls acme\|internal` | `acme`, the default, gets a certificate from Let's Encrypt; `internal` uses a self-signed one that neither the app nor other servers accept, for testing only |
| `--public-ip ADDR` | The relay's public IPv4 address; by default the domain's A record |
| `--home DIR` | Where to install, `/opt/usir` by default; give the same value every time |
| `--invites N` | How many invite codes the first installation issues, 5 by default |
| `--smtp-host HOST` | The mail server that sends email codes, with `--smtp-port`, `--smtp-security` (`starttls` or `tls`), `--smtp-user`, `--smtp-password-file` and `--mail-from`. Without it there is no sign-up by email, only with a key identity. Keep the password in a file, not on the command line |
| `--no-smtp` | Removes the mail server set before |
| `--ref REF` | Which version to install: a branch, tag or commit, `main` by default |
| `--check` | Only runs the checks, installs nothing |

Later runs do not need these options again: the script keeps the settings of the last run and changes only the ones given.

## After installing {#after}

### The web console {#console}

The web console is at `https://<server name>/admin/`. Run `usir-admin link --name <your name>` on the server to get a sign-in link that works once within 15 minutes, and open it in a browser. The name goes into the governance log.

In the console you can handle reports, suspend and deactivate accounts, close communities, quarantine files, block other servers, publish announcements, issue invite codes, and set retention, storage limits and the other settings. The console is in Chinese for now.

### Sign-ups and invite codes {#invites}

A self-hosted server is not open for sign-up by default: new users need an invite code. Invite codes are issued and revoked on the console's invite code page, or on the command line:

```sh
usir-admin invite create --count 10 --max-uses 1 --days 30
usir-admin invite list
usir-admin invite revoke K7QM-2XRA-9WEH
usir-admin config set auth.invite_code_required=false
```

The last line opens sign-up without invite codes, at once. `usir-admin --help` lists every command.

### Checking the server {#selfcheck}

```sh
/opt/usir/bin/selfcheck
```

It also runs at the end of every installation. It checks the certificate, the client and federation APIs, the web console and the relay, and makes sure that no address of anyone connecting is left in the database or the logs. It connects only to the server itself, so once it is installed, connect with a phone, or open `https://<server name>/_matrix/client/versions` from another machine, to make sure the firewall and DNS are right.

## Upgrading {#upgrade}

Run a newer installer again, without options. It rebuilds the images, rewrites the configuration and restarts the services; data and keys stay. To install a given version, add `--ref <tag or commit>`.

## Backups {#backup}

Back up `/opt/usir/secrets/` and `/opt/usir/data/` together. `secrets/synapse/identity_key` matters most: email addresses and phone numbers are kept only as hashes made with it, so without it nobody who signed up by email or phone can sign in again. Back up the database while the server is stopped, or export it in `/opt/usir` with `docker compose exec db pg_dump -U synapse synapse`.

## Uninstalling {#uninstall}

```sh
cd /opt/usir && docker compose down
```

Then delete `/opt/usir` and `/usr/local/bin/usir-admin`. Make a backup first: once deleted, the accounts and communities on the server cannot be brought back.

## No IP addresses kept {#ip}

By default the server software writes no address of anyone connecting into records it keeps: the ingress proxy keeps no access log, Synapse records only the server's own address, the relay keeps no log, and rate limits use addresses only briefly, in memory. Whoever owns the server can still see the addresses of those connecting on their own machine.

## Not there yet {#not-yet}

- Notifications: self-hosted servers send them through the push gateway run by the project team, so you do not need your own; that gateway is still being set up.
- The relay uses port 3478 only; it cannot yet be reached on port 443 or over TLS.
- Dedicated upgrade and backup scripts come later; for now, upgrading means running the installer again.
