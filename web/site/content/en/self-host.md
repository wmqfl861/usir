# Run your own U社 server

Anyone can run U社 on their own server. The server an account is created on is the one that keeps the account; a community lives on the server of its owner's account. A self-hosted server is run by whoever sets it up: sign-ups, invite codes, retention, storage limits, reports and suspensions.

The one-step installer sets up a U社 server on a fresh Linux server: Synapse with the U社 modules, PostgreSQL, the ingress proxy, the relay and its traffic counts, and the program that lets the proxy and the relay share port 443, and checks the result. What is still missing is under [Not there yet](#not-yet).

## What you need {#requirements}

- A server running Debian 12 or 13, or Ubuntu 22.04, 24.04 or 26.04, on x86_64 or arm64, with a fixed public IPv4 address and at least 1 CPU core, 2 GB of memory and 20 GB of disk, see [The minimum](#minimum).
- A domain name as the server name, such as `chat.example.org`. It is part of every account ID on the server and cannot be changed after installing.
- DNS: an A record pointing the domain at the server's public IPv4 address. Add an AAAA record only if the server has IPv6; otherwise phones on IPv6 cannot connect.
- These ports open in the firewall or the cloud provider's security group:

  | Port | For |
  | --- | --- |
  | TCP 80, 443 | Certificates, and phones and other servers reaching the server. 443 is a port of the relay too: some networks let only web ports through, and phones there reach the relay this way |
  | UDP and TCP 3478 | The relay and address discovery |
  | UDP 49152 to 49999 | Data passed on by the relay |

  The other ports are only on the server itself (127.0.0.1) and need no opening, but no other program may use them: TCP 2080 (the ingress proxy's health check), 5432 (PostgreSQL), 8008 (Synapse), 6390 (the relay's traffic counts) and 5766 (the relay's command line).

- The server has to reach Docker's own repository (`download.docker.com`), Docker Hub, GitHub and the npm registry. On a server in mainland China, set up a Docker registry mirror first, see [When the installation stops](#trouble).

### The minimum {#minimum}

**1 CPU core, 2 GB of memory and 20 GB of disk.** People on such a server can join communities of up to 5000 people and 30 channels, which is also the limit for one community. To create communities of several thousand people on the server itself, 2 cores are better.

Of the 20 GB, the system, Docker and the images take about 6 GB; the rest is for data. Add more for what you expect:

| What | How much disk |
| --- | --- |
| A full community (5000 people, 30 channels), on whichever server it was created, as long as someone on yours is in it | About 2.5 GB |
| A channel of 5000 people on your server with 1000 messages a day | About 4 GB |
| Files that people upload | No more than the storage limits you set |
| Pictures and files fetched from other servers | Deleted when nobody has opened them for three days. With less than 2 GB of disk left, no more are fetched until there is room again |
| Files in reported messages, kept with the report | No more than 1 GB for each account that reports, unless you change it in the console |
| The backups made before upgrades | 2 at most, each with the database and all files, so on a server with many files plan for three times their size |
| The backups made every day, if you turn them on with `--backup-daily` | 7 by default, each as large as those above, so each one that you keep takes the size of all files once more. Leave room for one more than that: the oldest goes only when the new one is there. If they do not fit, keep fewer with `--backup-keep` |

## Installing {#install}

Sign in to the server as root and run:

```sh
curl -fsSLO https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/install.sh
sudo bash install.sh --domain chat.example.org
```

The script checks the system, memory, disk, time sync, DNS and ports; installs Docker from Docker's own repository if it is missing; creates the keys; builds the images on the server; writes the configuration, starts the services and finally checks them. The ingress proxy gets and renews the certificate from Let's Encrypt by itself, usually in less than a minute the first time.

Before it starts the services, the script also has the machine send data with BBR, so that pictures and files get through lines that lose packets. Other programs on the machine then use it too; if you have chosen another way of sending yourself, the script leaves it alone. To go back, write `cubic` in place of `bbr` in `/etc/sysctl.d/60-usir.conf` and restart the machine; upgrades do not change it again.

On a fresh server all of it takes about 2 minutes, depending on the network.

What the script, the check of the server and `usir-admin` print is in Chinese for now, while the web console is in English as well. These are the words to look for:

| It prints | It means |
| --- | --- |
| `==>` | What it is doing now |
| `注意：` | A warning; it goes on |
| `错误：` | An error; it has stopped, and this line says why |
| `通过` and `没通过` | A check of the server that passed, and one that failed |
| `全部通过。` | All checks passed |
| `服务器装好了` | The server is installed |
| `第一批邀请码` | Below this line are the first invite codes |
| `后台的登录链接` | Below this line is the sign-in link for the console |

The words for what can go wrong are under “When the installation stops”. For any other line a translator will do.

After the first installation the script ends by printing a sign-in link for the console and 5 invite codes, only this once. The link works once within 15 minutes: open it in a browser right away and you are signed in to [the web console](#console). Each invite code is good for 1 sign-up within 30 days, so write them down.

::: server-release
### Checking the script first {#verify}

By default the script installs only what the U社 project has signed, and checks the server's code itself. The script comes from GitHub, though. To be sure of it as well, compare it with the SHA-256 given here before you run it: this website is not on GitHub, so whoever can change things there cannot change them here. The official server now has release {release} ({date}). This downloads the script of that release and runs it only if it is the right one:

```sh
curl -fsSLO https://github.com/wmqfl861/usir/releases/download/server-v{release}/install.sh
echo "{install_sha256}  install.sh" | sha256sum --check &&
  sudo bash install.sh --domain chat.example.org
```

Only the first installation needs this. When you upgrade later, the release that you have checks the new one.
:::

### Options {#options}

| Option | What it does |
| --- | --- |
| `--domain NAME` | The server name; required the first time |
| `--tls acme\|internal` | `acme`, the default, gets a certificate from Let's Encrypt; `internal` uses a self-signed one that neither the app nor other servers accept, for testing only |
| `--public-ip ADDR` | The relay's public IPv4 address; by default the domain's A record |
| `--home DIR` | Where to install, `/opt/usir` by default; an upgrade does not need it again |
| `--invites N` | How many invite codes the first installation issues, 5 by default |
| `--smtp-host HOST` | The mail server that sends email codes, with `--smtp-port`, `--smtp-security` (`starttls` or `tls`), `--smtp-user`, `--smtp-password-file` and `--mail-from`. Without it there is no sign-up by email; if Google and Apple below are not turned on either, only with a key identity. Keep the password in a file, not on the command line |
| `--no-smtp` | Removes the mail server set before |
| `--operator-email EMAIL` | The server writes to this address when a security update is missing, when there are new reports, and when the disk is filling up, a backup is overdue, a certificate was not renewed or no notifications reach the phones, see [Hearing of new versions](#updates), [Hearing of new reports](#report-emails), [Disk, backups and certificates](#condition) and [When no notifications reach the phones](#reminders). At the end of the installation it gets one email to try it. It needs a mail server |
| `--backup-daily HH:MM` | Make a backup every day at this time, in the server's time zone; none by default, see [Backups](#backup) |
| `--backup-keep N` | How many of the daily backups to keep, 7 by default |
| `--backup-copy-url URL` | Store each backup in the cloud as well; give it together with `--backup-copy-key-id` and `--backup-copy-secret-file`. Not by default, see [Storing them in the cloud](#backup-copies) |
| `--backup-copy-keep N` | How many to keep there, by default as many as with `--backup-keep` |
| `--update-check no` | Do not look for new versions; `yes` by default |
| `--directory-url URL` | The community directory. Only with it can people search for communities in the app and list their own, see [Not there yet](#not-yet). The console's page Communities says whether the directory took the listed ones, and why not |
| `--google-client-ids app` | People can sign up with a Google account; you need not register anything with Google. The server has to reach Google, which it usually cannot from mainland China |
| `--apple-client-ids app` | People can sign up with an Apple account; you need not register anything with Apple either |
| `--ref REF` | Installs a version that is not signed: a branch, tag or commit, for development and testing only |
| `--no-backup` | Upgrade without making a backup first, see [Upgrading](#upgrade) |
| `--restore FILE` | Restore the server from a backup, see [Restoring from a backup](#restore) |
| `--backup-key KEYFILE` | The key of that backup |
| `--logout-all` | Together with `--restore`: every device has to sign in again after the restore |
| `--new-secrets` | Replace the server's keys, see [The database or a backup got into other hands](#leak) |
| `--check` | Only runs the checks, installs nothing |

To change one of these later, give it to `sudo usir-admin upgrade`, see [Upgrading](#upgrade). What you do not give stays as it is.

The script has a few more options, for signing up with a phone number and for managing the directory in the console. They are meant for the official server and for those who build the app themselves; `bash install.sh --help` lists every option, in Chinese.

### When the installation stops {#trouble}

When the script stops, its last line says why. Once that is fixed, run the same command again: what is already done is not lost, and the keys stay the same.

| What you see | What to do |
| --- | --- |
| The domain has no A record yet: `还没有 A 记录` | Add it where you manage the domain and wait a few minutes. Run the script again once `getent ahostsv4 <domain>` shows the address |
| Let's Encrypt issued no certificate: `Let's Encrypt 没有签发` | Usually the domain's A record is not this server's public address, or the firewall or the cloud provider's security group does not let TCP 80 and 443 in. The script waits a minute and asks once more by itself; if it is fixed by then, the installation goes on |
| The answer of Let's Encrypt says too many | It was asked too often; run the script again at the time it gives. This happens after 5 failures in an hour or 5 certificates in a week for the same domain, so fix the cause first, and do not keep deleting the installation directory to start over: the certificate is in it |
| Another program uses a port: `已经被别的程序占用` | The program is named in brackets, usually a web site or a database that is already installed. Stop it, or use another machine |
| Another program is installing software: `有别的程序正在安装软件` | A server that has just started is updating itself. The script waits, for up to 15 minutes |
| An image could not be downloaded, `没有下载下来`, or built, `构建失败` | See the reason above it. Too Many Requests: Docker Hub limits downloads without an account; run the script again in a few hours, or run `docker login` first. timeout: it cannot be reached, which is common in mainland China, see below. If this happens during an upgrade, the server keeps running as before |
| A container did not start: `有容器没有正常启动` | In `/opt/usir`, run `docker compose ps` to see which one, then `docker compose logs <name>` to see why |
| One of the checks failed: `自检没有全部通过` | The failed ones are listed again at the end. Once they are fixed, run `/opt/usir/bin/selfcheck`; if it is about the certificate, run the same command again |

In mainland China, Docker Hub and Docker's own repository often cannot be reached:

- A registry mirror: put the address that your cloud provider or a mirror site gives you into `/etc/docker/daemon.json`. Create the file if it is not there; you can also write it before Docker is installed. If Docker is already installed, run `systemctl restart docker` afterwards.

  ```
  {"registry-mirrors": ["https://<address of the mirror>"]}
  ```

- Installing Docker yourself: install Docker with its compose and buildx plugins from your cloud provider's mirror, then run the script; it no longer needs Docker's own repository.

Every image is fixed by the digest of its content, so Docker refuses it if a mirror hands out something else.

If you ask someone for help, you can show them what the script printed: there are no keys in it. Only the sign-in link and the invite codes at the end of the first installation are not for others.

## After installing {#after}

### The web console {#console}

The web console is at `https://<server name>/admin/`. The first time, sign in with the link that the installer prints at the end; later, run `usir-admin link --name <your name>` on the server to get a new one. A link works once within 15 minutes: open it in a browser, on a computer or a phone, and you are signed in for 8 hours. Every change made with that link goes into the governance log under this name, and so does each sign-in and sign-out; when several people run the server, issue each a link under a name of their own.

If the console says that a link is invalid or already used, although it is less than 15 minutes old and you have not opened it, somebody else opened it first. The console's page Overview also lists who is signed in to it, and since when; those that signed out or ran out are on the page Governance log, under the kind “Sign-ins to the console”. If one of these sign-ins belongs to none of you, or a computer that is signed in to the console was lost, choose “End every sign-in” below the list, or run this on the server:

```sh
usir-admin logout-operators
```

It ends every sign-in to the console at once and voids every sign-in link issued before, while users stay signed in. Then issue a new link, sign in, and look on the page Governance log for changes that none of you made.

In the console you can handle reports, suspend and deactivate accounts, close communities, quarantine files, block other servers, publish announcements, leave a contact, issue invite codes, set retention, storage limits and the other settings, and read on the page Governance log who did what and when. The console is in English or in Chinese, whichever your browser asks for; a button at the top of the page changes it.

The console can be opened from anywhere, and the sign-in link is what guards it. If everybody who runs the server has a fixed public address, you can add one more layer and let only those addresses open it:

```sh
sudo usir-admin upgrade --admin-from 203.0.113.7,2001:db8:1::/48
```

Name addresses as they are seen from outside, or whole ranges: sign in to the server from that computer by SSH, and the first thing that `echo $SSH_CLIENT` prints is its address. If your server name has an IPv6 address as well, browsers use that, so name the IPv6 range too. To any other address the console looks like a page that does not exist; the app and other servers are not affected. Most home connections and mobile networks change their addresses, so this is not for them. If you cannot open the console yourself any more, run the command on the server again with the new address, or with an empty value (`""`) to remove the limit.

Most settings take effect at once, and you can change them back at any time. Keeping messages and files for less time is the exception: it deletes what is older for good, so it takes effect only after 7 days. Until then the page Overview shows it, and you can take it back if it was a mistake or if it was not you.

A browser that has opened the console uses only HTTPS for this server name for a year, on every port. If the machine also has pages that work over plain HTTP only, open those under another domain name or by the IP address.

### Sign-ups and invite codes {#invites}

A self-hosted server is not open for sign-up by default: new users need an invite code. Invite codes are issued and revoked on the console's page Invite codes, or on the command line:

```sh
usir-admin invite create --count 10 --max-uses 1 --days 30
usir-admin invite list
usir-admin invite revoke K7QM-2XRA-9WEH
usir-admin config set auth.invite_code_required=false
```

The last line opens sign-up without invite codes, at once. `usir-admin --help` lists every command, in Chinese.

### How users reach you {#contact}

The app sends people to the operator of this server when their account is suspended, their community is being closed, a message of theirs was deleted, or they forgot their login passphrase. Leave an email address or a web page on the console's page Contact, or both, and the app shows it in those places. It is also on the page about this server that people see before they sign in, and in “Me” under “About the server”. If you leave nothing, all the app can say is that you did not.

Anybody can read it without signing in, because those who look for you may be the ones who cannot get in. So set up an address for this, and do not use your own. The app says that the operator left it and that it has not been checked; it can be copied there, but not opened. The operators of other servers can look it up, too: it is where Matrix has a place for it, `/.well-known/matrix/support`.

The page Overview always shows what is left there now. If none of you wrote that, somebody else got into the console: end every sign-in first, see [The web console](#console), and then put it right. What somebody writes to you does not prove who they are, least of all when they ask you to [remove a login passphrase](#passphrase).

### Someone forgot their login passphrase {#passphrase}

People who registered with an email address or a phone number can set a login passphrase in the app. From then on, signing in on a new phone or deleting the account with a code also needs the passphrase, so nobody gets in with the number or the address alone.

Whoever forgets it but is still signed in on an old phone can set a new one in the app with a code. Without an old phone only you can remove it: look the account up by its ID on the console's page Accounts and choose “Remove the login passphrase”, or use the command line:

```sh
usir-admin login-guard remove @someone:chat.example.org --note "checked in person"
```

Afterwards whoever receives the codes can sign in to the account, so first make sure that the one asking is its owner:

- Meet in person or in a video call, or ask somebody who knows the owner to do so. A call or a text message from the number, or an email from the address, proves nothing.
- Ask a friend of the owner, or someone in the same community, to copy the account ID from the owner's profile. The server does not hold phone numbers and email addresses in the clear, so you cannot look an account up by them.
- If a number has a new owner who cannot sign in and asks you to remove the passphrase, do not: that would hand them the account of the one who had the number before. Ask them to register another way.
- If you cannot make sure, do not remove it.

Afterwards the owner should sign in at once and set a new passphrase.

### Someone asks for their data {#own-data}

They can save it in the app, so there is nothing for you to do: under “Me”, “Private chats and privacy”, then “What the server has about you”. The help page says [what is in the file](/en/help#your-data). That also works while the account is suspended, but no longer once it is deactivated.

The console has no button for this, because the file says who someone chats with and which communities they are in, and the console does not show you that. If someone writes to you and asks for their data, point them to the app as well. Being able to sign in proves that the account is theirs; from an email it is hard to tell who wrote it.

### Handling reports and suspending accounts {#reports}

When somebody reports a community in the app, or harassment in a direct message, the report appears on the console's page Reports. Some come from your own users. Others are about a community or an account on your server and come from people on other servers, whose server hands them over: those say which server that is, but not who reported. With a private chat you can still tell, because only two people are in it; do not let the reported account learn it from you. A report about one member or one message in a community does not come here; it goes to that community's owner and admins. How you hear of new ones is under [Hearing of new reports](#report-emails).

Every piece of evidence shows what checking it found:

- “Confirmed”: your server has this message, from this sender and with this content. That works for end-to-end encrypted messages too; the reporter's app hands over the keys of the reported messages only.
- “The check failed”: the reason follows, for example that the message was deleted before the report. “Not on the server”: most often its retention is over. Neither means that the reporter is lying, but do not act on these alone.
- “other.example says: Confirmed (not checked by this server)”: your server no longer has the message, so all you have is the word of the server that handed the report over. It may side with its own user, so take this as a lead, too.
- “Not verified (only on the reporter's phone)”: no server can check it. The message went straight from phone to phone; or its retention is over, and the server has deleted it; or the reporter's phone has no key for it. What you see is what that phone has kept, so take it as a lead.

A report on a community first says which one it is: its name, its owner, how many are in it, and whether it is being closed or blocked already. Then look at “Reports about it” and “What was done to it before”: with “Show” you see whether this is the first time. The buttons after “Deal with” open that community, the account that sent the messages or the other server, so there is no ID to copy. When you are done there, your browser's back button returns to this report.

The details also have the names that the reported account and the senders of the messages go by now. “Show the picture” shows theirs, and the page Governance log records every look. That is the place to check when somebody is said to pose as another, or to have a picture that breaks the rules. Anybody can take any name and change it at any time, so go by the account ID next to it. If they changed theirs after the report arrived, or after they sent the message, the earlier ones are next to “Back then”, the picture too. The same goes for the name, the description and the picture of a reported community.

If you are not sure how to deal with a report, open the line above the evidence that says “what to look at, what to do”. For the reason that the reporter chose, it says what to look for, how to deal with a minor case and with a bad one, and what is left to you when the other side is on another server. That is advice: in the end, go by your own rules and the law where you are.

This is what you can do:

| About | On the page | What |
| --- | --- | --- |
| An account on your server | Accounts | Suspend it first: it can still sign in, read, leave communities and delete its own messages, but not write, join or invite, and you can restore it at any time. Only after the appeal period can you deactivate it, which cannot be undone. If it still owns communities, which the page lists below the account, close them first and wait until they are dissolved |
| A community created on your server | Communities | Close it. First it is frozen for 7 days: nobody can write, join or change its settings any more, but its members still see what is there. During these days you can take that back, and everything is as it was. After them it is dissolved: its channels are deleted with their messages and files, which cannot be undone |
| A message in a community created on your server | Reports | Delete it, which cannot be undone. This works only for messages that came with the report and are “Confirmed”: look at the content first, then choose “Delete reported messages”. The report keeps its copy |
| A community created on another server | Communities | Block it: your users leave and cannot join again. You can unblock it, but those who left do not come back by themselves |
| A file | Files | Quarantine it: your server no longer hands it out, until you release it. What your users uploaded you can also delete, which cannot be undone |
| A whole server | Blocked servers | See [Blocking servers, and other Matrix servers](#blocking) |

The console's page Overview lists the communities that are being closed and when they will be dissolved. If you see one there that you did not close, take that back at once on the page Communities, then look up on the page Governance log who closed it. When you close a community, you can choose a reason and write a few words to its owner. Nobody else gets to know them, and you can still change them in that list. The number of days is the setting `governance.closure_days`, 3 at least. When nobody must see a file in the community any longer, do not wait for the end: quarantine it on the page Files.

Messages that do not belong in a community are for its owner and admins to delete. When they do not, or wrote them themselves, you can. A message that is not encrypted becomes “The operator of a server deleted a message” on every phone, and the pictures and files in it are deleted too. An end-to-end encrypted one stays on the phones that have it already, with a line below it that says you deleted it, and never reaches those that do not. When somebody writes to you to have a message deleted, open the community in your own app, report it together with that message, and then delete it in the console. You cannot see what is said in an encrypted community that you are not in, so ask somebody who can to report it.

While an account is suspended, its app sends nothing in private chats. A modified app can ignore that, though, and go on in the chats it already has: those messages go straight from phone to phone, past your server, so you cannot stop them. Ask the person who is harassed to block the account in the app, which works at once. After you deactivate the account, it cannot send them either.

Only its own server can suspend an account on another server. Unless the reporter chose not to pass the report on, that server has it already; if it does nothing, what you can do is block it.

When you are done, write the outcome on the report. It stays on your server, and no other server is told. If one of your users made the report, the app tells them under “Notices” that it was dealt with, and “Reports to operators” under “Me” shows whether action was taken. It shows neither what was done nor your note, and if you choose “The report is false or an abuse of reports”, they see the same as with “Nothing wrong was found”. The content and the files of a resolved report, who made it and what they wrote are kept for another 90 days and then deleted, so save elsewhere before then what you need as evidence. With a report about a private chat, which chat it was goes too, because that would tell who reported; so do not name the reporter in your note either. A report that is still open is kept. The number of days is the setting `governance.report_retention_days`; a lower number also takes effect only after 7 days.

People who are not satisfied with the outcome, or have another question, are told by the app to ask you, with the number of the report, and how to reach you. The number starts with `r_`. Enter it at the top of the page Reports, and you have that report, even if you resolved it long ago. When somebody does not give the number, look through the list, by the time and by what the report is about.

When you suspend an account, close a community or delete a message, you can choose a reason and write a few words to whoever it is about. If you do not know how to put it, choose the language that they speak after “Words to begin with”, which has some in Chinese and in English, and replace what is in brackets with your own words: what it was, and what has to happen for it to be undone. You cannot go on before all of it is replaced. Do not say who reported it, or anything that gives them away. With “Harm to minors”, the reason is enough.

People whose account is suspended see in the app since when, the reason that you chose, what you wrote to them, and until when they can appeal. If you gave no reason, the app says that, too. It asks them to appeal to whoever runs this server, and shows the contact that you left in the console, see [How users reach you](#contact). If you left none, say in what you write to them how to reach you. The appeal period starts with the suspension and is 30 days by default and 7 at least, the setting `governance.appeal_period_days`; a change is only for later suspensions. While they are suspended, owners can neither hand over nor dissolve their communities, so if they want to delete their account, they will ask you to close those first. If a suspension was a mistake, restore the account on the page Accounts.

The owner of a community that is being closed taps the notice above its channels and sees since when, the reason that you chose, and what you wrote. The app asks them, too, to appeal to you, and shows your contact. They can do so until the moment when it is dissolved, and are asked not to dissolve it themselves before then. Answer them while there is still time.

People whose message you deleted tap it in the app and see when you did, the reason that you chose, and what you wrote. The same goes for a group file that they uploaded. The app shows your contact here, too, and says that what is deleted cannot be brought back, but can be sent again if the appeal succeeds. When their account is on another server, they see none of this: the app only asks them to turn to you, and cannot say how.

Look first at the reports that give “Harm to minors” as the reason. When there are any, the page Overview says how many, and “Open” there lists only them. On the page Reports you can choose the reason yourself. Once you have confirmed one, quarantine the file on the page Files before you turn to the account and the community. Do not download such pictures and do not show them to anybody: in many places that alone is against the law. Many countries require operators to report them to the police or to a designated body, so find out what applies to you before you decide whether to keep the file as evidence or to delete it.

What you must act on, how quickly, and whether you must report it to somebody depends on the law where your server is.

### Hearing of new reports {#report-emails}

Nobody keeps the console open all day. If you have set a mail server and leave an address, the server writes to you when there are new reports:

```sh
sudo usir-admin upgrade --operator-email you@example.org
```

It writes once a day at most, and not at all when nothing new has come in. The email only says how many reports are waiting and on which day the oldest came in. A new report about harm to minors does not wait for the next day: the subject then says that it is urgent, and the email how many such reports there are. Email is not encrypted, so it does not say who was reported or by whom, nor what the reports contain. There is no link in it to follow, either. Anybody can send an email in your server's name, and one that asks you to sign in through a link is not from your server. To stop these emails, run this; those about security updates still come:

```sh
usir-admin config set governance.report_emails=false
```

**Without a mail server there are no emails, so look for yourself:** open the console's page Overview once a day; it says how many reports are waiting. Even with the emails, look every few days, as one may have ended up in the spam folder.

### Disk, backups and certificates {#condition}

When the disk is full, the database stops and nobody can use the server any more. When the backup fails every night, you find out on the day you need one. When the certificate is not renewed, nobody's app can connect from the day it expires. So the server looks at these three every hour. The console's page Overview says how they are, and puts what needs you at the top, with what to run on the server. If you left an address, you also get an email, and again every week about what still needs you:

- The disk is filling up: less than 15% of it is left, and less than 20 GB. Once the old backups are copied to another machine, you can delete them. If files and messages take up the space, get a larger disk, or lower the storage limits and shorten how long things are kept in the console. With less than 2 GB left, your people can no longer open pictures and files from other servers that yours has not fetched yet.
- `/opt/usir/bin/backup` has not made a backup for 3 days, or never since the installation. For how to make one every day, see [Backups](#backup).
- Backups are being made, but for 3 days none has got to the [cloud storage](#backup-copies). Only if you have set one up.
- A certificate was not renewed when it should have been. Usually it renews itself. Run the [self-check](#selfcheck); it says why not. Often the A record of the domain has changed, or the firewall does not let TCP 80 and 443 through. When you have fixed it, run `docker compose restart ingress` in `/opt/usir` to try again at once; otherwise it can take up to six hours.

If you back up in another way, such as with snapshots of your provider, the first command stops the reminders about backups. The second stops all of these emails, and those of the next sections too:

```sh
usir-admin config set governance.backup_days=0
usir-admin config set governance.condition_emails=false
```

No server can tell by itself that its clock is wrong; that takes another clock. When you open the page Overview, it compares the server's with that of your computer. If they are more than 5 minutes apart, the page says so, and how to have the server set its clock by itself.

### When no codes go out {#codes}

To sign in with an email address on a new phone, people need a code. When none go out, they cannot sign in and nobody new can sign up, while everything else on the server goes on as usual. So while nobody asks for a code, the server tries once an hour whether it can sign in to the mail server; it sends nothing. After three failures in a row the console's page Overview says so at the top, and so does the log; how it is at any other time is on that page under Codes. The server cannot write to you about this, so open the console every few days.

Run the [self-check](#selfcheck). It tries again at once and says which it is:

- The mail server cannot be reached. With `TimeoutError` in brackets, often the provider of your server blocks the ports for sending email unless you ask; some block 25, 465 and 587. Ask them to open one, or use `--smtp-port` to change to another port of your mail service, such as 2525. With anything else there, look at `--smtp-host` and `--smtp-port`; port 465 also needs `--smtp-security tls`.
- The mail server does not let yours sign in. Often the password is wrong or has expired. Write the new one to a file and run this:

```sh
sudo usir-admin upgrade --smtp-password-file /root/smtp-password
```

Then send an email to an address of your own to see that it works:

```sh
usir-admin test-email you@example.org
```

It goes the same way as the codes. When one person says that no codes arrive while others get theirs, try it like this, too: send one to an address of your own with the same email provider, and see whether it ends up among the spam.

### When nobody can sign in with Google or Apple {#accounts-elsewhere}

If you allow these accounts, the server checks each sign-in with keys that Google and Apple publish, and fetches them every hour. When it cannot, those that it got before serve for 24 hours at most. After that, people cannot sign in with such an account on a new phone, and nobody new can sign up with one. After three failures in a row the console's page Overview says at the top which of the two it is and how long the keys still serve, and if you left an address, you also get an email. How it is at any other time is on that page under Sign-in with Google and Apple.

They may have a fault there that is over in an hour or two. If it lasts, usually the network that the server is in does not reach them, or the firewall does not let `www.googleapis.com` and `appleid.apple.com` through. When you have fixed it, run the [self-check](#selfcheck), which connects again at once.

If they stay out of reach, turn this kind of sign-in off, so that nobody tries in vain. People who have signed up with it stay signed in on the phone they use, but cannot change phones or delete their account until it is on again. This is for Google; for Apple, use `--apple-client-ids`:

```sh
sudo usir-admin upgrade --google-client-ids ""
```

### When no notifications reach the phones {#reminders}

While the app is not open, your server asks the push gateway to wake the phone for a new message, and the gateway asks Apple, Google or the push service that the phone has chosen. When one of these steps fails, everybody with that kind of phone sees new messages only once they open the app, while all else on the server works. When nothing has gone out to one kind of phone for a day, the console's page Overview says at the top which kind it is, since when, and what the push gateway answers, and if you left an address, you also get an email. How it is at any other time is on that page under Notifications on the phones.

If it says that your server cannot reach the push gateway, or that something else answers there, usually the network that the server is in does not reach the gateway, or the firewall does not let outgoing TCP 443 through. It may also be a fault there. To tell which, open that domain in the browser of your own computer: if that cannot connect either, the fault is there, while a page that says `M_UNRECOGNIZED` or 404 counts as connected. If it says anything else, there is nothing to change on your server, and the project team has to put it right.

Until then, you can tell everybody on the console's page Announcements that they have to open the app to see new messages. On Android, they can also open “Notifications” under “Me” and choose “The app stays connected”, which does without the push gateway.

### When other servers, the relay or the directory are out of reach {#connections}

When one of these is cut off, the people of this server still chat with each other as ever, so it easily goes unnoticed. The console's page Overview says under Connections how each of them is. When one stays cut off, the top of that page says so, and if you left an address, you also get an email.

**Other servers.** You hear of it when nothing has arrived at any other server for a day: people there do not see what is written here, and people here cannot join communities there. Usually the network that the server is in lets nothing out, the firewall does not let outgoing TCP 443 and 8448 through, or names cannot be resolved; if your server has to do with one or two others only, they may also have stopped themselves. The [self-check](#selfcheck) tells which it is, for it tries to reach a few places outside. When you have fixed it, the server tries all of them again within an hour, and what waits is sent by itself; if you do not want to wait, press “Try again now” on that page. If your messages arrive at others and only one or two servers cannot be reached, these have probably stopped themselves. Once they are back, the messages are sent by themselves.

**The relay.** Private chats go through it when two phones cannot connect directly, or when one side has turned on “Hide IP”. You hear of it when it does not answer for an hour, and also when it works but does not report how much it relays; then the daily limit of each account has no effect. The self-check says which it is. Start the relay and its statistics again. Private chats that go through it are cut off, and the phones connect again by themselves:

```sh
sudo docker compose -f /opt/usir/compose.yaml restart turn-stats turn
```

**The community directory.** Only if you have set `--directory-url`. Without it nobody can find public communities by searching in the app, and what a listed community on this server changes does not get to the directory; links, QR codes and invitations work as usual. They may have a fault there that is over soon, so you hear of it only after a day. How to tell on which side it is, see the push gateway in the section above. If you do not want a directory any more, turn it off:

```sh
sudo usir-admin upgrade --directory-url ""
```

### Blocking servers, and other Matrix servers {#blocking}

Enter a server name on the console's page Blocked servers, or `*.` followed by a domain (every server below it). It takes effect at once:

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

It also runs at the end of every installation. It checks the certificate, the client and federation APIs, the web console, the relay and its traffic limit, makes sure that the services meant only for the server itself cannot be reached on its other addresses, and makes sure that no address of anyone connecting is left in the database or the logs. It also looks on GitHub once for a newer version, asks the community directory once if one is set, and signs in to the mail server once if there is one, without sending anything; when one of these does not work it only says so, and that does not count as a failure. Otherwise it connects only to the server itself, so once it is installed, connect with a phone, or open `https://<server name>/_matrix/client/versions` from another machine, to make sure the firewall and DNS are right.

## Upgrading {#upgrade}

```sh
sudo usir-admin upgrade
```

It downloads the newest version, rebuilds the images, rewrites the configuration and restarts the services; data and keys stay, and the server is away for less than a minute.

::: server-release
Do not download the installer again to upgrade. The one that set up the server stays there and carries the public keys of the U社 project: it does not install a version whose signature is wrong. A script that you download anew may have been replaced, together with the keys in it.
:::

The same command changes options: write them after it. If there is a newer version, it is installed as well.

When the version changes, it first makes a backup in `/opt/usir/backups/before-upgrade/`, where the newest two are kept, until a later backup finds them 29 days old and deletes them. If that fails, for example because the disk is too small, it stops without upgrading and the server keeps running; if you have just made a backup yourself, add `--no-backup`. If the services do not start after the upgrade, or a check fails, the installer ends by printing the commands that take you back to the version before.

::: server-release
### A server that cannot reach GitHub {#without-github}

On a computer that can, download two files into one directory and keep their names:

- the signed manifest, `https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/signed-release.json`: the number of the release is its `release`;
- the package, `https://github.com/wmqfl861/usir/releases/download/server-v<number>/usir-server-<number>.tar.gz`.

Copy the directory to the server and point `--from` at it:

```sh
sudo usir-admin upgrade --from /root/usir-release
```

The signature and the package are checked all the same, and nothing is installed if they are wrong, so it does not matter through whose hands the files went. The first installation can do this, too: [check the script first](#verify), then add `--from` to its command. Nothing else comes from GitHub. The images are still downloaded from Docker Hub and npm, which the server has to reach.
:::

### Hearing of new versions {#updates}

Nobody knows that you run a server, so nobody can write to you about it. The server looks for itself instead: once a day it reads the number of the newest version from GitHub and compares it with its own. The request says nothing about your server; GitHub sees only its IP address. The server never upgrades by itself, it only tells you:

- The console's page Overview shows which version is installed and whether there is a newer one. While a security update is missing, every page of the console says so, and how to upgrade.
- If you left an address with `--operator-email`, you get one email for each security update. Without a mail server there is none.
- The check of the server has a line about it, and while a security update is missing, the log has a warning every day.

You may not open the console every day, so set up a mail server and leave an address that you read; the server also writes there when there are [new reports](#report-emails) or the [disk is filling up](#condition):

```sh
sudo usir-admin upgrade --operator-email you@example.org
```

When you leave an address, or change anything about email, the installer sends one email there at the end to try it. If it has not arrived after a few minutes, look among the spam. If it is there, the codes will end up there, too: add the SPF and DKIM records that your mail service asks for to the DNS of the domain in `--mail-from`. If it is not among the spam either, there is probably a typo in the address. Nothing else shows that: what the server has to tell you would go to somebody else. Run the command above with the right address, and it sends another. To try it again at any other time:

```sh
usir-admin test-email
```

**Install security updates the same day.** Once a fix is public, so is the hole it closes, and others will try it on servers that have not been upgraded. What each version changes is at `https://github.com/wmqfl861/usir/blob/main/server/deploy/RELEASES.md`, in Chinese.

If you do not want the server to look, run `sudo usir-admin upgrade --update-check no` and keep an eye on new versions yourself. The same goes when the server cannot reach `raw.githubusercontent.com`: the console and the check of the server say so.

## Backups {#backup}

```sh
sudo /opt/usir/bin/backup
sudo /opt/usir/bin/backup --to /mnt/backup --keep 7
```

The server keeps running. Each run makes one encrypted file with everything needed to restore the server: the database, uploaded files, settings, certificates, and all keys except the one described below. Without options it goes to `/opt/usir/backups`; `--to` names another directory, and `--keep 7` keeps only the newest 7. A backup that stays on this machine is lost with it, so copy it to another one, or [store it in the cloud](#backup-copies).

**Right after installing, store a copy of the backup key somewhere else**, in a password manager for example. It is `/opt/usir/secrets/backup_key`; it is not in the backups, and nobody can open them without it. Anyone who has both a backup and this key can read everything on the server, so keep the two apart.

To back up every day, run this with the time that suits you. The backups go to `/opt/usir/backups`, and the newest 7 are kept:

```sh
sudo usir-admin upgrade --backup-daily 03:30
```

The time is in the server's time zone, which `timedatectl` shows. On many cloud servers it is UTC.

### Storing them in the cloud {#backup-copies}

The server can store each backup in `/opt/usir/backups` in the cloud as well, where it is still there when the server is lost. Any provider will do that speaks S3, the protocol that Amazon started and most others have. Create a private bucket there, and a key for that bucket alone that may list, write and delete. Better not at the company that you rent the server from.

Each provider writes the address of a bucket its own way. Put the bucket's name for `BUCKET`, the region that it is in for `REGION`, and the ID of your account for `ACCOUNT`:

| Provider | The bucket's address |
| --- | --- |
| Amazon S3 | `https://BUCKET.s3.REGION.amazonaws.com` |
| Cloudflare R2 | `https://ACCOUNT.r2.cloudflarestorage.com/BUCKET` |
| Backblaze B2 | `https://BUCKET.s3.REGION.backblazeb2.com` |
| Hetzner | `https://BUCKET.REGION.your-objectstorage.com` |
| Alibaba Cloud OSS | `https://BUCKET.s3.oss-REGION.aliyuncs.com`; with `-internal` after the region if your server is there too, in the same region. For buckets in mainland China, accounts opened since 20 March 2025 can use only that, or a domain of their own that points at the bucket |
| Tencent Cloud COS | `https://BUCKET.cos.REGION.myqcloud.com`; the bucket's name includes the digits at its end |

Save the key itself (the secret access key) in a file on the server, then run:

```sh
sudo usir-admin upgrade --backup-copy-url https://my-backups.s3.eu-central-1.amazonaws.com \
  --backup-copy-key-id <key ID> --backup-copy-secret-file <file with the key>
```

The self-check tries it at once. If it does not work, it says why; when you have fixed it, try again with `sudo /opt/usir/bin/backup --copy-check`. There, too, only the newest 7 are kept. The provider cannot open the backups. It sees their names, sizes and times, and the address of your server. The backup key is not stored there, so you still have to keep a copy of it somewhere else.

Whoever gets into your server also has this key. So that they cannot delete the backups there, turn on one of these two at the provider:

- Versioning, with a key that may not delete old versions or change the bucket's settings. Cloudflare R2 has no versioning, and at Hetzner a key can delete old versions, too, unless you restrict it: use the other one there.
- A lock of 14 days. Where there are two kinds, take “compliance”: whoever has the permission can lift “governance” early. At Hetzner, turn it on when you create the bucket.

If the bucket keeps old versions, also add a rule that deletes them after 14 days. Without it, the backups that were deleted stay, and you keep paying for them. That is so with versioning, with the lock at Amazon and Hetzner, and in every bucket at Backblaze B2.

### Restoring from a backup {#restore}

When the server is broken, when you move to another machine, or to go back to a backup: point the domain at the new machine, download the installer as described under [Installing](#install), and run:

```sh
sudo bash install.sh --restore <backup file> --backup-key <backup key>
```

If the backup is in the cloud, first download it from the provider's website. If it is too large for that, create a temporary download link there and run `curl -fo <backup file> '<link>'` on the new machine.

The server name and the settings come from the backup, and the server name cannot be changed. The installer restores only into an empty installation directory: on the same machine, first run `docker compose down` in `/opt/usir`, then rename that directory.

What you get is the server as it was when the backup was made; everything after that is gone. Later messages, files and new accounts are missing; devices that signed in later have to sign in again, and devices that signed out later count as signed in again; later changes of an identity key, deleted accounts and suspensions are back to what they were. So use the newest backup, and afterwards ask your users to check which devices are signed in. If someone lost a phone after the backup, or you cannot tell, add `--logout-all` to the command, and every device has to sign in again.

Afterwards, look at the console's page Overview. For the communities that were being closed when the backup was made, and for the shorter retention times that had not taken effect yet, the days are counted again from the restore. If one of them is something that you had already taken back since the backup, and it is still there after a few minutes, take it back once more. Otherwise the community is dissolved, or the content deleted, when the days are over. A community that you closed after the backup has to be closed again.

Whatever else you did in the console after the backup has to be done again too: accounts that you suspended can write again, servers that you blocked can connect again, files that you quarantined or deleted can be opened again, and messages that you deleted can be read again.

The daily backup moves with the server, and so does storing it in the cloud: on another machine there is nothing to set up again. If the old server is still in use and you only want to try a restore somewhere else, add `--backup-daily "" --backup-copy-url ""` to the command. Otherwise both store their backups in the same bucket, and each deletes those of the other as old ones.

### The database or a backup got into other hands {#leak}

If it is only a backup and not its key, there is nothing to do: nobody can open it without the key. If it is an unencrypted copy of the database, take steps 1, 2, 4 and 5. If it is a backup together with its key, the server's disk or a snapshot of it, or if someone who ran the server no longer does, take all five:

1. Make every device sign in again: run `sudo /opt/usir/bin/logout-all`. It says how many devices there are and goes on only after you type the server name. The database holds the access token of every device, and whoever has one can act as that device: change the profile, send messages that are not encrypted, manage communities. Everyone signs in once more the usual way. On the phone they used before, the old encrypted messages on the server can be read as before. On another phone, as always, they can be read only after verifying with the recovery key, the recovery password or the identity backup. Whoever no longer receives the codes cannot sign in, and that account is lost. Ask everyone not to uninstall the app, because their messages and their encryption keys are still on the phone. The console needs a new sign-in link, too.
2. Revoke the invite codes that still work, because the database holds them in the clear: `usir-admin invite list` lists them all and `usir-admin invite revoke <code>` revokes one. Then send new ones to the people you want to invite.
3. Replace the server's keys: run `sudo usir-admin upgrade --new-secrets`, which also installs a newer version if there is one. From then on only the new key opens new backups, so store a copy of it elsewhere at once. The password of the mail server and the key of the cloud storage come from someone else: have them revoked there, then give the same command the new ones with `--smtp-password-file`, `--backup-copy-key-id` and `--backup-copy-secret-file`.
4. Make a new backup and delete the old ones you do not need. If you ever have to restore an old one, add `--logout-all` to the command, and `--new-secrets` as well if you replaced the keys.
5. Tell your users what may have been seen: which accounts there are, their profiles, who is in which community, who has a direct chat with whom and when they wrote, the messages in communities that anyone can join, and the answers in requests to join (gone a day after a request is settled). What was written in direct chats, and in communities that need approval or an invitation, cannot be read, except where a recovery password is too simple: the key backup it locks is in the database too, and passwords can be tried one by one. If the server's keys are gone as well, phone numbers and email addresses that are easy to guess can be found by trying, and login passphrases can be tried slowly, so everyone who has a passphrase should change it, and change it wherever else they use it. In many places the law also requires telling the authorities soon; follow the rules where you are.

If someone got into the server itself, do not use that machine any more, because the programs on it may have been changed. Set up a new one and restore a backup from before it happened, with `--logout-all --new-secrets` added to the command, then take steps 2, 4 and 5.

## Uninstalling {#uninstall}

```sh
cd /opt/usir && docker compose down -v
```

If you set up a daily backup, also run `sudo systemctl disable --now usir-backup.timer && sudo rm /etc/systemd/system/usir-backup.*`. Then delete `/opt/usir`, `/usr/local/bin/usir-admin` and `/etc/sysctl.d/60-usir.conf` (after a restart the machine sends data the way it did before). The images still take about 2 GB; if nothing else on the machine uses Docker, `docker system prune -a` removes them. Make a [backup](#backup) first and store it and the backup key elsewhere: without one, the accounts and communities on the server cannot be brought back.

## No IP addresses kept {#ip}

By default the server software writes no address of anyone connecting into records it keeps: the ingress proxy keeps no access log, the program on port 443 logs no connections, Synapse records only the server's own address, the relay keeps no log, and rate limits use addresses only briefly, in memory. The relay's traffic counts are kept only in memory, only on the server itself, and hold only credential user names and byte counts; when the module cuts the sessions of an account over its limit, the session list it reads holds phone addresses, of which it takes only the session numbers and user names, and it keeps nothing. Whoever owns the server can still see the addresses of those connecting on their own machine.

## Not there yet {#not-yet}

- Notifications: self-hosted servers send them through the push gateway run by the project team, so you do not need your own; that gateway is still being set up.
- The community directory: the one run by the project team is not online yet. Until it is, people on a self-hosted server can neither search for communities nor list their own; they invite others with links and QR codes.
- The relay cannot be reached over TLS yet. Some networks check whether port 443 carries TLS; phones there cannot reach the relay when they get no direct connection. What goes through the relay is end-to-end encrypted all the same.
- Nobody has tried it on a server in mainland China yet.
