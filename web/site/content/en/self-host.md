# Run your own U社 server

Anyone can run U社 on their own server. The server an account is created on is the one that keeps the account; a community lives on the server of its owner's account. A self-hosted server is run by whoever sets it up: sign-ups, invite codes, retention, storage limits, reports and suspensions.

The one-step installer sets up a U社 server on a fresh Linux server: Synapse with the U社 modules, PostgreSQL, the ingress proxy, the relay and its traffic counts, and checks the result. This is its first version; what is still missing is under [Not there yet](#not-yet).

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

  The other ports are only on the server itself (127.0.0.1) and need no opening, but no other program may use them: TCP 2080 (the ingress proxy's health check), 5432 (PostgreSQL), 8008 (Synapse), 6390 (the relay's traffic counts) and 5766 (the relay's command line).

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
| `--directory-url URL` | The community directory. Only with it can people search for communities in the app and list their own, see [Not there yet](#not-yet) |
| `--ref REF` | Which version to install: a branch, tag or commit, `main` by default |
| `--no-backup` | Upgrade without making a backup first, see [Upgrading](#upgrade) |
| `--restore FILE` | Restore the server from a backup, see [Restoring from a backup](#restore) |
| `--backup-key KEYFILE` | The key of that backup |
| `--check` | Only runs the checks, installs nothing |

Later runs do not need these options again: the script keeps the settings of the last run and changes only the ones given.

The script has a few more options, for signing up with a Google account, an Apple account or a phone number, and for managing the directory in the console. They are meant for the official server and for those who build the app themselves; `bash install.sh --help` lists every option.

## After installing {#after}

### The web console {#console}

The web console is at `https://<server name>/admin/`. Run `usir-admin link --name <your name>` on the server to get a sign-in link that works once within 15 minutes, and open it in a browser. Every change made with that link goes into the governance log under this name; when several people run the server, issue each a link under a name of their own.

In the console you can handle reports, suspend and deactivate accounts, close communities, quarantine files, block other servers, publish announcements, issue invite codes, set retention, storage limits and the other settings, and read in the governance log who did what and when. The console is in Chinese for now.

### Sign-ups and invite codes {#invites}

A self-hosted server is not open for sign-up by default: new users need an invite code. Invite codes are issued and revoked on the console's invite code page, or on the command line:

```sh
usir-admin invite create --count 10 --max-uses 1 --days 30
usir-admin invite list
usir-admin invite revoke K7QM-2XRA-9WEH
usir-admin config set auth.invite_code_required=false
```

The last line opens sign-up without invite codes, at once. `usir-admin --help` lists every command.

### Blocking servers, and other Matrix servers {#blocking}

Enter a server name on the console's page of blocked servers, or `*.` followed by a domain (every server below it). It takes effect at once:

- The ingress proxy refuses the federation requests it sends. Your users do not see what its users write and get no invites from them.
- Its users are removed from the communities created on your server. They get no new messages from there and cannot join again.
- Your users leave the communities created there and their private chats with its users. They cannot join those communities or start new private chats with its users.
- Once you unblock it, nobody who left or was removed is brought back; they can join again themselves. It then sends the messages from the time in between that have not arrived.

Some things cannot be stopped:

- A community created on a third server is not yours to manage: its users and yours both stay in it. What your users write there still reaches the blocked server, what its users write is hidden from yours, and servers can disagree about who is a member.
- When your community also has users of a third server, the blocked server's users may get back into an open community through that one. Your server does not count them as members, and they get into none of the channels unless an administrator of the community is on the third server.
- Your users can still download files from it and look up its users' profiles.
- A server set up again under another domain has to be blocked again.

By default your server only deals with servers that run the U社 server software: your users cannot join communities on other Matrix servers or chat privately with users there, because other Matrix software does not follow U社's message requests and community rules. This is a matter of compatibility, not a security boundary: it only looks at whether the other server offers U社's API, and that answer can be forged. Against a malicious server, use blocking as described above. To deal with every Matrix server:

```sh
usir-admin config set governance.interoperate_with_all_servers=true
```

Servers with capital letters in their server name stay out even then.

### Relay traffic {#relay}

When two phones cannot connect directly, or one of them has chosen to hide its IP address, the data between them goes through the relay on the server. By default each account can pass at most 2 GiB a day through the relay, counted by UTC day, both directions between the phone and the relay together; new key-identity accounts get the low tier in their first 7 days, a fifth by default. Once an account reaches the limit, it cannot use the relay until the next UTC day, and its sessions through the relay are cut. A single file sent through the relay is at most 200 MiB by default. Both are settings, which you change on the console's settings page or on the command line, at once:

```sh
usir-admin config set relay.daily_mib=4096
usir-admin config set relay.max_file_mib=500
```

Both are in MiB. Setting `relay.daily_mib` to 0 lets nobody use the relay.

### Checking the server {#selfcheck}

```sh
/opt/usir/bin/selfcheck
```

It also runs at the end of every installation. It checks the certificate, the client and federation APIs, the web console, the relay and its traffic limit, makes sure that the services meant only for the server itself cannot be reached on its other addresses, and makes sure that no address of anyone connecting is left in the database or the logs. If a community directory is set, the check asks it once too, and only says so when it does not answer; that does not count as a failure. Otherwise it connects only to the server itself, so once it is installed, connect with a phone, or open `https://<server name>/_matrix/client/versions` from another machine, to make sure the firewall and DNS are right.

## Upgrading {#upgrade}

Run a newer installer again, without options. It rebuilds the images, rewrites the configuration and restarts the services; data and keys stay. To install a given version, add `--ref <tag or commit>`.

When the version changes, the installer first makes a backup in `/opt/usir/backups/before-upgrade/`, where the newest two are kept. If that fails it stops without upgrading and the server keeps running; if you have just made a backup yourself, add `--no-backup`. If the services do not start after the upgrade, or a check fails, the installer ends by printing the commands that take you back to the version before.

## Backups {#backup}

```sh
sudo /opt/usir/bin/backup
sudo /opt/usir/bin/backup --to /mnt/backup --keep 7
```

The server keeps running. Each run makes one encrypted file with everything needed to restore the server: the database, uploaded files, settings, certificates, and all keys except the one described below. Without options it goes to `/opt/usir/backups`; `--to` names another directory, and `--keep 7` keeps only the newest 7. A backup that stays on this machine is lost with it, so copy it to another one.

**Right after installing, store a copy of the backup key somewhere else**, in a password manager for example. It is `/opt/usir/secrets/backup_key`; it is not in the backups, and nobody can open them without it. Anyone who has both a backup and this key can read everything on the server, so keep the two apart.

To back up every day, put one line in `/etc/cron.d/usir-backup`:

```
30 3 * * * root /opt/usir/bin/backup --keep 7 >>/var/log/usir-backup.log
```

### Restoring from a backup {#restore}

When the server is broken, when you move to another machine, or to go back to a backup: point the domain at the new machine, download the installer as described under [Installing](#install), and run:

```sh
sudo bash install.sh --restore <backup file> --backup-key <backup key>
```

The server name and the settings come from the backup, and the server name cannot be changed. The installer restores only into an empty installation directory: on the same machine, first run `docker compose down` in `/opt/usir`, then rename that directory.

What you get is the server as it was when the backup was made; everything after that is gone. Later messages, files and new accounts are missing; devices that signed in later have to sign in again, and devices that signed out later count as signed in again; later changes of an identity key, deleted accounts and suspensions are back to what they were. So use the newest backup, and afterwards ask your users to check which devices are signed in.

## Uninstalling {#uninstall}

```sh
cd /opt/usir && docker compose down
```

Then delete `/opt/usir` and `/usr/local/bin/usir-admin`. Make a [backup](#backup) first and store it and the backup key elsewhere: without one, the accounts and communities on the server cannot be brought back.

## No IP addresses kept {#ip}

By default the server software writes no address of anyone connecting into records it keeps: the ingress proxy keeps no access log, Synapse records only the server's own address, the relay keeps no log, and rate limits use addresses only briefly, in memory. The relay's traffic counts are kept only in memory, only on the server itself, and hold only credential user names and byte counts; when the module cuts the sessions of an account over its limit, the session list it reads holds phone addresses, of which it takes only the session numbers and user names, and it keeps nothing. Whoever owns the server can still see the addresses of those connecting on their own machine.

## Not there yet {#not-yet}

- Notifications: self-hosted servers send them through the push gateway run by the project team, so you do not need your own; that gateway is still being set up.
- The community directory: the one run by the project team is not online yet. Until it is, people on a self-hosted server can neither search for communities nor list their own; they invite others with links and QR codes.
- The relay uses port 3478 only; it cannot yet be reached on port 443 or over TLS.
