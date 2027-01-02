// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'moving_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class MovingLocalizationsEn extends MovingLocalizations {
  MovingLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get movingTitle => 'Bring your messages over';

  @override
  String get movingTakeover =>
      'Your account is still on another phone. First bring your messages over, then start using it here: that logs the other phone out, and nothing more can come from it.';

  @override
  String get movingBack =>
      'You are logged in. Your earlier messages are not on this phone yet.';

  @override
  String get movingNotHeld =>
      'This phone does not have the encryption keys of the account, so it can neither read nor send encrypted messages. Bring them over in one of these ways.';

  @override
  String get movingMore => 'Get your earlier messages onto this phone.';

  @override
  String get movingWays => 'Choose a way';

  @override
  String get movingTakeoverStay =>
      'Do not close the app before that: if it stays closed for too long, this login is cancelled.';

  @override
  String get movingFile => 'With a backup file';

  @override
  String get movingFileText =>
      'It holds everything from before it was exported.';

  @override
  String get movingFileTakeoverText =>
      'Export one on the old phone, under “Me”, and open it here. It holds everything from before.';

  @override
  String get movingFileHere => 'Import the file you just used';

  @override
  String movingFileHereText(String date) {
    return 'It holds everything from before $date. You do not need the password again.';
  }

  @override
  String get movingServer => 'Restore from the server';

  @override
  String get movingServerText =>
      'Only what the server still keeps. Private messages that went from phone to phone were never there.';

  @override
  String get movingNone => 'None of these is left';

  @override
  String get movingNoneText => 'Set up encryption anew and start from here.';

  @override
  String get movingCame =>
      'Your messages are here. If something is missing, add it another way.';

  @override
  String get movingIsHere => 'Done';

  @override
  String get movingStart => 'Start';

  @override
  String get movingWithout => 'Start without the messages';

  @override
  String get movingWithoutTitle => 'Start without the messages?';

  @override
  String get movingWithoutText =>
      'The other phone is logged out at once. The messages on it stay there, to read and to export, but they cannot come straight to this phone any more.';

  @override
  String get movingWithoutKeys =>
      'The encryption keys have not come over either. Without them this phone can neither read nor send encrypted messages, private chats included.';

  @override
  String get movingCancel => 'Cancel the login';

  @override
  String get movingCancelTitle => 'Cancel the login?';

  @override
  String get movingCancelText =>
      'The account stays on the other phone, as before. If this phone had no messages of it before, the ones that have just come over are deleted.';

  @override
  String get movingLater => 'Later';

  @override
  String get movingLaterTitle => 'Leave it for later?';

  @override
  String movingLaterText(String page) {
    return 'You can also do this later: under “Me”, in “$page”.';
  }

  @override
  String get movingRestoreIntro =>
      'This gets back what the server still keeps: messages in communities, and private messages that went through it.';

  @override
  String get movingRestoreNot => 'What does not come back';

  @override
  String get movingRestoreDirect => 'Messages sent from phone to phone';

  @override
  String get movingRestoreDirectText =>
      'They were never on the server. Only the old phone and a backup file have them.';

  @override
  String get movingRestoreOld => 'Messages that are too old';

  @override
  String get movingRestoreOldText =>
      'The server deletes messages after some time, private ones often within days.';

  @override
  String get movingRestoreWho => 'Who wrote each message';

  @override
  String get movingRestoreWhoText =>
      'The app cannot check that for messages from the server, and says so in the chat. It can for those that come straight from your old phone or from a backup file.';

  @override
  String get movingRestoreContacts => 'Whom you checked in person';

  @override
  String get movingRestoreContactsText =>
      'This phone does not know, so check them again when you meet. Some earlier private chats may first ask you to confirm who the other person is.';

  @override
  String get movingRestoreSettings => 'Privacy settings';

  @override
  String get movingRestoreSettingsText =>
      'They are kept on the phone only, so set them again afterwards.';

  @override
  String get movingRestoreLocked =>
      'This gets back what the server still keeps: messages in communities, and private messages that went through it. They are encrypted, so choose a way to open them.';

  @override
  String get movingRecoveryNone => 'There is no working recovery key';

  @override
  String movingRecoveryNoneText(String hasPhone) {
    String _temp0 = intl.Intl.selectLogic(hasPhone, {
      'true': 'You can only confirm on your old phone, or use a backup file.',
      'other': 'You can only use a backup file, or set up encryption anew.',
    });
    return '$_temp0';
  }

  @override
  String movingSecret(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'Enter the recovery key',
      'password': 'Enter the recovery password',
      'other': 'Enter the recovery key or password',
    });
    return '$_temp0';
  }

  @override
  String movingSecretText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'The long line of characters that you wrote down or saved in a password manager when you set it up.',
      'password': 'The password that you chose for changing phones, not the login passphrase.',
      'other': 'The one that you kept for changing phones, not the login passphrase.',
    });
    return '$_temp0';
  }

  @override
  String movingSecretField(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'Recovery key',
      'password': 'Recovery password',
      'other': 'Recovery key or password',
    });
    return '$_temp0';
  }

  @override
  String get movingSecretKeyHint => 'Capital letters matter, spaces do not';

  @override
  String get movingRestoreGo => 'Restore';

  @override
  String get movingOldPhoneGo => 'Confirm on the old phone';

  @override
  String get movingRestoring => 'Restoring from the server';

  @override
  String get movingRestored => 'Restored';

  @override
  String get movingRestoredText =>
      'Your earlier messages appear as you open your chats and channels.';

  @override
  String get movingRestoredLocked => 'Earlier encrypted messages stay locked';

  @override
  String get movingRestoredLockedText =>
      'The server does not have the keys that open them. Only the old phone or a backup file does.';

  @override
  String get movingRestoredSettings =>
      'Your privacy settings did not come along';

  @override
  String get movingRestoredSettingsText =>
      'If you had turned on “Hide IP” or “Never through the server”, do so again in “Private chats and privacy”. Whom you have blocked comes from a list on your server. Look through “Blocked accounts” there too, in case somebody is missing or was added.';

  @override
  String get movingRestoredSettingsGo => 'Set them again';

  @override
  String get movingErrorKeyMalformed =>
      'This is not a whole recovery key: a character is missing or wrong.';

  @override
  String get movingErrorSecretWrong =>
      'That is not right. If you have changed the recovery key or password since, use the new one.';

  @override
  String get movingErrorIncomplete =>
      'The server does not have the encryption keys of the account, so trying again does not help. Use the old phone or a backup file.';

  @override
  String get movingErrorMismatch => 'The encryption keys do not match';

  @override
  String get movingErrorMismatchText =>
      'The ones kept on the server are not the ones that the account uses now. Somebody may have got into your account and set up encryption anew.';

  @override
  String get movingErrorMismatchGo => 'What to do';

  @override
  String get movingWait => 'Confirm on your old phone';

  @override
  String movingWaitText(String strip, String button) {
    return 'Open U社 on your old phone. At the top it says “$strip”. Tap that, then tap “$button”.';
  }

  @override
  String get movingWaiting => 'Waiting for the old phone';

  @override
  String get movingNoPhone => 'No old phone found';

  @override
  String get movingNoPhoneText =>
      'The account is not logged in on another phone, or that phone does not have the encryption keys either.';

  @override
  String get movingCompare => 'Same emoji, in the same order?';

  @override
  String get movingCompareText =>
      'Hold both phones side by side. They should show the same seven emoji. The drawings may differ, so go by the names. Answer on both phones within a minute.';

  @override
  String get movingSame => 'The same';

  @override
  String get movingDiffers => 'Different';

  @override
  String get movingOther => 'Now the other phone';

  @override
  String movingOtherText(String button) {
    return 'Tap “$button” there, too. Once you have done so on both, wait a moment and stay on this page.';
  }

  @override
  String get movingGiven => 'The new phone is confirmed';

  @override
  String get movingGivenText =>
      'It has the encryption keys now. Go on there, and stay logged in on this phone until you are done.';

  @override
  String get movingEnded => 'Not confirmed';

  @override
  String get movingEndedText =>
      'One of the phones cancelled it, or it took too long. Nothing has changed.';

  @override
  String get movingAgain => 'Try again';

  @override
  String get movingDiffered => 'The emoji differ, so this has stopped';

  @override
  String get movingDifferedText =>
      'Somebody may be in between the two phones. The encryption keys were not handed over.';

  @override
  String get movingDifferedNew =>
      'Do not try again on this network. Use the recovery key or a backup file, or come back on another network.';

  @override
  String get movingDifferedOld =>
      'If you are not logging in on a new phone, somebody has got into your account.';

  @override
  String get movingDifferedGo => 'See who is logging in';

  @override
  String get movingPhones => 'Changing phones';

  @override
  String get movingPhonesText =>
      'To move to another phone, log in to this account there and follow what it says. Stay logged in on this phone until you are done.';

  @override
  String get movingAskedStrip => 'A phone is waiting for you to confirm';

  @override
  String get movingAsked => 'Are you logging in on a new phone?';

  @override
  String get movingAskedText =>
      'A phone has logged in to your account and asks this one for the encryption keys. With them it can read all of your messages.';

  @override
  String get movingAskedCalled => 'Did somebody tell you to do this?';

  @override
  String movingAskedCalledText(String button) {
    return 'Whoever they say they are, and whatever the reason, tap “$button”. They want to read all of your messages.';
  }

  @override
  String get movingGive => 'Give the new phone the encryption keys';

  @override
  String get movingMe => 'It is me: compare the emoji';

  @override
  String get movingNotMe => 'Not me';

  @override
  String get movingAskedGone => 'That phone is no longer waiting';

  @override
  String get movingAskedGoneText =>
      'It cancelled, or it has waited too long. If you are logging in yourself, start again on that phone.';

  @override
  String movingEmoji(String number) {
    String _temp0 = intl.Intl.selectLogic(number, {
      '0': 'Dog',
      '1': 'Cat',
      '2': 'Lion',
      '3': 'Horse',
      '4': 'Unicorn',
      '5': 'Pig',
      '6': 'Elephant',
      '7': 'Rabbit',
      '8': 'Panda',
      '9': 'Rooster',
      '10': 'Penguin',
      '11': 'Turtle',
      '12': 'Fish',
      '13': 'Octopus',
      '14': 'Butterfly',
      '15': 'Flower',
      '16': 'Tree',
      '17': 'Cactus',
      '18': 'Mushroom',
      '19': 'Globe',
      '20': 'Moon',
      '21': 'Cloud',
      '22': 'Fire',
      '23': 'Banana',
      '24': 'Apple',
      '25': 'Strawberry',
      '26': 'Corn',
      '27': 'Pizza',
      '28': 'Cake',
      '29': 'Heart',
      '30': 'Smiley',
      '31': 'Robot',
      '32': 'Hat',
      '33': 'Glasses',
      '34': 'Wrench',
      '35': 'Santa',
      '36': 'Thumbs up',
      '37': 'Umbrella',
      '38': 'Hourglass',
      '39': 'Clock',
      '40': 'Gift',
      '41': 'Light bulb',
      '42': 'Book',
      '43': 'Pencil',
      '44': 'Paperclip',
      '45': 'Scissors',
      '46': 'Lock',
      '47': 'Key',
      '48': 'Hammer',
      '49': 'Telephone',
      '50': 'Flag',
      '51': 'Train',
      '52': 'Bicycle',
      '53': 'Airplane',
      '54': 'Rocket',
      '55': 'Trophy',
      '56': 'Ball',
      '57': 'Guitar',
      '58': 'Trumpet',
      '59': 'Bell',
      '60': 'Anchor',
      '61': 'Headphones',
      '62': 'Folder',
      '63': 'Pin',
      'other': '',
    });
    return '$_temp0';
  }

  @override
  String get movingWaitingNew => 'Waiting for the new phone';

  @override
  String get movingVerify => 'Compare emoji';

  @override
  String get movingPhone => 'Straight from the old phone';

  @override
  String get movingPhoneText =>
      'Put both phones side by side. All of your messages and keys come over.';

  @override
  String get movingSend => 'Send to the new phone';

  @override
  String get movingSendText =>
      'Side by side, with all of your messages and keys';

  @override
  String get movingShow => 'Scan this with your old phone';

  @override
  String movingShowText(String strip, String button) {
    return 'Connect both phones to the same Wi-Fi. Open U社 on your old phone, tap “$strip” at the top, then “$button”.';
  }

  @override
  String get movingShowCode => 'QR code for the old phone';

  @override
  String get movingShowAgain =>
      'That did not work. This is a new code: scan it once more.';

  @override
  String get movingThisPhone => 'ID of this phone';

  @override
  String get movingThisPhoneText =>
      'After scanning, the old phone shows the same ID. Let nobody but your own old phone scan this code.';

  @override
  String get movingConnecting => 'Connecting';

  @override
  String get movingConnectingOld => 'Connecting to the old phone';

  @override
  String get movingConnectingNew => 'Connecting to the new phone';

  @override
  String get movingDigits => 'Enter these digits on the new phone';

  @override
  String get movingDigitsText =>
      'They show the new phone that this is your old one. Enter them only on the phone in your hands, and tell nobody.';

  @override
  String get movingEnter => 'Enter the digits on your old phone';

  @override
  String get movingEnterText => 'Your old phone shows six digits now.';

  @override
  String get movingEnterField => 'Six digits';

  @override
  String get movingEnterWrong =>
      'That is not right. Look at your old phone once more.';

  @override
  String get movingNoDigits => 'No digits on your old phone?';

  @override
  String get movingNoDigitsText =>
      'Then something else has connected in its place, and somebody may be posing as it. Stop right away.';

  @override
  String get movingNoDigitsGo => 'No digits: stop';

  @override
  String get movingComing => 'Bringing everything over';

  @override
  String get movingGoing => 'Sending everything';

  @override
  String get movingStayBoth =>
      'Until it is done, leave both phones on this page, unlocked and close to each other.';

  @override
  String get movingAllHere => 'Everything is here';

  @override
  String movingAllHereText(int messages, int conversations, int files) {
    String _temp0 = intl.Intl.pluralLogic(
      conversations,
      locale: localeName,
      other: '$conversations chats and channels',
      one: '$conversations chat or channel',
    );
    String _temp1 = intl.Intl.pluralLogic(
      files,
      locale: localeName,
      other: ' Pictures, voice messages and files: $files.',
      zero: '',
    );
    return 'Messages: $messages, from $_temp0.$_temp1';
  }

  @override
  String get movingAllSent => 'Everything is on the new phone';

  @override
  String movingAllSentText(String button) {
    return 'Now tap “$button” there. This phone is logged out then. Its messages stay here, to read only.';
  }

  @override
  String movingAllSentStrip(String button) {
    return 'Everything is on the new phone. Tap “$button” there.';
  }

  @override
  String movingLeftOut(int count) {
    return 'Could not be read and left out: $count. Everything else is there.';
  }

  @override
  String get movingUpdate => 'This version of the app cannot read all of it';

  @override
  String get movingUpdateText =>
      'Do not start yet: update the app on this phone, then bring everything over from the old phone once more.';

  @override
  String get movingStopped => 'Stopped';

  @override
  String get movingStoppedText => 'Nothing was sent.';

  @override
  String get movingStoppedPart =>
      'What the new phone has got already stays there. Next time only the rest is sent.';

  @override
  String get movingBroken => 'The connection broke off';

  @override
  String get movingBrokenText =>
      'Nothing is lost on either phone. Start once more, and only the rest is sent.';

  @override
  String get movingFull => 'This phone is out of storage';

  @override
  String get movingFullText =>
      'What has come over so far stays. Free up some space and start once more, and only the rest is sent.';

  @override
  String get movingFar => 'The phones cannot reach each other';

  @override
  String get movingFarText =>
      'Connect them to the same Wi-Fi and scan again. Some networks, such as in hotels, keep phones apart: use another one, or a backup file.';

  @override
  String get movingRefusedNew => 'Not connected to your old phone';

  @override
  String get movingRefusedNewText =>
      'Something else has connected, or the digits were wrong three times. Somebody may be posing as your old phone. Nothing has come over.';

  @override
  String get movingRefusedOld => 'The new phone has refused';

  @override
  String get movingRefusedOldText =>
      'The digits were wrong three times, or this is not the phone that is logging in. Nothing was sent.';

  @override
  String get movingRefusedGo =>
      'Try again on another network, or use a backup file.';

  @override
  String get movingFailed => 'It did not work';

  @override
  String movingScanText(String way) {
    return 'On the new phone, log in to this account and choose “$way”. Then scan the code on its screen. Connect both phones to the same Wi-Fi.';
  }

  @override
  String get movingScanMissing => 'Use a backup file to change phones.';

  @override
  String get movingScanAgain => 'Scan again';

  @override
  String get movingOtherPhone => 'This is not the phone that is logging in';

  @override
  String get movingOtherPhoneText =>
      'Log in to this account on the new phone first, then scan the code on its screen. Nothing was sent.';

  @override
  String get movingVersions => 'The phones have different versions of the app';

  @override
  String get movingVersionsText =>
      'Update both to the latest one, then scan again.';

  @override
  String get movingNotCode => 'This is not the code of a new phone';

  @override
  String get movingNotCodeText =>
      'Scan the one on the screen of your own new phone.';

  @override
  String get movingSendAsk => 'Send everything to this phone?';

  @override
  String movingSendAskText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'All of your messages, the encryption keys and the key of the account go there. Whoever has that phone can read everything and log in to your account.',
      'other': 'All of your messages and the encryption keys go there. Whoever has that phone can read everything and write in your name.',
    });
    return '$_temp0';
  }

  @override
  String get movingNewPhone => 'ID of the new phone';

  @override
  String get movingNewPhoneText =>
      'It is that phone only if its screen shows the same ID.';

  @override
  String get movingSendCalled => 'Did somebody tell you to scan?';

  @override
  String get movingSendCalledText =>
      'Nobody has a reason to make you scan a code here, not even to “cancel a login”: whoever does wants all of your messages. The new phone must be in your own hands.';

  @override
  String get movingSendGo => 'It is in my hands: send';

  @override
  String get movingSendReason => 'Send messages and keys to the new phone';

  @override
  String get movingLocalNetwork => 'Is “Local Network” turned on?';

  @override
  String get movingLocalNetworkText =>
      'Without this permission an iPhone cannot reach the phone next to it. Turn it on in the phone’s settings.';
}
