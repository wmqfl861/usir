# Privacy policy

This is the privacy policy of U社. It says which of your data the U社 app, the official server, the community directory, the push gateway and this website use, what for, who can see it, how long it is kept and how to delete it.

In force from {{privacy_in_force}}.

## In short {#summary}

- Private chats, and communities that people join by approval or by invitation, are end-to-end encrypted: only the phones of the people in them can read what is said, and the operators of the servers cannot. Communities that anybody can join are not encrypted, and operators can read them.
- Even so, a server knows who is in touch with whom and when, and who is in which communities.
- You can sign up without giving any personal information, with a key identity. If you sign up with an email address, a phone number, or a Google or Apple account, the server does not keep it as it is.
- There are no ads, no third-party analytics and no third-party crash reports. We do not sell your data.
- When messages expire, the server deletes them. On the official server, those in private chats stay for 3 days and those in channels for 90 days by default. What is on your phone stays.
- You can delete your account at any time.

## Who is responsible {#controller}

Responsible for the U社 app, the official server, the community directory, the push gateway and this website, and called “we” below: {{operator}}. For anything about privacy, write to the [contact](#contact) at the end.

- The country or region where we are: {{operator_place}}.
- The country or region where the official server is: {{server_place}}.

If you are in another country or region, your data goes there and is protected as this policy says.

Other people can run U社 servers too. The operator of the server that your account is on is responsible for your data, and may do things differently. Where it says “a server” below, it means every U社 server as it comes; where it says “the official server”, it means only the one that we run.

## The data we use {#data}

| What | What for | How long |
| --- | --- | --- |
| An email address, a phone number, or a Google or Apple account, whichever you signed up with. A key identity needs none | To find your account when you sign in. The server keeps only a hash made with a key, not the thing itself | Until you delete your account |
| Your account ID, your name and your picture. You can leave out the name and the picture | So that others find you and know you | The name and the picture until you change or remove them or delete your account, the file of the picture for one more day at most. The account ID stays, so that nobody can sign up with it again |
| The phones that are signed in: an ID, whether it is an Android phone or an iPhone, when it was last used, and its push token | To sign in and to notify you, and so that you know it in “Logged-in devices” | Until it is signed out. The time of last use for one more day at most |
| The communities you are in, and with whom you have private chats | To deliver messages | See [How long messages are kept](#retention) |
| What you muted, and in which communities you go by another name and picture | To do as you set it, also on your next phone | Until you change it or delete your account |
| The messages, pictures, voice messages and files that you send. If they are end-to-end encrypted, the server has only ciphertext | To deliver them | See [How long messages are kept](#retention) |
| Your answer when you apply to join a community | For the owner and the admins, who decide | Until the application is over, see [The answer in an application](#answers) |
| The reports that you send | To deal with what breaks the rules | 90 days after they are dealt with, see [Who gets a report](#reports) |
| A login passphrase, if you set one | So that nobody can sign in with only a code sent to you. The server keeps only a hash of it, and how often and when last somebody got it wrong | Until you turn it off or delete your account |
| How much data went through the relay each day | For the daily limit of each account | 3 days |
| Your IP address | To send data back to your phone, and to limit how many requests come from one address | Only in memory, never in records that are kept |
| Your letters to us: your email address and what you wrote. The company that handles our email can see them too | To answer you, for example when you [appeal](/en/appeals#appeal) | 90 days after the matter is closed, unless the law asks for longer |

We do not collect anything that is not in this policy, such as where you are, your address book, which apps you have, or what you tap in the app.

Other users do not see your email address or phone number. The server does not have them as they are, so we never write to you first by email or text message; what we have to say is in the app and on the page [Announcements](/en/announcements). An operator who already has an email address or a phone number can work out whether it was used to sign up.

### On what basis {#basis}

The law of the European Union and of some other places asks us to say on what basis we use these data:

- **To give you the service that you asked for,** as the [rules of use](/en/rules) promise it: your account and signing in, delivering messages, notifications, keeping the encrypted backup of your keys, remembering your settings.
- **For our legitimate interests and those of other users:** keeping out abuse, dealing with reports, appeals and other letters, logs, backups of the server, and the 90 days that are added after a private chat was deleted. You can object to this; write to us and tell us why.
- **Because the law requires it:** to keep, hand over or report some data as the law says.

We do not use your data to work out what kind of person you are, and no program decides by itself to ban an account.

### IP addresses {#ip}

A server has to know your IP address to send data back to you, so you cannot hide it from the server that you connect to. As it comes, the server software does not write IP addresses into records that are kept, and does not show them in the console; to limit how many requests come from one address, it uses them for a short time, in memory only. The owner of a server can still find out on their own machine who connects to it.

### Logs and backups {#logs}

- Logs contain no messages, keys, tokens, IP addresses, phone numbers or email addresses. They may contain account IDs and the IDs of rooms. When they are full, the oldest entries go first.
- Backups of a server are encrypted. What you delete is still in the backups that were made before, until those are deleted too. Backups of the official server are kept for 30 days at most.

### How the data is protected {#security}

- On the way: the app and the servers use HTTPS, and so do the servers among themselves. What goes directly between two phones is encrypted too.
- On your phone: your chats are in an encrypted file, and the phone's system keeps the key. They do not go into iCloud or Google backups.
- Before you send a picture, or choose one to go by: the app takes out where, when and with which phone it was taken, also when you send the original. It cannot do that for videos, nor for photos that it cannot read, and says so before you send them.
- On the server: of the email addresses and phone numbers that people signed up with, there are only hashes. What was reported and the backups of the server are stored encrypted. Operators sign in to the console with a link that works once, and every step they take there is recorded.

### Checks against robots {#robots}

Before you sign up or ask for a code, the app works out a puzzle by itself, without any third party. The operator of a server can use the check of another company instead, which then gets your IP address. The official server uses none.

## What servers can see {#server}

| What | Who can read it |
| --- | --- |
| Private chats | Only the phones of the two of you |
| Communities that people join by approval or by invitation: the messages in channels, the group files and the announcements | Only the phones of the members |
| Communities that anybody can join | The members, the server of the community, and the server of each member's account |

What is end-to-end encrypted cannot be read by the operator of any server, no matter whether it goes through servers or directly between two phones. Your choice of a server decides who holds the ciphertext and who knows with whom you are in touch. It does not decide who can read what you say.

Even with end-to-end encryption, the operators of the servers can still see:

- accounts, with their names and pictures;
- the names, descriptions, pictures, member lists and permissions of communities and channels;
- the answers that people give when they apply to join a community. They are not encrypted, and until the application is over the servers of all members can see them, see [The answer in an application](#answers);
- the reasons that the owner and the admins give when they remove, turn down or ban somebody;
- whether you are online;
- when messages are sent and received, and from which IP address;
- whose picture you looked at, and that of which community. If it is not on your phone yet, the app gets it from your server when it is to show, and then keeps it there. If the picture is on another server, that one only sees which server asks for it. The app does not get the picture of a community that you are invited to before you accept;
- how large each picture, voice message and file is that goes through a server, who sent it where and when, and who fetched it when. In a private chat that includes what the app began to send through the server before the two phones were connected directly. The app does not tell the server what it is called or what kind of file it is.

There are no read receipts and no “typing” notices in the first version, so servers cannot see those either.

The app's settings are only on your phone. Just these are kept unencrypted on the server of your account, where its operator can see them, because the server has to act on them or because they come with you to a new phone:

- whom you blocked. The server goes by this list and no longer sends their messages and invitations to your phone. They cannot see the list, and neither can their servers;
- which chats and communities you muted, and whether you turned off the reminders of “Ask them to come online”;
- which phone gets your notifications;
- in which communities you go by another name and picture.

Another name and picture in a community only looks different. By technical means the people in it can find out your account ID, and with it your usual name and picture. To keep things apart for good, create another account. The usual name and picture of a key identity are empty to begin with.

## What operators of servers can do {#operators}

Whoever runs a server can do these things technically, whether they should or not:

- **Manage communities.** The operator of a community's server can change the community. The app says “Done by the operator of the server”.
- **Act in the name of the owner or an admin.** What the owner and the admins do is signed for them by the servers of their accounts. The operators of those servers can act in their names, and the app cannot tell the difference.
- **Put a new account into an encrypted community.** Both of the ways above allow it. That account can read what is said from then on, but nothing from before, unless an admin taps to hand it over. It shows in the list of members.
- **Swap somebody's phone when they are let in.** When somebody is approved or invited into an encrypted community, the operator of their server, or of the server of the admin who lets them in, can put a phone of their own in its place and get the history that is handed over: the earlier announcements and group files, and the chat messages that have not expired (no chat messages if the owner turned the history off). The list of members still shows the right person, and nothing gives it away. If the admin has verified them in person, has confirmed them, or has a private chat with them on that phone, the app asks first. If they use a key identity, the app checks the proof that they signed themselves, and hands over nothing if it does not match.
- **Put a third account into a private chat.** The app gives it no keys, shows nothing that it sends, and warns you both in the chat.
- **Add a new phone to your account.** It has to be confirmed by your old phone or with your recovery key before it can read anything encrypted. The app sends no keys to a phone that has not been confirmed.
- **Deal with reports and abuse.** Operators can suspend and deactivate accounts, close communities, look at, quarantine and delete files, block other servers, and delete reported messages from the communities on their server. Of a file that is end-to-end encrypted and was not reported they see only ciphertext; files in communities that anybody can join, and all profile pictures, they can see. When they delete a message, the app says that the operator of a server did; for where it can still be, see [Taking back or deleting a message](#deleted-messages).

Each of these steps goes into the server's moderation log: when, by whom, on which account, community, report or file, the note that the operator wrote and, for a suspended account, a community that is being closed or a deleted message, what its owner or sender was told. Looking at what was reported and looking at a file count too. Only the operators of that server can see the log. It is kept for good, and your account ID stays in it after you delete your account.

## Being online, direct connections and “Hide IP” {#direct}

### Who knows whether you are online {#online}

Servers keep no list of who is online. To find out whether somebody is there, the app sends an encrypted question to their app, which answers only while it is open. The question goes through the servers of both: they cannot read it, but from the question and the answer they can work out whether you are online. The other person's app also learns that your app is open.

When a chat request comes in, the app first checks who sent it. The other server may learn from this that your phone is on, but not whether you have seen the request. There are ways without a request too: the Matrix protocol that U社 uses lets anybody take the one-time keys that a phone has put on its server, and see from when new ones appear when that phone is connected.

### The three ways a private message travels {#ways}

| How | Who knows that you are in touch | Where the message stays |
| --- | --- | --- |
| Directly between the two phones | Both servers, because they pass on what the phones need to connect, without being able to read it. The two of you can see each other's IP address | Only on the two phones |
| Through relays | Both servers, and the relay of each. A relay sees only the IP address on its own side, and when there is traffic | Only on the two phones. Relays keep nothing |
| Through the servers | Both servers | As ciphertext on both servers, until it expires |

Pictures, voice messages and files travel in the same ways. The app downloads those of up to 20 MB by itself, and the other person cannot tell whether you have looked at them. A larger one is only downloaded when you tap it, so the other person can tell when you did, and until then their app says that you have not downloaded it. When many come at once, the app downloads up to 200 MB by itself and the rest once you open the chat, which may tell the other person whether you have opened it. When you scroll back to a picture that neither your phone nor the server has any more, the app asks the other person's phone for it, and they can tell that you are looking at it.

### “Hide IP” {#hide-ip}

With this on, private chats go through the relay of your server. Only your own server sees your IP address. The other person and their server do not, and neither does the owner of a community, unless your account is on the owner's server. It cannot be turned on if your server has no relay.

You can turn it on for everybody or for one person. If it is on for one person only, others can still see your IP address when you connect to them directly.

### “Never through the server” {#never-server}

With this on, no server keeps your messages. These things still go through servers:

- signing in, and what the phones need to connect;
- the reminders of “Ask them to come online”;
- the note in a chat request: it is encrypted, but until the other person accepts, only the servers can pass it on. The app asks you before it sends one;
- the messages that you allow through: if the other person has not turned this on and cannot be reached, the app asks you about each message. One that you allow is treated like any other, and stays on both servers as ciphertext;
- receipts: when a message came through the servers, so does the receipt for it. It is encrypted, and is not kept as part of the chat.

If a direct connection fails, or with “Hide IP” on, messages also go through relays, which keep nothing. Messages in communities always go through the server of the community.

This setting only binds the official app. Somebody with a modified app can still store your messages on a server.

## Notifications {#push}

While the app is closed, notifications of new messages go through our push gateway, also for people on self-hosted servers. They say nothing about what a message says, who sent it or how many are unread. Your phone gets a signal, fetches the message itself and then shows it.

| Who passes it on | What they see | What they do not see |
| --- | --- | --- |
| Our push gateway | The IDs of the room and the message, the push token of the phone, which server it comes from, the time | Your account and your IP address |
| Apple, if you have an iPhone | The IDs of the room and the message, the push token that it gave the phone, the time, the phone's IP address. So it can tell which iPhones are in the same room | Which server it comes from |
| Google, or the UnifiedPush service that you chose, if you have an Android phone | Some ciphertext, its size and the time, the address that it gave the phone, the phone's IP address. If several phones always get something at the same moment, it can guess that they may be in the same room | The IDs of the room and the message, and which server it comes from |

- The push gateway writes no log and keeps nothing. You have our word for this; nobody outside can check it.
- The Android app contains no push component of Google and does not use Firebase, no matter whether it comes from the store or from this website.
- UnifiedPush goes through our gateway too, and only push services on our list work. The app tells you at once if yours is not on it.
- On Android the app can also stay connected by itself. Then it uses no push service and connects only to your server.
- The reminders of “Ask them to come online” say nothing about your messages either. They go through the servers and the phone's push service, and you can turn them off.

## Who gets a report {#reports}

Before you send a report, the app says who gets it and what they can see.

| What you report | Who gets it |
| --- | --- |
| A member of a community, or a message in it | The owner and the admins of the community. They can see that it comes from you. If the person you report is the owner or an admin, they do not get it. The report does not contain what the message says |
| A whole community | The operator of your server, and the operator of the community's server. If the community is in the public directory, we get it too |
| A private chat | The operator of your server, and the operator of the other person's server, who alone can suspend that account |

- **You can keep it from being passed on** to the server of the community or of the other person. If the community is in the public directory, we get the report in any case.
- **A report that is passed on does not name your account,** but it says which server it comes from. When you report a private chat, the operator of the other server can tell that it was you, because only the two of you are in it. If few people use your server, whoever gets the report can guess it too.
- **What came of it.** Under “Me”, “Reports to operators”, the app shows whether your server has dealt with a report and whether action was taken, but not what was done. While it is open, the app asks every few minutes whether there is a new outcome, and if there is, says so under “Notices” on the “Messages” tab. The phone only remembers which one you saw last. Other servers and the community directory decide for themselves, and what they decide does not come back. Once your server no longer knows who made a report, it is not listed there any more.
- **Operators can read the messages that you include.** If they are end-to-end encrypted, the app hands over the key of each one. The server uses it to open the ciphertext that it has, checks that the message is really there, and then throws the key away. Operators can read those messages, with the pictures, voice messages and files in them, and no others, not even the ones right before or after. If a message was edited, the original and the last edit are handed over.
- **For messages in a private chat that the server does not have,** because they went directly between two phones or have expired, the text on your phone is handed over. Of a picture, a voice message or a file it is only the name; operators cannot see the thing itself. They know that none of this could be checked.
- **Of messages that were taken back,** and of those in channels that are no longer on the server, the report only says which ones they were. Operators cannot see what they said.
- **Communities that anybody can join** are not encrypted, and operators can read them anyway.
- **Names and pictures.** Operators see the name and the picture that the reported person and the senders of the messages go by in that chat or channel. Both can be changed at any time, so the server also notes down with the report which ones they had when it arrived and when they sent the messages. Of a reported community it notes the name, the description and the picture. It notes nothing of yours.
- **How long.** What was reported is stored encrypted, together with a copy of the pictures, voice messages and files in it, for 90 days after the report was dealt with, even if the sender deletes the message or it expires. Then it is deleted, along with the names and pictures that were noted down, your account and your comment. What stays is who was reported, the reason, the result of the check and the outcome, which of the messages the operator deleted, and what their senders were told. When a private chat was reported, which chat, which messages and when they were sent is deleted as well. 90 days is the default, and the operator of each server can change it. The community directory keeps the reports that it gets for 90 days too, and no files. Reports to the owner and the admins stay on their phones and yours for 30 days.
- **Files.** The files kept for your reports take up 1 GB at most; when there is no more room, those of reports that were dealt with go first. A file that the server did not have when you sent the report is not kept. To look at it, the operator has to get it from the server that has it, and that server can see that somebody did.
- **Emails.** When new reports come in, a server can send its operator an email. It says only how many there are, how many of them are about harm to minors, and on which day the oldest came in.

## Making sure who somebody is {#identity}

- When you first get in touch with somebody and have not verified them in person, their identity comes from the servers. Until then you have to trust the servers not to pose as them.
- The same goes for people who apply to join a community. To approve somebody who signed up with an email address, a phone number, or a Google or Apple account is to trust their server and your own not to pose as them. What could happen otherwise is under [What operators of servers can do](#operators).
- For the other members of a community, your own server says who they are, and the app does not check each of them. If your server gave false identities, it could read what you write in that community from then on.
- When you meet, scan the QR code on their phone with the app, and you can be sure. Only the camera and their own phone count: a picture of the code that somebody sent you does not, and neither does comparing over the network. If what you scan is not what the servers say, somebody may be posing as them: the app keeps telling you, and goes on with private chats and invitations only after a scan that matches, or once you have made sure and confirm.
- If somebody whom you verified or confirmed, or with whom you have a private chat, gets a new identity, the app tells you, and sends nothing to the new one until you confirm. For people whom you know only from a community, the app cannot tell whether they reset it themselves or somebody swapped it, and says nothing.
- A key identity publishes a proof that it signed itself, and the apps of others check it. If the servers cannot show that proof, you can neither chat with them nor invite them to a community until you have scanned the QR code on their phone in person.

## A new phone {#restore}

- The keys to your messages are in an encrypted backup on the server that only your recovery key or recovery password opens. A key identity uses its own backup. If a recovery password is too short, the operator of the server that has the backup could find it by trying, so it needs at least 12 characters.
- The server can only give back messages that have not expired; on the official server, private chats go back 3 days. Messages that went directly or through relays are not on the server. To take everything with you, move it from the old phone in person or export a backup file.
- The app cannot check who wrote the messages that come back from the server, and says so in the chat, for your own as well. The operator of the server could technically leave some out or make some up. If it matters, ask the other person, or look at the old phone. What comes straight from the old phone, or from a backup file, does not depend on the server.
- A new phone that is restored from the server alone, with neither the old phone nor a backup file, knows the other person of each earlier private chat, and their identity, from an encrypted record on the server that only your keys open. If the server holds the record back or damages it, the app asks you to confirm who the other person is and sends nothing until you do. Only the server can say who it is then, so it is best to verify them in person again. The server could also bring up an old record, but that would fool you only once an earlier identity key of the other person is in somebody else’s hands.
- The members of communities are not in these records. If somebody has swapped the identity of a member whom you had verified in person, that member only shows as not verified; there is no other warning.
- “Never through the server” and “Hide IP” are not on the server. After restoring from the server alone, you have to set them again.
- Whom you blocked, a new phone learns from the list on your server. The list is not encrypted, and the operator of the server could technically leave somebody out or put somebody in. After restoring from the server alone, look through the blocked accounts in the app; they have only their account IDs there, no names.

## How long messages are kept {#retention}

On the official server:

| What | How long |
| --- | --- |
| Messages in private chats, with the pictures, voice messages and files in them | 3 days |
| Messages in channels, with the pictures, voice messages and files in them | 90 days by default; the owner can choose from 7 days to 1 year |
| Announcements and group files | Until the owner deletes them |
| The answer in an application to join a community | Until the application is over, see [The answer in an application](#answers) |
| The name, the settings and the member list of a community, who applied to join it, and the reasons for removals and bans | Until the community is dissolved, and 7 more days |
| Who had a private chat with whom, and from when until when | 90 more days after nobody on that server has the chat any more, see [Deleting a private chat](#deleted-chats). Nothing of what was said is in it |

- Each server looks after its own copy. The app shows how long your server and your communities keep messages. When the other person is on another server, that server deletes its copy in its own time.
- What is on your phone stays until you delete it.
- The server software only clears away messages that have expired. It does not clear away the settings of a room, or the last message in each room.
- Messages and files that were reported are kept longer, see [Who gets a report](#reports).
- We cannot force a server that somebody has modified to delete anything on time.

### Taking back or deleting a message {#deleted-messages}

Once you take back a message, or the owner, an admin or the operator of the community's server deletes one, neither phones nor servers show it to anybody. It can still be in these places:

- on other people's phones, until they hear of it: a phone may be offline, or a server may not pass it on. Those who are no longer in that community do not hear of it. What somebody has seen, captured from the screen or saved with a modified app cannot be called back. If a message is end-to-end encrypted, operators only delete what the server has, and phones that have the message already go on showing it;
- on your own phone, if you took it back in a channel, until the server has deleted it. It is in the encrypted archive, shown nowhere and in no backup file. If the server refuses, for example because you were just muted, the message comes back as it was, and the app says “Not recalled”;
- in the database of the server for one more day, or until the message expires if that comes first. If it was end-to-end encrypted, only ciphertext is there; in a community that anybody can join, the operator could still read it during that day;
- pictures, voice messages and files are usually deleted from the server at once, sometimes after a day, and in private chats no later than when the message expires. Copies on other U社 servers go when nobody has opened them for 3 days;
- in backup files that were made before, no matter by whom. Restoring one brings the message back;
- in reports that were sent before;
- if your phone lost its connection while sending a private message, it may not know that the server has it, and then taking it back does not reach that copy. This is rare. The copy is ciphertext, goes when it expires, and the other person's app does not show it;
- if your account is suspended while you take back a message of yours in an end-to-end encrypted channel, the server deletes it all the same, but other people's phones hear of it only once the account is restored.

After you take back a private message that went through the servers, both servers still know that there was a message, who sent it and when, and who took it back. They do not know what it said. When a message of a channel is taken back or deleted, the servers of all members also still know that there was one, who sent it and when, and who took it back or deleted it.

### The answer in an application, and the reason for a removal {#answers}

What you answer when you apply to join a community is not encrypted. Until the application is over, not only those who decide get your answer, but the phones of all members and their servers. The U社 app shows it only to the owner and the admins. An app that somebody else made may show it to others.

Once the application is over, the server of the community erases your answer within seconds, your server erases its own copy, and people who join later cannot see it. It is over when it is approved or turned down, when you are banned, when you withdraw it, and when the community is dissolved. If you apply again with another answer, the earlier one is erased. That you applied stays until the community is dissolved.

In these places the answer cannot be erased, or only a day later:

- on phones that already have it, and on servers that somebody has modified;
- in the database of a server, which keeps the original for one more day;
- in backup files that were made before.

As long as nobody decides, your answer stays. You can withdraw your application in the app.

The reason that the owner or an admin gives when they remove, turn down or ban somebody is not encrypted either. That person sees it, and the phones of all members and their servers get it. It stays until the community is dissolved.

### Dissolving a community {#dissolved}

When a community is dissolved, its channels are cleared from the server soon after, with all messages and files. The name, the settings, the member list, who applied, and the reasons for removals and bans stay for 7 more days, so that phones that were offline learn that the community is gone. Nothing of what was said is in them. A community that the operator closes is frozen for 7 days first: nobody can write in it, members can still read it, and only then is it dissolved. The operator of each server can change both of these times. Other U社 servers that learn of it clear away their copies in the same way.

### Deleting a private chat {#deleted-chats}

Your phone, and the backup files that you make later, keep the account ID and the identity of the other person, but nothing of what was said. That way the app notices when they come back with another identity. People with whom you never chatted but whose QR code you scanned in person, or whom you confirmed, are kept in the same way. Requests that you declined are not.

Who had the chat with whom, and from when until when, your server keeps for 90 more days after everybody on it has deleted the chat. Then it deletes all of that, a day later at most. It keeps this to check reports: nobody gets out of being reported by deleting the chat. Requests that were declined or taken back go in the same way. As long as somebody on the server has the chat, or a request has not been answered, all of this stays. When the other person is on another server, that server counts for itself.

### Deleting a community from your phone {#deleted-communities}

Once you are out of a community, open its page and tap “Delete from this phone”. The messages, the members, the reports and the pictures that people and the community went by there are then gone from this phone, and are in no backup file that you make later. What the phone keeps for its connection to the server still has the names of the channels, their members and their keys, encrypted and without any message; the same goes for private chats that you deleted. Nothing changes for the other members or on the servers. If you went by another name and picture in that community, your server still has those.

### Deleting your account {#delete-account}

Choose “Delete account” under “Me” in the app, or use the page [Delete your account](/en/delete-account) on this website. If you own communities, hand them over or dissolve them first. A key identity can only be deleted in the app; the page just says how. Never type your recovery words into any website.

Deleted from your server at once:

- the phones that are signed in, with their push tokens;
- your name and picture. The picture files, also those that you used in single communities, go within a day;
- settings such as what you muted;
- the backup of the keys to your messages;
- the hash of the email address, phone number, or Google or Apple account that you signed up with, and the hash of your login passphrase.

You also leave all communities and private chats. What stays:

- the account ID and its public encryption identity. Nobody can sign up with this ID again;
- the messages that you sent. They stay on other people's phones, and on servers until they expire, also in communities that anybody can join;
- with whom you had private chats, which goes as described [above](#deleted-chats);
- in the records of a community, that this account ID came and left, until the community is dissolved;
- the account ID in reports and in the moderation log. What was kept with a report about you, your name and your picture among it, stays until that report is deleted, see [Who gets a report](#reports);
- copies of messages and pictures on other servers, which we cannot delete;
- if the account was suspended or deactivated, the hash of what you signed up with, so that you cannot simply come back with another account;
- what is in earlier backups of the server, see [Logs and backups](#logs).

You choose whether the messages on your phone stay or go. If you signed up with Apple, U社 stays on the list at Apple until you remove it in the settings of your iPhone; once the account is deleted, you are told how.

## What third parties get {#third-parties}

| Who | When | What |
| --- | --- | --- |
| The company whose machine we rent: {{server_host}} | Always | All that the official server keeps is on its machine. Of what is end-to-end encrypted, only ciphertext |
| The company that stores our backups: {{backup_storage}} | Every day | The encrypted backups of the official server. It cannot open them; it sees their names, sizes and times |
| The company that sends emails: {{mail_sender}} | You ask for a code by email | Your email address and the code |
| The company that sends text messages: {{sms_sender}} | You ask for a code by text message | Your phone number and the code |
| Our mailbox: {{mail_host}} | You write to us | Your email address and what you wrote |
| Google, Apple | You sign in with an account there | They know that you signed in to U社 |
| Apple, Google, the push service that you chose | You are notified | See [Notifications](#push) |
| Other U社 servers and their operators | You chat with people there, join communities there, or have a report passed on | See above. Such a server may be in another country or region |

- There are no third-party analytics, ads or crash reports.
- The companies that rent us the machine, store our backups, and send emails and text messages for us may use these data only for what is written above, and have to protect them no less than this policy says. We do not use a company that does not agree to that.
- Every server asks GitHub once a day whether there is a newer version. The request says nothing about any user. GitHub sees the IP address of the server, not yours. The operator can turn this off.

### When an authority asks for data {#authorities}

- It has to ask in writing and name the law. We check first that the request is real and lawful, and then hand over only what the law requires.
- All we could hand over is what this policy says that we have. We cannot hand over what is end-to-end encrypted, because we do not have the keys.
- The server does not have your email address or phone number, so in most cases we have no way to tell you.
- We report three things ourselves: harm to minors, see [Child safety standards](/en/child-safety#enforcement); a threat to somebody's life or safety; and what the law tells us to report.

### The community directory {#directory}

Your server passes on your searches in the directory, so the directory does not see your IP address. Its database and its logs contain no accounts or addresses of users, and what you search for is not kept. The name, the description, the picture, the tags and the number of members of a listed community can be seen by anybody. When we take a community off the directory, we can say why and write a few words to its owner. Only the owner and the operator of the community's server can read them.

### This website {#website}

- The pages of this website load nothing from anywhere else, set no cookies, and there is no log of who opens them.
- When you open the link of a community or a person, what stands after the # sign is used only in your browser and sent to no server.
- The page [Delete your account](/en/delete-account) connects only to the official server. It sends the email address or phone number that you type, the code, your login passphrase if you have one, and the answer to the check against robots. If you confirm with Google or Apple, your browser goes to their sign-in page.
- The Android app from this website asks the website whether there is a new version and downloads it from there, no matter which server your account is on. So the website sees the phone's IP address and when it asked. The request contains no account and no device ID. If the app came from a store, the store updates it.

## Children {#children}

People under 16 must not use U社, nor people under a higher age that the law sets where they live. If we learn of such an account, we deactivate it and delete its data as described under [Deleting your account](#delete-account). Parents, guardians and whoever else finds one can write to the [contact](#contact) below. Content that harms minors is not allowed, see [Child safety standards](/en/child-safety).

## What you can do {#rights}

- **See your data and take it with you:** your profile, your logged-in devices and your blocked accounts are in the app. There you can also save what the server has about you as a file: [how, and what is in it](/en/help#your-data), is on the page “Help and contact”. You can export your messages, your contacts and the list of your communities as well, even when the server cannot be reached. All of this also works while the account is suspended.
- **Correct it:** you can change your name, your picture and your settings in the app at any time.
- **Delete it:** take back messages, remove your name and picture, log out, delete your account.
- **Anything else:** to get data that the app does not let you save, to have us correct data, delete them or stop using them, or to object to what we do, write to the [contact](#contact) below and give your account ID. We answer within one month, free of charge. If it is very complicated, it can take two more months at most, and we tell you why first.
- **Showing that it is you:** we ask you to change your name in the app to some words that we give you. When we see them there, we know that the account is yours. If your account is suspended and you cannot change the name, tell us the time and the reason that the app gives for the suspension. Do not send identity papers.
- **Complain:** you can complain to the authority for personal data where you live, such as the data protection authorities in the countries of the European Union. Please write to us first; most things can be solved quickly.

If your account is on a self-hosted server, please ask the operator of that server. If they left a contact, it is in “Me” under “About the server”.

## When this policy changes {#changes}

We say what is going to change at least 30 days before it does, in the app and on the page [Announcements](/en/announcements). Corrected typing errors, new contact details, and what cannot wait for 30 days because of the law or for security can count at once; we say so as well.

Every change can also be seen in the public source code. Only our name, where we are, which companies we use, how to reach us and the dates from which the texts count are not there.

## Contact {#contact}

Write to {{mail}}, with “Privacy” in the subject, in English or Chinese. Your letter goes to whoever is named under [Who is responsible](#controller).
