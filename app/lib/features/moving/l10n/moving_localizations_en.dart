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
      'Don’t close the app before that: if it stays closed for too long, this login is cancelled.';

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
  String get movingNoneText => 'Set up encryption anew and start from here';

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
      'The other phone is logged out at once. The messages on it stay there, to read and to export, but they can’t come straight to this phone any more.';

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
  String get movingRestoreContacts => 'Which contacts you had confirmed';

  @override
  String get movingRestoreContactsText =>
      'This phone does not know. Each earlier private chat asks you again, and whoever you checked in person has to be checked again.';

  @override
  String get movingRestoreLocked =>
      'This gets back what the server still keeps: messages in communities, and private messages that went through it. They are encrypted, so choose a way to open them.';

  @override
  String get movingRecoveryNone => 'This account has no recovery key';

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
      'Hold both phones side by side. They should show the same seven emoji. The drawings may differ, so go by the names.';

  @override
  String get movingSame => 'The same';

  @override
  String get movingDiffers => 'Different';

  @override
  String get movingOther => 'Now the other phone';

  @override
  String movingOtherText(String button) {
    return 'Tap “$button” there, too.';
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
  String get movingMe => 'It’s me: compare the emoji';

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
}
