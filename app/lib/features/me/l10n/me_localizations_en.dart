// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'me_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class MeLocalizationsEn extends MeLocalizations {
  MeLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get meTab => 'Me';

  @override
  String get meTitle => 'Me';

  @override
  String get meNoName => 'No name';

  @override
  String meOnServer(String server) {
    return 'Account on $server';
  }

  @override
  String get meCode => 'My QR code';

  @override
  String get meSettings => 'Settings';

  @override
  String get mePrivacy => 'Private chats and privacy';

  @override
  String get meNotifications => 'Notifications';

  @override
  String get meLanguage => 'Language';

  @override
  String get meServer => 'About the server';

  @override
  String meUnreadAnnouncements(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count new',
      one: '1 new',
    );
    return '$_temp0';
  }

  @override
  String get meAbout => 'About U社';

  @override
  String get meProfile => 'Profile';

  @override
  String get meName => 'Name';

  @override
  String get meNameWho =>
      'Everyone who knows your account can see the name and the picture. You can use another name in each community.';

  @override
  String get meNameKeyIdentity =>
      'A key identity has no name and no picture at first. Once you add them, everyone who knows your account can see them. You can use another name in each community.';

  @override
  String get meNameHeading => 'Your name';

  @override
  String get meNameHelper => 'At most 64 characters. You can leave it empty.';

  @override
  String get meNameTooLong => 'Too long: at most 64 characters.';

  @override
  String get meSave => 'Save';

  @override
  String get meAccountId => 'Account ID';

  @override
  String get meAccountIdText =>
      'Made when you signed up; it cannot be changed. A QR code or a link is an easier way for others to find you.';

  @override
  String get meCodeHint =>
      'Whoever scans it with U社 can start a private chat with you. When they scan it off your phone in person, they can also verify that it is you.';

  @override
  String get meCodeCopy => 'Copy link';

  @override
  String get meCodeLink =>
      'For someone who is not with you. Whoever has the link can only send you a request; you chat once you accept it.';

  @override
  String get meCodeNotReady =>
      'The encryption of this account is still being set up, which needs the server. The QR code and the link appear here once that is done.';

  @override
  String get meCodeNotHeld =>
      'This phone does not have the encryption keys of this account yet, so there is no QR code.';

  @override
  String get meCodeLeaked =>
      'Somebody else may have your key. Replace it before you show your QR code to anyone.';

  @override
  String get meCodeReplaced =>
      'The encryption keys of this account were replaced somewhere else. Nobody should scan your QR code until you know what happened.';

  @override
  String get meCodeUnderWay =>
      'Your key is being replaced. The new QR code appears here once that is done.';

  @override
  String get meCodeUnreadable =>
      'This phone cannot read the key of this account now, so there is no QR code.';

  @override
  String get meCodeRenewing =>
      'The QR code is being renewed. This takes a moment.';

  @override
  String get meDeliveryAll =>
      'For all private chats. To make one of them different, change it in the details of that chat.';

  @override
  String get meReach => 'Who can reach you';

  @override
  String get meNudges => 'Let others ask me to come online';

  @override
  String get meNudgesText =>
      'When somebody writes to you while you are offline, they can send a reminder that asks you to open the app. It says nothing about the message, and it goes through the servers and your phone’s push service.';

  @override
  String get meFromCommunities =>
      'Members of my communities can start private chats';

  @override
  String get meFromCommunitiesText =>
      'When this is off, requests from member lists are declined without disturbing you. Whoever scanned your QR code or has your link can still send you one.';

  @override
  String get meYourData => 'Your data';

  @override
  String get meOwnData => 'What the server has about you';

  @override
  String get meOwnDataRowText =>
      'Save a copy yourself, without asking the operator';

  @override
  String get meOwnDataIntro =>
      'This saves what your server has about this account as a file.';

  @override
  String get meOwnDataIn => 'What is in the file';

  @override
  String get meOwnDataAccount => 'Your account';

  @override
  String get meOwnDataAccountText =>
      'Name and picture, how you log in, the devices that are logged in, and the settings on the server';

  @override
  String get meOwnDataPeople => 'Your chats and communities';

  @override
  String get meOwnDataPeopleText =>
      'Who you chat with, which communities you are in, what you reported and what came of it';

  @override
  String get meOwnDataSent => 'What you sent';

  @override
  String get meOwnDataSentText =>
      'Which files you sent, and your messages in communities that are not encrypted';

  @override
  String get meOwnDataNot => 'What the server cannot read is not in it';

  @override
  String get meOwnDataNotText =>
      'The messages of private chats and encrypted communities are on your phone. “Export a backup file” saves them.';

  @override
  String get meOwnDataOpen => 'This file is not encrypted';

  @override
  String get meOwnDataOpenText =>
      'Whoever opens it sees who you chat with and which communities you are in. Put it where only you can open it.';

  @override
  String get meOwnDataGo => 'Save as a file';

  @override
  String meOwnDataName(String date) {
    return 'U社 data $date.json';
  }

  @override
  String get meOwnDataComing => 'Getting your data';

  @override
  String meOwnDataSoFar(String size) {
    return '$size so far';
  }

  @override
  String get meOwnDataSaved =>
      'Saved. It is easiest to read on a computer, in a text editor. “Help and contact” under “Me” says what each part is.';

  @override
  String get meOwnDataOld =>
      'This server runs an older version that cannot do this yet. Please write to its operator and ask for a copy.';

  @override
  String get meNotificationContent => 'What notifications show';

  @override
  String get meNotificationName => 'Only the name of the chat or channel';

  @override
  String get meNotificationText => 'Who wrote, and how the message begins';

  @override
  String get meNotificationNote =>
      'This goes for the lock screen, too. Either way, push notifications carry nothing of the message: your phone gets a signal, fetches the message itself and then shows it.';

  @override
  String get meLanguagePhone => 'Same as phone';

  @override
  String get meLanguageChinese => '简体中文';

  @override
  String get meLanguageEnglish => 'English';

  @override
  String get meServerName => 'Server name';

  @override
  String get meServerLimits => 'Limits';

  @override
  String get meServerOwned => 'Communities you can own';

  @override
  String get meServerJoined => 'Communities you can be in';

  @override
  String get meServerMembers => 'Members in a community';

  @override
  String get meServerChannels => 'Channels in a community';

  @override
  String get meServerFile => 'A file through the server';

  @override
  String get meServerRelayFile => 'A file through the relay';

  @override
  String meServerCount(int count) {
    return 'Up to $count';
  }

  @override
  String meServerPeople(int count) {
    return 'Up to $count';
  }

  @override
  String meServerSize(String size) {
    return 'Up to $size';
  }

  @override
  String get meServerNewKey =>
      'A new key identity may have lower limits for its first days.';

  @override
  String get meServerUnknown =>
      'This phone has not reached the server yet. How long it keeps messages and its limits appear here once it has.';

  @override
  String meCoreVersion(String version) {
    return 'Core library $version';
  }

  @override
  String get meOpenSource =>
      'U社 is open source. Its code is available under the AGPL-3.0 licence.';

  @override
  String get meSourceCode => 'Source code';

  @override
  String get meLicences => 'Open-source software in this app';

  @override
  String meNewAnnouncementsIntro(String server) {
    return 'From the operator of $server. You can find it again under “Me”, in “Server announcements”.';
  }

  @override
  String get meNewAnnouncementsSeen => 'Got it';

  @override
  String get meStorage => 'Storage';

  @override
  String get meStorageFull => 'This phone is out of storage';

  @override
  String get meStorageFullText =>
      'No new messages come in until there is some space again. Clear files here, or delete something else on this phone.';

  @override
  String get meStorageHere => 'On this phone';

  @override
  String get meStorageMessages => 'Messages';

  @override
  String get meStorageMessagesText =>
      'Texts, voice messages and the like. They stay and are not cleared here.';

  @override
  String get meStorageFiles => 'Pictures, videos and files';

  @override
  String get meStorageCache => 'Cache';

  @override
  String get meStorageCacheText =>
      'Such as the pictures of people and communities. They come back when needed.';

  @override
  String get meStorageCacheLoggedOut =>
      'Such as the pictures of people and communities. They come back only after you log in.';

  @override
  String get meStorageClearCache => 'Clear';

  @override
  String get meStorageCacheCleared => 'Cache cleared';

  @override
  String get meStorageByChat => 'Clear by chat';

  @override
  String get meStorageAll => 'All chats';

  @override
  String get meStorageNone => 'No chat has pictures, videos or files.';

  @override
  String get meClearHeading => 'Clear pictures and files';

  @override
  String meClearIntro(String name) {
    return 'The pictures and files in “$name” are deleted from this phone. The messages stay, and say that the file was cleared.';
  }

  @override
  String get meClearIntroAll =>
      'The pictures and files in all chats are deleted from this phone. The messages stay, and say that the file was cleared.';

  @override
  String get meClearPictures => 'Pictures and videos';

  @override
  String get meClearFiles => 'Other files';

  @override
  String meClearGo(String size) {
    return 'Clear $size';
  }

  @override
  String meClearSure(String size) {
    return 'Clear $size?';
  }

  @override
  String get meClearSureText =>
      'What the server still keeps can be fetched again later. What went from phone to phone, or is gone from the server, is lost for good. First save what you want to keep somewhere else. What has not been sent yet stays.';

  @override
  String get meClearSureLoggedOut =>
      'The account is not logged in on this phone. What you clear can be fetched again only after you log in again, and only if the server still keeps it. Everything else is lost for good. First save what you want to keep somewhere else.';

  @override
  String get meClearSureGone =>
      'The account is gone, so what you clear cannot be fetched again. First save what you want to keep somewhere else.';

  @override
  String get meClearConfirm => 'Clear';

  @override
  String get meClearing => 'Clearing';

  @override
  String meClearingFiles(int done, int total) {
    return '$done of $total files';
  }

  @override
  String get meClearStop => 'Stop';

  @override
  String get meCleared => 'Cleared';

  @override
  String get mePicture => 'Picture';

  @override
  String get meNoPicture => 'None';

  @override
  String get mePictureNew => 'Choose another one';

  @override
  String get mePictureRemove => 'Remove it';

  @override
  String get mePictureQuota =>
      'Your account has no space left for files on the server, so the picture cannot go there.';

  @override
  String get mePictureUnsupported =>
      'This picture cannot be used. Try another one.';

  @override
  String get meNoticeWays => 'How notifications reach this phone';

  @override
  String get meNoticeAuto => 'Let the app choose';

  @override
  String get meNoticeAutoText => 'Google push first, then UnifiedPush.';

  @override
  String get meNoticeGoogle => 'Google push';

  @override
  String get meNoticeGoogleMissing => 'This phone has no Google Play services.';

  @override
  String get meNoticeUnifiedPush => 'UnifiedPush';

  @override
  String get meNoticeUnifiedPushText =>
      'The distributor app on this phone receives them.';

  @override
  String get meNoticeUnifiedPushMissing =>
      'You need a distributor app first, such as ntfy or Sunup.';

  @override
  String get meNoticeOwn => 'The app stays connected';

  @override
  String get meNoticeOwnText =>
      'Uses more battery, and your phone shows a notification all the time.';

  @override
  String get meNoticeNowGoogle =>
      'You are using Google push. Google only learns when there is a notification, not who wrote or what they said.';

  @override
  String meNoticeNowUnifiedPush(String service) {
    return 'You are using UnifiedPush with the push service $service. It only learns when there is a notification, not who wrote or what they said.';
  }

  @override
  String get meNoticeNowOwn =>
      'The app itself is connected to your server, without any push service.';

  @override
  String get meNoticeRegistering =>
      'Registering this phone with your server. Notifications come once that is done.';

  @override
  String get meNoticeNotAllowed =>
      'This phone does not let the app show notifications';

  @override
  String get meNoticeNotAllowedText =>
      'You are not told of new messages. You can allow notifications in the settings of your phone.';

  @override
  String get meNoticeNone => 'No notifications while the app is closed';

  @override
  String meNoticeNoService(String way) {
    String _temp0 = intl.Intl.selectLogic(way, {
      'google': 'Google push does not work now. You can choose another way, or have the app stay connected, which uses more battery.',
      'googleGone': 'This phone has no Google Play services any more, so Google push does not work. You can choose another way, or have the app stay connected, which uses more battery.',
      'unifiedPush': 'The distributor app on this phone gives out no address, so UnifiedPush does not work now. You can choose another way, or have the app stay connected, which uses more battery.',
      'unifiedPushGone': 'This phone has no distributor app any more, so UnifiedPush does not work. You can choose another way, or have the app stay connected, which uses more battery.',
      'apple': 'The push service of Apple cannot be reached from this network. Change to another one and come back to the app, which then tries again.',
      'other': 'Neither Google push nor UnifiedPush works now. You can have the app stay connected, which uses more battery.',
    });
    return '$_temp0';
  }

  @override
  String meNoticeNotSupported(String services) {
    return 'This app does not support the push service of the distributor app on this phone. It supports $services. You can use another distributor app, or have this app stay connected, which uses more battery.';
  }

  @override
  String get meNoticeUseOwn => 'Let the app stay connected';

  @override
  String get meNoticeSteps =>
      'Two things to do so that notifications come in time';

  @override
  String get meNoticeBattery => 'Let the app work while the phone sleeps';

  @override
  String get meNoticeBatteryText =>
      'Tap here, and the phone asks you whether it may.';

  @override
  String get meNoticeBatteryDone => 'You have allowed this.';

  @override
  String meNoticeBackground(String names) {
    String _temp0 = intl.Intl.selectLogic(names, {
      'launch': 'Let the app launch by itself and run in the background',
      'start': 'Let the app start by itself',
      'sleep': 'Add the app to those that never sleep',
      'other': 'Turn on autostart and background activity',
    });
    return '$_temp0';
  }

  @override
  String meNoticeBackgroundText(String names) {
    String _temp0 = intl.Intl.selectLogic(names, {
      'launch': 'In “App launch” in the phone’s settings, turn off “Manage automatically” for U社, then turn on the three switches that appear.',
      'start': 'In the autostart settings of the phone, find U社 and turn its switch on.',
      'sleep': 'In the phone’s settings, tap the plus sign and choose U社.',
      'other': 'Some phones have switches of their own for this, under slightly different names, mostly on the page of this app in the phone’s settings. If yours has none, skip this.',
    });
    return '$_temp0';
  }

  @override
  String get meNoticeLate => 'If notifications come late or not at all';

  @override
  String get meNoticesMissing => 'Not working';

  @override
  String get meNoticesLate => 'May be late';
}
