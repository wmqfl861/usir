// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'keys_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class KeysLocalizationsEn extends KeysLocalizations {
  KeysLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get keysHeading => 'Key identity';

  @override
  String get keysIntro =>
      'No email address and no phone number. This phone makes a key, and whoever holds it is the account.';

  @override
  String get keysNew => 'Create a key identity';

  @override
  String get keysLogIn => 'Log in to one you have';

  @override
  String get keysNoNew =>
      'This server takes no new key identities at the moment. You can log in to one you have.';

  @override
  String get keysRisksHeading => 'Three things first';

  @override
  String get keysRisksIntro =>
      'A key identity has no “forgot password”. Read each of these and tick it before you go on.';

  @override
  String get keysRiskServer =>
      'The server keeps nothing that could bring the account back.';

  @override
  String get keysRiskBackup =>
      'If the phone is lost or the app is deleted and there is no backup, the account and its messages are lost.';

  @override
  String get keysRiskMakers =>
      'The people who make this app cannot bring them back either.';

  @override
  String get keysCreate => 'I understand, make the key';

  @override
  String get keysBackupHeading => 'Back up the key';

  @override
  String get keysBackupIntro =>
      'You can start once you have made a backup and checked it. Choose one of two ways.';

  @override
  String get keysBackupRiskTitle => 'Whoever gets the backup is you';

  @override
  String get keysBackupRisk =>
      'They can take this account over, and once they have, replacing the key does not bring it back. They can also register the same identity on another server, where contacts who have not seen a newer key of yours cannot tell the difference.';

  @override
  String get keysBackupWords => 'Write down 12 words';

  @override
  String get keysWordsHeading => 'Write these 12 words down in order';

  @override
  String get keysWordsIntro =>
      'On paper, kept where nobody else sees it. Take no screenshot or photo, and send them to nobody.';

  @override
  String get keysWordsWrong =>
      'One of the words was wrong. Compare what you wrote with the words here, one by one, and correct it. The next check asks for other places.';

  @override
  String get keysWordsDone => 'Done, check them';

  @override
  String get keysWordsToEnglish => 'Use English words';

  @override
  String get keysWordsToChinese => 'Use Chinese words';

  @override
  String get keysWordsChangeTitle => 'Change the language of the words?';

  @override
  String get keysWordsChangeText =>
      'This makes another key. The words you have written down so far are void, and you write down the new ones.';

  @override
  String get keysWordsChange => 'Make another key';

  @override
  String get keysQuizHeading => 'Check the words';

  @override
  String get keysQuizIntro =>
      'Look at your paper and fill in the words at these places.';

  @override
  String keysQuizWord(int number) {
    return 'Word $number';
  }

  @override
  String get keysQuizCheck => 'Check';

  @override
  String get keysRegisterHeading => 'The backup is good';

  @override
  String keysRegisterIntro(String server) {
    return 'The last step: register the account on $server.';
  }

  @override
  String get keysRegisterKeep =>
      'Keep the backup for good. With a new phone, or after installing the app again, it is what you log in with.';

  @override
  String get keysRegister => 'Register';

  @override
  String get keysWaitingTitle => 'A key identity is not registered yet';

  @override
  String keysWaitingText(String server) {
    return 'Its key is on this phone, to be registered on $server.';
  }

  @override
  String get keysWaitingGo => 'Continue';

  @override
  String get keysWaitingDrop => 'Delete it';

  @override
  String get keysDropTitle => 'Delete this key?';

  @override
  String get keysDropText =>
      'If the account was never registered, the words you have written down are worth nothing.';

  @override
  String keysHereText(String server) {
    return 'Your account is on $server. Log in with this key; you do not need the 12 words.';
  }

  @override
  String get keysHereDropText =>
      'The account is registered, and this may be the only phone with its key. Without the 12 words, the key file or a backup file, the account is lost once you delete it.';

  @override
  String get keysUnreadableTitle => 'There is a key here that cannot be read';

  @override
  String get keysUnreadableText =>
      'Nobody can use it any more. To use a key identity on this phone, delete it first. If you have a backup of it, you can log in with that afterwards.';

  @override
  String get keysUnreadableDropText =>
      'A key that cannot be read is of no use here. Without a backup of it, that account is lost.';

  @override
  String get keysNewer =>
      'A newer version of the app has left a key on this phone that this version cannot use. To use a key identity, update the app first.';

  @override
  String get keysLogInHeading => 'Enter your 12 words';

  @override
  String get keysLogInIntro => 'In the order you wrote them down.';

  @override
  String get keysWallet =>
      'Only enter words that this app gave you, never those of a cryptocurrency wallet. They look the same, but once entered here they stay on this phone and in its backups.';

  @override
  String get keysWordsLabel => '12 words';

  @override
  String keysWordsCount(int count) {
    return '$count of 12';
  }

  @override
  String keysWordUnknown(String word) {
    return '“$word” is not in the word list';
  }

  @override
  String keysWordsTooMany(int count) {
    return 'There are only 12 words, and these are $count';
  }

  @override
  String get keysWordsChecksum =>
      'These 12 words do not belong together: one is wrong, or their order is';

  @override
  String keysErrorNotRegistered(String server) {
    return 'No account on $server has these words. Check each word and their order, and whether you signed up on another server.';
  }

  @override
  String get keysErrorSuperseded =>
      'This account has replaced its key, and this backup is void. Use the one you made when you replaced it. If you never did, somebody else has taken the account over, and nobody can bring it back.';

  @override
  String keysErrorHistoryMissing(String server) {
    return 'These 12 words are correct. Their account has replaced its key, but $server has no record of that, so this phone cannot check which account it is, and has not logged in. Log in with a key file or backup file that you saved after replacing the key.';
  }

  @override
  String get keysErrorClock =>
      'The time on this phone is too far off for the server. Let the phone set its time automatically in its settings, then try again.';

  @override
  String get keysErrorDeleted =>
      'This account was deleted, or the operator of the server closed it. Its key can never be registered again.';

  @override
  String get keysErrorNoNew =>
      'This server takes no new key identities at the moment. The key stays on this phone, and you can register it later.';

  @override
  String get keysErrorDisabled =>
      'This server no longer lets anyone log in with a key identity.';

  @override
  String get keysErrorInviteRequired =>
      'A new account on this server needs an invite code. Please enter one.';

  @override
  String get keysErrorInviteInvalid =>
      'This invite code does not work: it is mistyped, expired or used up. Ask the operator for another one.';

  @override
  String get keysErrorWaiting =>
      'A key is still waiting on this phone. Go back to the first page and continue with it or delete it, then try again.';

  @override
  String get keysHereTitle => 'The account’s key is still on this phone';

  @override
  String get keysArchiveText =>
      'Log in with it, and the account is yours as before. The messages that cannot be opened are deleted from this phone then, and you get back what a backup file or the server still has.';

  @override
  String get keysHereLogIn => 'Log in with this key';

  @override
  String get keysArchiveStartOver =>
      'This deletes the key on this phone, too. Without the 12 words, the key file or a backup file, the account is lost.';

  @override
  String get keysErrorStoredSuperseded =>
      'This account has replaced its key, and the one on this phone is void. Log in with the backup you made when you replaced it. If you never did, somebody else has taken the account over, and nobody can bring it back.';

  @override
  String get keysErrorStoredUnreadable =>
      'The key on this phone is damaged. Log in with your 12 words, your key file or a backup file.';

  @override
  String get keysBackupFile => 'Save a key file';

  @override
  String get keysFileHeading => 'Save a key file';

  @override
  String get keysFileIntro =>
      'The file holds the key of your account, locked with a password that you choose. The file and the password together let you log in later.';

  @override
  String get keysFileApartTitle => 'Keep the file and the password apart';

  @override
  String get keysFileApart =>
      'Put the file where you can reach it without this phone, such as a computer or a cloud drive, and the password somewhere else. Whoever has both can log in to your account, so give them to nobody. If you forget the password, nobody can open the file.';

  @override
  String get keysFileSave => 'Save the file';

  @override
  String get keysFileSaved => 'I have saved it, check it';

  @override
  String get keysFileNotKept => 'The file is not saved yet.';

  @override
  String keysFileName(String date) {
    return 'U社 key file $date.usir';
  }

  @override
  String get keysFileCheckHeading => 'Check the key file';

  @override
  String get keysFileCheckIntro =>
      'Choose the file from where you have put it, and type the password again. The backup is good once it opens. If it does not, go back and save another one.';

  @override
  String get keysFileOther =>
      'This file opens, but it holds another key. Choose the one that you have just saved.';

  @override
  String get keysFileInstead => 'Use a key file instead';

  @override
  String get keysFileLogInHeading => 'Log in with a key file';

  @override
  String get keysFileLogInIntro =>
      'Choose the key file that you saved and enter its password. A backup file of a key identity works, too.';

  @override
  String get keysFileAccountHeading => 'Log in to this account?';

  @override
  String get keysFileAccount => 'Account';

  @override
  String get keysFileTime => 'File written';

  @override
  String get keysFileForeignTitle =>
      'Only log in with a file you saved yourself';

  @override
  String get keysFileForeign =>
      'If somebody gave you this file, you get into their account, and they can read everything you write there.';

  @override
  String get keysFileNoKeyHeading => 'You cannot log in with this file';

  @override
  String get keysFileNoKey =>
      'It is a backup of messages without the key of a key identity. Log in the way you did before, and import it after that.';

  @override
  String get keysFileServer => 'Server';

  @override
  String get keysCheckWordsHeading => 'Check your 12 words';

  @override
  String get keysCheckWordsIntro => 'Enter them from your paper, in order.';

  @override
  String get keysCheckFileIntro =>
      'Choose your key file from where you keep it, and enter its password.';

  @override
  String get keysFileAnother => 'Save another key file';

  @override
  String get keysBackupGood =>
      'It opens this account. Keep it where nobody else sees it.';

  @override
  String get keysBackupNext =>
      'It is the backup of your new key. Replacing the key is not finished yet, so keep the old backup, too.';

  @override
  String get keysBackupEarlier =>
      'This backup is void. It is from before you replaced the key, and it opens nothing any more: destroy it. Use the one that you made when you replaced the key.';

  @override
  String get keysBackupOtherWords =>
      'These 12 words belong to another key identity and do not open this account. Check them once more.';

  @override
  String get keysBackupOtherFile =>
      'This file holds the key of another key identity and does not open this account. Choose another file.';

  @override
  String get keysCheckWallet =>
      'Only enter words that this app gave you. Those of a cryptocurrency wallet look the same: never enter them here.';

  @override
  String get keysErrorOtherAccount =>
      'This backup is of another account. The phone still has the messages of the one before, so log in with the backup of that one.';

  @override
  String get keysReplace => 'Replace the key';

  @override
  String get keysReplaceIntro =>
      'If somebody else may have seen the 12 words or a key file, put a new key in the place of this one. The account stays the same, and so do the chats on this phone.';

  @override
  String get keysReplaceAfter => 'Once it is done';

  @override
  String get keysReplaceOld => 'Old backups stop working';

  @override
  String get keysReplaceOldText =>
      'The old 12 words and key files no longer log in. Old backup files only give back the chats in them, so make a new one.';

  @override
  String get keysReplacePhones => 'Other phones are logged out';

  @override
  String get keysReplacePhonesText =>
      'To go on using the account there, log in with the new backup.';

  @override
  String get keysReplaceContacts => 'Contacts have to confirm you again';

  @override
  String get keysReplaceContactsText =>
      'The app tells them. Whoever has checked your code in person has to do that again.';

  @override
  String get keysReplaceLimits => 'What a new key cannot do';

  @override
  String get keysReplaceTaken => 'Bring back an account that was taken over';

  @override
  String get keysReplaceTakenText =>
      'If whoever has the old key was first to replace it, the account is theirs.';

  @override
  String get keysReplaceElsewhere => 'Stop the old key on other servers';

  @override
  String get keysReplaceElsewhereText =>
      'They can still register the same identity there. Contacts who have seen your new key get a warning. The others cannot tell.';

  @override
  String get keysReplaceAltered => 'Find out whether a contact was swapped';

  @override
  String get keysReplaceAlteredText =>
      'They may have changed who your contacts are in the records of this account. Afterwards, check the contacts that matter in person.';

  @override
  String get keysReplaceUpdate => 'Update the app first';

  @override
  String get keysReplaceUpdateText =>
      'This account has been used with a newer version of the app. If you replace the key without updating, a new phone will not get back some earlier messages.';

  @override
  String get keysReplaceMake => 'Make a new key';

  @override
  String get keysReplaceBackupHeading => 'Back up the new key';

  @override
  String get keysReplaceBackupIntro =>
      'It can go in place once you have made a backup and checked it. Choose one of the two ways. Keep the old backup for now, and put the date on both so that you do not mix them up.';

  @override
  String get keysReplaceWaiting => 'New key not in place yet';

  @override
  String get keysReplaceWaitingText =>
      'It is only on this phone, and the account still uses the old one. Once you have made a backup of the new key and checked it, it can go in place.';

  @override
  String get keysReplaceDrop => 'Keep the old key';

  @override
  String get keysReplaceDropTitle => 'Drop the new key?';

  @override
  String get keysReplaceDropText =>
      'The account goes on with the old key. If you have made a backup of the new one, destroy it: it opens nothing, and you could mix it up with the old one.';

  @override
  String get keysReplaceDropped => 'Nothing was replaced. The old key stays';

  @override
  String keysReplaceLost(String drop) {
    return 'The new key is damaged on this phone and cannot be used. Tap “$drop”, then make another one.';
  }

  @override
  String get keysReplaceReady => 'Put the new key in place';

  @override
  String get keysReplaceReadyText =>
      'The backup is good. From here on there is no way back.';

  @override
  String get keysReplaceKeepOld => 'Keep the old backup a little longer';

  @override
  String get keysReplaceKeepOldText =>
      'Until the key is replaced, nobody can say which of the two logs in. Destroy the old one when this phone says that it is done.';

  @override
  String get keysReplaceGo => 'Put it in place now';

  @override
  String get keysReplacing => 'Replacing the key';

  @override
  String get keysReplacingText =>
      'It can take a few minutes. Stay online. You can leave this page: the phone goes on by itself and tells you when it is done. Until then, encrypted messages wait, and you need both the new backup and the old one.';

  @override
  String get keysReplacingSubmit => 'Telling the server';

  @override
  String get keysReplacingIdentity => 'Setting up encryption anew';

  @override
  String get keysReplacingMessages => 'Moving earlier messages to the new key';

  @override
  String get keysReplacingLost =>
      'The new key is damaged on this phone, which therefore cannot finish replacing the key. Log out, then log in with the new backup. If that does not work, use the one from before.';

  @override
  String get keysReplaceGoOn => 'See how far it is';

  @override
  String get keysReplaced => 'The new key is in place';

  @override
  String get keysReplacedText =>
      'Now only the new backup logs in to this account.';

  @override
  String get keysReplacedNext => 'What to do next';

  @override
  String get keysReplacedOld => 'Destroy the old backup';

  @override
  String get keysReplacedOldText =>
      'The old 12 words and key files open nothing any more.';

  @override
  String get keysReplacedFile => 'Make a new backup file';

  @override
  String get keysReplacedFileText =>
      'If you have made backup files before, delete them once you have a new one.';

  @override
  String get keysReplacedContacts => 'Check important contacts in person';

  @override
  String get keysReplacedContactsText =>
      'When you meet, scan each other’s codes. Then you both know that nobody is posing as the other.';

  @override
  String get keysReplaceConflict => 'Somebody was first to replace the key';

  @override
  String get keysReplaceConflictText =>
      'The account is theirs now, and nobody can bring it back. The chats on this phone can still be read, so keep what matters. Then tell your contacts some other way that this account is no longer you.';

  @override
  String get keysReplaceConflictYou => 'Was it you?';

  @override
  String get keysReplaceConflictYouText =>
      'Then log out on this phone and log in again with the backup that you made that time.';

  @override
  String get keysErrorChainFull =>
      'The key of this account has been replaced 64 times and cannot be replaced again. If you are still worried, only a new account helps.';

  @override
  String get keysReplaceRowText => 'If somebody may have seen a backup';

  @override
  String get keysReplaceRowWaiting => 'Not in place yet';

  @override
  String get keysReplaceRowHalf => 'Under way';

  @override
  String get keysBackupSaveAnother =>
      'If you cannot find the right one, save another key file on this phone.';
}
