# Help and contact

Look below first: the usual questions are answered here. If yours is not, write to {{mail}}. We usually answer within 7 days.

If your account or community is on a self-hosted server, please ask the operator of that server. If they left a contact, it is in “Me” under “About the server”. We can neither look into it nor change anything there.

## Logging in {#login}

**No code arrives.** With an email address, look in your spam folder, and check that the address is right. With a phone number, check the number and the signal. After a while, tap “Send another code”; if the app says how long to wait, wait that long.

**You have forgotten the login passphrase.** If a phone is still logged in to the account, open “Account and backup” under “Me” there: with a code you can change the passphrase or turn it off.

If there is no such phone, only the operator of the server can turn it off, and has to make sure first that it is the owner of the account who asks. An email or a code proves nothing: whoever got hold of your mailbox or your number can send the one and receive the other. The official server has neither your name nor a picture of you, so often we cannot make sure, and then we do not turn it off. So remember your passphrase well.

**Your phone was logged out, and it was not you who logged in somewhere else.** Then somebody got into your account. Log in again on this phone at once, which logs the other one out. After that:

- with an email address or a phone number, set a login passphrase under “Account and backup”, and change the password of your mailbox, or ask your carrier whether somebody got a new SIM card for your number;
- with a Google or Apple account, change its password;
- with a key identity, replace the key.

## Changing phones {#new-phone}

Do not log out on the old phone yet, and do not delete the app there. Log in to the same account on the new phone, and the app asks how to bring your messages over:

- “Straight from the old phone”: with both phones next to each other, all messages and keys come over;
- “With a backup file”: export one first, under “Me” on the old phone;
- “Restore from the server”: only what the server still keeps, which is 3 days of private chats on the official server. To open what is encrypted, confirm on the old phone, or enter the recovery key or the recovery password. The app cannot check who wrote what comes back this way, and says so in the chat. “Never through the server” and “Hide IP” are not on the server, so set them again. Whom you blocked comes from a list on the server: see under “Blocked accounts” whether it is right.

## If you lost your phone {#lost-phone}

Log in to the same account on a new phone. Once that is done, the lost one is logged out and gets no new messages. The messages that were on it are still there, behind the lock of the phone and the “App lock”. If you think that somebody can get into it, set up encryption anew as well, or, with a key identity, replace the key.

To get your earlier messages back, use a backup file, the recovery key or the recovery password. Without any of these, what was encrypted cannot be opened any more, not by us either, because the keys are on your phone alone. Your account and your communities are still there: choose “None of these is left” in the app and start from here.

With a key identity, you can only log in with the 12 words, the key file or a backup file. Without any of them, the account is lost, and we cannot help.

## No notifications {#notifications}

Open “Notifications” under “Me”. If none can arrive, or they may be late, it says there why, and what to do. If nothing is wrong there, see whether the phone is set to do not disturb, and whether the chat or channel is set to “Mute”.

## A link does not open U社 {#links}

On a phone with U社 installed, a link that somebody sent you opens the app. If you tap it in an app such as WeChat or QQ, you see a web page first, and most of these apps let no page open another app: tap ⋯ in the top right corner and choose to open the page in your browser. If U社 still does not open, copy the whole link, open “Scan a QR code” in U社 and tap “Paste a link”.

On a computer, the page of a community link has a QR code: scan it with your phone to go on there. A contact link has none; send it to your phone and open it there.

If the page says “Incomplete link”, the chat app probably took only the first part of it for a link. Go back, copy the whole link from the message and paste it in the same way.

## Something is wrong with the app {#trouble}

Update to the newest version first: in the app store, if you got the app there, or, if you got it from this website, with “Check for updates” under “Me”.

