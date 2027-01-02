// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'backup_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class BackupLocalizationsEn extends BackupLocalizations {
  BackupLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get backupPickFile => 'Choose a file';

  @override
  String get backupPickAnother => 'Tap to choose another file';

  @override
  String get backupPassword => 'The file’s password';

  @override
  String get backupNewPassword => 'Password';

  @override
  String get backupNewPasswordHint => 'At least 12 characters';

  @override
  String get backupNewPasswordFine => 'This password will do';

  @override
  String get backupNewPasswordSimple =>
      'Too easy to guess: use more than digits, and more than two different characters';

  @override
  String get backupNewPasswordAgain => 'Type it again';

  @override
  String get backupNewPasswordDiffers => 'Not the same as above';

  @override
  String get backupGenerate => 'Make one up for me';

  @override
  String get backupGeneratedTitle => 'Your password';

  @override
  String get backupGeneratedHint =>
      'Write it down, or save it in a password manager. Once you leave this page, you cannot see it again.';

  @override
  String get backupGenerateAnother => 'Another one';

  @override
  String get backupOwnPassword => 'Choose my own';

  @override
  String backupTypeBack(int count) {
    return 'Type its last $count characters';
  }

  @override
  String get backupErrorNotABackup =>
      'This app did not write this file. Choose another one.';

  @override
  String get backupErrorWrongPassword =>
      'The password is wrong. If you are sure it is right, the file is damaged.';

  @override
  String get backupErrorDamaged =>
      'The file is damaged or incomplete and cannot be read.';

  @override
  String get backupErrorNewer =>
      'A newer version of the app wrote this file. Update the app to open it.';

  @override
  String get backupErrorNoKey =>
      'There is no key of a key identity in this file.';

  @override
  String get backupErrorWeak =>
      'This password is too easy to guess. Choose another one.';

  @override
  String get backupErrorUnreadable =>
      'This file cannot be read. If it is in cloud storage, download it to the phone first, then choose it again.';

  @override
  String get backupErrorSecretReused =>
      'You have used this password before, or tried it to get your account back. Choose a new one.';

  @override
  String get backupTitle => 'Chat backup and transfer';

  @override
  String get backupFiles => 'Backup files';

  @override
  String get backupFilesText =>
      'A backup file has all the messages on this phone in it, locked with a password. You can import it on a new phone, or open it to read even when the account is gone.';

  @override
  String get backupExport => 'Export a backup file';

  @override
  String get backupOpen => 'Open a backup file';

  @override
  String get backupOpenRowText =>
      'Import it into this account, or just read it';

  @override
  String get backupOpenReadText => 'You can read it without logging in';

  @override
  String get backupLists => 'Lists';

  @override
  String get backupContacts => 'Export contacts and communities';

  @override
  String get backupContactsRowText =>
      'A text that anyone can open, not encrypted';

  @override
  String get backupExportIntro =>
      'This writes the messages, settings and keys on this phone into one file, locked with a password of yours.';

  @override
  String get backupExportReadOnlyIntro =>
      'This writes the messages on this phone into one file, locked with a password of yours.';

  @override
  String get backupOnlyRead => 'You will only be able to read this file';

  @override
  String get backupOnlyReadNotHeld =>
      'This phone does not have the encryption keys of the account yet. Better bring them over first, from the old phone, another backup file or the server.';

  @override
  String get backupOnlyReadNotReady =>
      'The encryption of the account is still being set up, which needs the server. Better wait until that is done, then export.';

  @override
  String get backupOnlyReadLoggedOut =>
      'The account is no longer logged in on this phone, so its encryption keys do not go into the file. If you can log in again, better do that first, then export.';

  @override
  String get backupOnlyReadNoKey =>
      'The key of the account is not on this phone, or cannot be read, so it cannot go into the file.';

  @override
  String get backupSecret => 'Share neither the file nor the password';

  @override
  String backupSecretText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'Whoever has both can read everything and log in to your account.',
      'read': 'Whoever has both can read everything.',
      'other':
          'Whoever has both can read everything, and has ways to pass for you.',
    });
    return '$_temp0 If you forget the password, nobody can open the file.';
  }

  @override
  String backupLeakedText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': 'Replace your key',
      'other': 'Set up encryption anew',
    });
    return 'If somebody learns the password later, exporting again with another one does not help, since it still opens this file. $_temp0 then, and delete this file.';
  }

  @override
  String get backupExportGo => 'Export';

  @override
  String get backupExporting => 'Exporting';

  @override
  String get backupStay =>
      'Stay on this page until it is done, and do not lock the phone.';

  @override
  String get backupStageCheck => 'Checking the file';

  @override
  String get backupStageKeys => 'Working on the keys';

  @override
  String get backupStageMessages => 'Working on the messages';

  @override
  String get backupStageFiles => 'Working on the pictures and files';

  @override
  String backupProgress(String done, String total) {
    return '$done of $total';
  }

  @override
  String get backupStop => 'Stop';

  @override
  String get backupKeepHeading => 'One more step: save the file';

  @override
  String get backupKeepText =>
      'The file is ready, but it is still inside the app and is gone when you leave this page. Put it where you can reach it without this phone, such as a computer or a cloud drive.';

  @override
  String get backupKeep => 'Choose where to save it';

  @override
  String backupFileName(String date) {
    return 'U社 backup $date.usir';
  }

  @override
  String get backupNotKept => 'The file is not saved yet.';

  @override
  String get backupDropTitle => 'Leave without saving?';

  @override
  String get backupDropText =>
      'The file is not saved yet. It is gone when you leave.';

  @override
  String get backupDrop => 'Leave';

  @override
  String get backupSaved => 'The backup file is saved';

  @override
  String backupSavedCount(int messages, int conversations, int files) {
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
    return 'Messages in it: $messages, from $_temp0.$_temp1';
  }

  @override
  String get backupNoSpace => 'This backup file does not fit on the phone';

  @override
  String get backupNoSpaceText =>
      'The pictures, voice messages and files go into it, too, and take up a lot of space. Free up some and export again, or leave them out this time.';

  @override
  String get backupNoSpaceMove =>
      'If you are changing phones, put both side by side instead: sending everything straight across takes no space here.';

  @override
  String get backupWithoutFiles => 'Export without pictures and files';

  @override
  String get backupSavedWithoutFiles =>
      'The pictures, voice messages and files are not in it this time. Once you have freed up some space, export another one that has them.';

  @override
  String backupSavedLeftOut(int count) {
    return 'Could not be read and left out: $count. Everything else is in the file.';
  }

  @override
  String get backupSavedElsewhere => 'Do not keep it only on this phone';

  @override
  String get backupSavedElsewhereText =>
      'If you lose the phone, you lose the file. Copy it to a computer or a cloud drive, too.';

  @override
  String get backupSavedAgain => 'Export another one from time to time';

  @override
  String get backupSavedAgainText =>
      'New messages do not go into it on their own.';

  @override
  String get backupOpenIntro =>
      'Choose the file and enter its password. You see whose it is before you decide what to do with it.';

  @override
  String get backupOpenGo => 'Open';

  @override
  String get backupOf => 'The backup file is open';

  @override
  String get backupOfKey => 'This is a key file';

  @override
  String get backupOfKeyText =>
      'It has only an identity in it, and no messages.';

  @override
  String get backupAccount => 'Account';

  @override
  String get backupTime => 'Exported';

  @override
  String get backupImport => 'Import into this account';

  @override
  String get backupImportText =>
      'Importing changes nothing that is on this phone. It only adds what is missing.';

  @override
  String get backupImportOwn => 'Only import files that you exported yourself';

  @override
  String get backupImportOwnText =>
      'If somebody told you the password, do not import the file, just read it: everything in it may be made up.';

  @override
  String get backupBefore => 'This was exported before you replaced your key';

  @override
  String get backupBeforeText =>
      'Only the messages can be imported. Whoever has the old key could write such a file, too, so the messages will be marked: nothing proves who sent them.';

  @override
  String get backupRead => 'Just read it';

  @override
  String get backupUnknown => 'You can only read this file';

  @override
  String get backupUnknownSignedOut =>
      'To import the messages, log in to this account first.';

  @override
  String get backupUnknownOther => 'There is another account on this phone.';

  @override
  String get backupUnknownLoggedOut =>
      'To import the messages, log in again first.';

  @override
  String get backupUnknownKeys =>
      'The keys in it are not those that the account uses now, for example because encryption was set up anew later.';

  @override
  String get backupImporting => 'Importing';

  @override
  String get backupDamagedTitle => 'The file is damaged or not complete';

  @override
  String get backupDamagedText =>
      'Nothing after the damaged part can be read. What comes before it can still be imported.';

  @override
  String get backupDamagedGo => 'Import the good part';

  @override
  String get backupImported => 'Import finished';

  @override
  String backupImportedCount(int messages, int conversations, int files) {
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
    return 'Messages of the file that are on this phone now: $messages, from $_temp0.$_temp1';
  }

  @override
  String backupImportedLeftOut(int count) {
    return 'Could not be read and left out: $count. Everything else is here.';
  }

  @override
  String get backupImportedUpdate =>
      'This version of the app cannot read all of it';

  @override
  String get backupImportedUpdateText =>
      'Update the app, then import the file once more.';

  @override
  String backupImportedUnsent(int count) {
    return 'Messages not sent yet: $count';
  }

  @override
  String get backupImportedUnsentText =>
      'They wait in their chats and channels. Look at each one before you send it: it may be out of date, or the old phone may have sent it since.';

  @override
  String get backupReading => 'Opening';

  @override
  String get backupArchive => 'Archive';

  @override
  String backupArchiveOf(String date, String account) {
    return 'Archive, exported $date, of $account';
  }

  @override
  String get backupArchiveText =>
      'This comes out of a backup file. It has nothing to do with your account, uses no network, and is only for reading.\n\nWhoever wrote the file could put anything into it, so it proves nothing about who sent a message.';

  @override
  String get backupArchiveEmpty => 'There are no messages in it';

  @override
  String get backupArchivePart =>
      'The file is damaged: nothing after the damaged part is here.';

  @override
  String get backupArchiveFileDamaged =>
      'The backup file is damaged here, so this cannot be read.';

  @override
  String backupArchiveLeftOut(int count) {
    return 'Could not be read and left out: $count.';
  }

  @override
  String get backupArchiveUpdate =>
      'Update the app, then open the file once more.';

  @override
  String get backupAgain => 'Export another copy';

  @override
  String get backupAgainIntro =>
      'This writes the messages of this archive into another file, locked with a new password.';

  @override
  String get backupAgainKeep => 'Keep the original file';

  @override
  String get backupAgainKeepText =>
      'The new one is only for reading, too. Only the original can be imported into the account.';

  @override
  String get backupContactsIntro =>
      'This writes your contacts and communities into a text, each with its link. You can find them again with it even when the account or its server is gone.';

  @override
  String get backupContactsOpen => 'This text is not encrypted';

  @override
  String get backupContactsOpenText =>
      'Whoever opens it sees who you are in touch with and which communities you are in. Put it where only you can open it.';

  @override
  String backupContactsName(String date) {
    return 'U社 contacts and communities $date.txt';
  }

  @override
  String backupContactsSaved(int contacts, int communities) {
    return 'Saved. Contacts: $contacts, communities: $communities';
  }

  @override
  String get backupErrorNoMemory =>
      'The phone is short of memory. Close other apps and try again.';

  @override
  String get backupErrorNotOwn =>
      'This file cannot be imported. You can only read it.';

  @override
  String get backupErrorHalfReplaced =>
      'Your key is being replaced. You can export once that is done.';

  @override
  String get backupLogIn => 'Log in with it';

  @override
  String get backupKeyFileGood =>
      'It is a key file of this account. It opens, and it is a good one. Use it when you change phones or log in again.';

  @override
  String get backupStopped =>
      'Stopped. What was imported stays. Import the file again to add the rest.';

  @override
  String get backupErrorImportFull =>
      'This phone is out of storage. What was imported so far stays: free up some space and import the file again, and only the rest is added.';

  @override
  String get backupFilesLeft => 'All messages are on this phone';

  @override
  String backupFilesLeftIntro(String why) {
    String _temp0 = intl.Intl.selectLogic(why, {
      'noSpace': ': this phone has no space for them',
      'interrupted': ': the connection broke off',
      'other': '',
    });
    return 'Some pictures, voice messages and files are missing$_temp0.';
  }

  @override
  String get backupFilesLeftMissing => 'Still missing';

  @override
  String backupFilesLeftSize(String size) {
    return 'About $size';
  }

  @override
  String backupFilesLeftText(String why, String from) {
    String _temp0 = intl.Intl.selectLogic(why, {
      'noSpace': 'Free up some space and try again',
      'other': 'Try again',
    });
    String _temp1 = intl.Intl.selectLogic(from, {
      'file': 'in the file, so do not delete that yet',
      'other': 'on the old phone, so do not erase that yet',
    });
    return '$_temp0: only the missing ones are added. You can also go on without them. They are still $_temp1.';
  }

  @override
  String get backupFilesLeftAgain => 'Try again';

  @override
  String get backupFilesLeftGo => 'Go on without them';

  @override
  String backupArchiveFileName(String date) {
    return 'U社 archive $date.usir';
  }

  @override
  String get backupArchiveChat => 'Private chat';

  @override
  String get backupArchiveNameless => 'No name';

  @override
  String get backupFirst => 'Export a backup file first';

  @override
  String get backupFirstLogOut =>
      'Some messages are only on this phone. With the file you can get them back on another one.';

  @override
  String get backupFirstLogOutKey =>
      'Some messages are only on this phone. A file that you export after logging out can only be read, not imported.';

  @override
  String get backupFirstDelete =>
      'The file still opens when the account is gone, and you can read your messages.';

  @override
  String get backupReadOnly => 'Export messages and contacts';

  @override
  String get backupOpenWelcome => 'Open a backup file (no login needed)';

  @override
  String get backupImportedPart =>
      'The file is damaged: nothing after the damaged part was imported.';

  @override
  String get backupUnknownDeleted =>
      'The server no longer has this account, so there is nowhere to import its messages.';

  @override
  String get backupBringOver => 'From a backup file or from the server';

  @override
  String get backupNotChecked =>
      'It is not known yet whether it can be imported';

  @override
  String get backupNotCheckedText =>
      'The server has to say first whether the keys in it are those that the account uses now.';

  @override
  String backupContactsTitle(String time) {
    return 'Contacts and communities from U社, written down on $time.\nOpen a link on a phone with U社 to find them again.';
  }

  @override
  String get backupContactsPeople => 'Contacts';

  @override
  String get backupContactsCommunities => 'Communities';

  @override
  String get backupContactsNobody =>
      'You have no contacts yet and are in no community, so there is nothing to write down.';
}
