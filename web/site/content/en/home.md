# U社

U社 is a fully open-source platform for communities. Once signed up, anyone can start a community with several channels, search the public directory for communities by interest and join them, and chat privately with others.

## What the app looks like {#look}

![A channel of a community: somebody sends a photo, somebody mentions you, and you answer](channel) Communities talk in channels, with pictures, voice messages and files.
![The public directory: communities by category and keyword, each with its size and what it is about](directory) Find public communities by what interests you.
![A private chat: each message says whether it went directly or through the server, and whether it arrived](chat) Every message of a private chat says which way it took.
![The settings for private chats: whether messages may go through the server, whether others see your IP address, who can reach you](privacy) You decide how messages travel, and who can reach you.

The people, communities and messages in these pictures are made up.

## Start your own community {#communities}

- Everyone can start a community, talk in its channels, and appoint admins to help review join requests and manage members.
- A community can be open to anyone, or need approval or an invitation to join. A community that wants new members can be listed in the directory, where people find it by interest category and tags.
- A phone number, an email address, or a Google or Apple account is enough to sign up; there is no need to run a server of your own.

## Private {#privacy}

- Private chats, and communities that need approval or an invitation to join, are end-to-end encrypted: servers hold only ciphertext. Communities open to anyone are not encrypted.
- When both people have the app open, a private chat goes directly between the two phones, and messages sent this way are only on the two phones. You can also choose never to use a server for private chats: messages then go only when both of you are online and are not kept on any server (apart from the note sent with a chat request), at the cost of often waiting for the other person.
- You can also sign up with a key identity: no personal information, just a key the app makes on your phone. If both the phone and its backup are lost, the identity cannot be recovered.
- Servers still see accounts, the member lists of communities, and when messages are sent and received. What passes through whom, and what is kept where, is in the [privacy policy](/en/privacy).

## Nothing to worry about later {#trust}

- All of the source code is public, and so are descriptions (in Chinese) of the protocols we designed; the link is at the bottom of this page. Anyone can read them, and anyone can run a server to keep using U社.
- Chats are kept on your phone. If your account is suspended or the server cannot be reached, you can still read and export your chats in the app, and export your contacts and the list of communities you are in.
- Before the official server stops running, this will be announced in advance on the [announcements](/en/announcements) page and in the app.

## Run your own server {#self-host}

Communities and private chats use the official server by default; they can use a self-hosted server instead, and the two work together. The one-step installer sets up a U社 server on a fresh Linux server: see [Run your own U社 server](/en/self-host).