**It cannot reach your server, while other apps work.** See whether the date and time of the phone are right; the easiest way is to let the phone set them. If they are right, try again after a while. If it stays that way, [write to us](#contact), or ask the operator if your account is on a self-hosted server.

**The phone is out of storage.** No new messages come in until there is some space again; then the app goes on by itself. “Storage” under “Me” shows which chats take up the most. You can clear pictures, videos and files there, or delete something else on the phone. Texts and voice messages stay.

**A part of your messages is damaged.** The storage of a phone sometimes goes bad. When the app says so, open that and repair them: everything that can still be read stays.

**Do not delete the app to install it again.** Your messages are stored on the phone and go with the app. If you have to, export a backup file under “Me” first.

If the update did not help, [write to us](#contact).

## Somebody harasses you, or breaks the rules {#report}

The fastest way is to report it in the app; the [Rules of use](/en/rules#reports) say how. After you report a community or a private chat, “Reports to operators” under “Me” shows whether it was dealt with, and once it was, there is a line about it under “Notices” on the “Messages” tab. If you do not want to hear from somebody any more, block them. Their private messages, their invitations and what they write in communities that you are both in no longer reach your phone. If you unblock them later, you get what you missed in private as far as the server still has it, but not what you missed in communities.

For harm to minors, see [Child safety standards](/en/child-safety#report). If you do not have the app and want us to remove something, see [Asking us to remove something](/en/rules#removal).

## A suspended account or a closed community {#suspended}

For the reasons, and for how to appeal, see [Suspensions and appeals](/en/appeals). That page is also for a community that was taken out of the community directory.

## Your data {#your-data}

You can save a copy of what the server has about you yourself: under “Me”, open “Private chats and privacy”, then “What the server has about you”. That also works while your account is suspended.

You get a file in the JSON format. It is easiest to read on a computer, in a browser or a text editor. It is not encrypted, so put it where only you can open it.

The messages of private chats and encrypted communities are not in it, because the server cannot read them. They are on your phone: save them with “Export a backup file”. Three more things are left out: what would let somebody pass for you, such as the tokens that keep you logged in; what is about other people, such as who reported you; and records that are gone after a few days and are only there to keep the server running.

| Name in the file | What it is |
| --- | --- |
| `user_id`, `created_ts` | Your account ID, and when the account was made |
| `as_of_ts` | When this copy was taken |
| `profile` | Your name and picture |
| `logins` | What you log in with: an email address, a phone number, a Google or an Apple account. Of an address or a number the server only has a hash, so it cannot say which one it is |
| `identity_keys` | With a key identity, your public keys |
| `login_passphrase` | If you have one, since when, and how often in a row a wrong one was typed. The passphrase itself is kept nowhere |
| `suspension` | If the account is suspended, since when and why |
| `devices` | The phones that are logged in, and when each was last connected |
| `reminders`, `reminder_rules` | Which phone is woken for a new message, and which messages remind you |
| `settings` | What the app keeps on the server, whom you blocked among it. Where it says `encrypted`, the server cannot read it |
| `key_backups` | The keys of your messages that are kept encrypted: only how many there are |
| `relay_traffic` | How much went through the server's relay in the last days |
| `rooms` | Your private chats, communities and channels, also those that you left or were invited to. A private chat says with whom, and a community whether you are its owner or an admin |
| `reports` | What you reported, and what came of it |
| `deleted_messages` | Which of your messages the operator of the server deleted, and why |
| `files` | The files that you sent and the server still has |
| `messages` | Your messages in communities that are not encrypted, as far as the server still has them |

A name that ends in `_ts` is a time, in milliseconds since the beginning of 1970 (UTC).

## Deleting your account {#delete}

Choose “Delete account” under “Me” in the app. If you do not have your phone at hand, [delete the account](/en/delete-account) on this website. If you still own communities, hand them over to somebody or dissolve them first.

This cannot be undone. For what is deleted, see the [Privacy policy](/en/privacy#delete-account).

## Writing to us {#contact}

Write to {{mail}}, in Chinese or English. If something went wrong, tell us:

- your account ID, which is under “Me” and looks like `@name:server`;
- the model of your phone, the version of Android or iOS, and the version of the app, which is under “Me”, in “About U社”;
- what you did, and what you saw. If the app showed a message, copy it as it is.

If a screenshot shows messages or accounts of other people, cover them first. Do not send passwords, recovery keys, the 12 words, key files, backup files or identity documents. We never ask for them; whoever does is not us.

**If you have found a security hole,** write “Security” in the subject. Tell us first, and please do not publish it before it is fixed.

Only we and the company that handles our email ({{mail_host}}) see your email address and what you wrote. We delete both 90 days after the matter is closed.
