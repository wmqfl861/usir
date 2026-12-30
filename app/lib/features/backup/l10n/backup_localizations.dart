// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'backup_localizations_en.dart';
import 'backup_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of BackupLocalizations
/// returned by `BackupLocalizations.of(context)`.
///
/// Applications need to include `BackupLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/backup_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: BackupLocalizations.localizationsDelegates,
///   supportedLocales: BackupLocalizations.supportedLocales,
///   home: MyApplicationHome(),
/// );
/// ```
///
/// ## Update pubspec.yaml
///
/// Please make sure to update your pubspec.yaml to include the following
/// packages:
///
/// ```yaml
/// dependencies:
///   # Internationalization support.
///   flutter_localizations:
///     sdk: flutter
///   intl: any # Use the pinned version from flutter_localizations
///
///   # Rest of dependencies
/// ```
///
/// ## iOS Applications
///
/// iOS applications define key application metadata, including supported
/// locales, in an Info.plist file that is built into the application bundle.
/// To configure the locales supported by your app, you’ll need to edit this
/// file.
///
/// First, open your project’s ios/Runner.xcworkspace Xcode workspace file.
/// Then, in the Project Navigator, open the Info.plist file under the Runner
/// project’s Runner folder.
///
/// Next, select the Information Property List item, select Add Item from the
/// Editor menu, then select Localizations from the pop-up menu.
///
/// Select and expand the newly-created Localizations item then, for each
/// locale your application supports, add a new item and select the locale
/// you wish to add from the pop-up menu in the Value field. This list should
/// be consistent with the languages listed in the BackupLocalizations.supportedLocales
/// property.
abstract class BackupLocalizations {
  BackupLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static BackupLocalizations of(BuildContext context) {
    return Localizations.of<BackupLocalizations>(context, BackupLocalizations)!;
  }

  static const LocalizationsDelegate<BackupLocalizations> delegate =
      _BackupLocalizationsDelegate();

  /// A list of this localizations delegate along with the default localizations
  /// delegates.
  ///
  /// Returns a list of localizations delegates containing this delegate along with
  /// GlobalMaterialLocalizations.delegates.
  ///
  /// Additional delegates can be added by appending to this list in
  /// MaterialApp. This list does not have to be used at all if a custom list
  /// of delegates is preferred or required.
  static const List<LocalizationsDelegate<dynamic>> localizationsDelegates =
      <LocalizationsDelegate<dynamic>>[
        delegate,
        ...GlobalMaterialLocalizations.delegates,
      ];

  /// A list of this localizations delegate's supported locales.
  static const List<Locale> supportedLocales = <Locale>[
    Locale('en'),
    Locale('zh'),
  ];

  /// Opens the system’s dialog to choose a file
  ///
  /// In zh, this message translates to:
  /// **'选文件'**
  String get backupPickFile;

  /// Below the name of the file that the user has chosen; a tap opens the dialog again
  ///
  /// In zh, this message translates to:
  /// **'点一下，换别的文件'**
  String get backupPickAnother;

  /// Label of the field for the password of a file that exists
  ///
  /// In zh, this message translates to:
  /// **'文件的密码'**
  String get backupPassword;

  /// Label of the field for a password that the user makes up
  ///
  /// In zh, this message translates to:
  /// **'密码'**
  String get backupNewPassword;

  /// Below that field, until the password will do
  ///
  /// In zh, this message translates to:
  /// **'至少 12 个字符'**
  String get backupNewPasswordHint;

  /// Below that field, once the password will do
  ///
  /// In zh, this message translates to:
  /// **'这个密码可以用'**
  String get backupNewPasswordFine;

  /// Error below that field
  ///
  /// In zh, this message translates to:
  /// **'太好猜了：不要只用数字，也不要只用一两个字符'**
  String get backupNewPasswordSimple;

  /// Label of the field for the same password once more
  ///
  /// In zh, this message translates to:
  /// **'再输一遍'**
  String get backupNewPasswordAgain;

  /// Error below that field
  ///
  /// In zh, this message translates to:
  /// **'和上面的不一样'**
  String get backupNewPasswordDiffers;

  /// Button: the app makes up a password
  ///
  /// In zh, this message translates to:
  /// **'替我生成一个'**
  String get backupGenerate;

  /// Above the password that the app has made up
  ///
  /// In zh, this message translates to:
  /// **'你的密码'**
  String get backupGeneratedTitle;

  /// Below the password that the app has made up
  ///
  /// In zh, this message translates to:
  /// **'抄下来，或者存进密码管理器。离开这一页就看不到了。'**
  String get backupGeneratedHint;

  /// Button: the app makes up another password
  ///
  /// In zh, this message translates to:
  /// **'换一个'**
  String get backupGenerateAnother;

  /// Button: goes back to the fields for a password of the user’s own
  ///
  /// In zh, this message translates to:
  /// **'自己想一个'**
  String get backupOwnPassword;

  /// Label of the field where the user types the end of a password or key that the app has made up, to show that they have it
  ///
  /// In zh, this message translates to:
  /// **'输入最后 {count} 个字符，确认已经记下'**
  String backupTypeBack(int count);

  /// Error: the file is no backup file and no key file
  ///
  /// In zh, this message translates to:
  /// **'这不是这个 App 存的文件。请重新选一个。'**
  String get backupErrorNotABackup;

  /// Error when opening a file
  ///
  /// In zh, this message translates to:
  /// **'密码不对。确定没有输错的话，就是文件坏了。'**
  String get backupErrorWrongPassword;

  /// Error when opening a file
  ///
  /// In zh, this message translates to:
  /// **'文件坏了或者不完整，读不出来。'**
  String get backupErrorDamaged;

  /// Error when opening a file
  ///
  /// In zh, this message translates to:
  /// **'这个文件是更新版本的 App 存的。请更新 App 再打开。'**
  String get backupErrorNewer;

  /// Error: the file is a backup without the key of a key identity
  ///
  /// In zh, this message translates to:
  /// **'这个文件里没有密钥身份的密钥。'**
  String get backupErrorNoKey;

  /// Error when writing a file
  ///
  /// In zh, this message translates to:
  /// **'这个密码太好猜了，请换一个。'**
  String get backupErrorWeak;

  /// The phone could not read the file that the user chose.
  ///
  /// In zh, this message translates to:
  /// **'这个文件读不出来。它要是在网盘里，先下载到手机上再选。'**
  String get backupErrorUnreadable;

  /// The account has or had the new recovery password already, or the user has typed it on this phone to get the account back
  ///
  /// In zh, this message translates to:
  /// **'这个密码以前用过，或者恢复时试过，不能再用。换一个新的。'**
  String get backupErrorSecretReused;

  /// Title of the page with backup files and the ways to a new phone, and the row that opens it. There is a page “Account and backup” beside it, which is about the keys
  ///
  /// In zh, this message translates to:
  /// **'聊天记录和换手机'**
  String get backupTitle;

  /// Heading above exporting and opening a backup file
  ///
  /// In zh, this message translates to:
  /// **'备份文件'**
  String get backupFiles;

  /// Below the rows under backupFiles
  ///
  /// In zh, this message translates to:
  /// **'备份文件里是这台手机上的全部聊天记录，用密码锁着。换手机时可以导入到新手机上；账号以后不在了，也能打开来看。'**
  String get backupFilesText;

  /// Button and heading: writes everything on this phone to a file
  ///
  /// In zh, this message translates to:
  /// **'导出备份文件'**
  String get backupExport;

  /// Button and heading: opens a backup file that the user has
  ///
  /// In zh, this message translates to:
  /// **'打开备份文件'**
  String get backupOpen;

  /// Below backupOpen in a list, for a phone with an account
  ///
  /// In zh, this message translates to:
  /// **'导入到这个账号，或者只打开来看'**
  String get backupOpenRowText;

  /// Below backupOpen where nobody is logged in
  ///
  /// In zh, this message translates to:
  /// **'不用登录也能看'**
  String get backupOpenReadText;

  /// Heading above exporting the contacts and communities
  ///
  /// In zh, this message translates to:
  /// **'名单'**
  String get backupLists;

  /// Button and heading: writes the contacts and communities to a text file
  ///
  /// In zh, this message translates to:
  /// **'导出联系人和社群'**
  String get backupContacts;

  /// Below backupContacts in a list
  ///
  /// In zh, this message translates to:
  /// **'一份谁都打得开的文本，不加密'**
  String get backupContactsRowText;

  /// Below backupExport on its page
  ///
  /// In zh, this message translates to:
  /// **'把这台手机上的聊天记录、设置和密钥都写进一个文件，用你设的密码锁着。'**
  String get backupExportIntro;

  /// Below backupExport on its page, when the file will have no keys in it
  ///
  /// In zh, this message translates to:
  /// **'把这台手机上的聊天记录都写进一个文件，用你设的密码锁着。'**
  String get backupExportReadOnlyIntro;

  /// Above why the file that is exported now can never be imported
  ///
  /// In zh, this message translates to:
  /// **'这份文件以后只能看，不能导入'**
  String get backupOnlyRead;

  /// Below backupOnlyRead: a new phone that does not have the encryption keys of the account yet
  ///
  /// In zh, this message translates to:
  /// **'这台手机上还没有账号的加密密钥。最好先从旧手机、别的备份文件或者服务器把它带过来，再导出。'**
  String get backupOnlyReadNotHeld;

  /// Below backupOnlyRead: the core library is still making the encryption keys of a new account
  ///
  /// In zh, this message translates to:
  /// **'还在为这个账号准备加密，连上服务器就好。最好等好了再导出。'**
  String get backupOnlyReadNotReady;

  /// Below backupOnlyRead: the login of an account without a key of its own is over, and only its messages are still on this phone
  ///
  /// In zh, this message translates to:
  /// **'账号在这台手机上已经没有登录，它的加密密钥跟着登录一起没有了。能重新登录的话，最好先登录再导出。'**
  String get backupOnlyReadLoggedOut;

  /// Below backupOnlyRead: the phone of a key identity that does not have its key any more, or cannot read it
  ///
  /// In zh, this message translates to:
  /// **'这台手机上没有账号的密钥，或者读不出来，写不进文件里。'**
  String get backupOnlyReadNoKey;

  /// Above backupSecretText
  ///
  /// In zh, this message translates to:
  /// **'文件和密码都不要给别人'**
  String get backupSecret;

  /// On exporting a backup file. key: the account is a key identity; other: a regular account; read: there are no keys in the file
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, key{两样都拿到的人什么都看得到，还能登录你的账号。} read{两样都拿到的人什么都看得到。} other{两样都拿到的人什么都看得到，还有办法冒充你。}}忘了密码，文件就打不开了，谁也没有办法。'**
  String backupSecretText(String kind);

  /// After backupSecretText: what helps when somebody else learns the password later. key: the account is a key identity; other: a regular account
  ///
  /// In zh, this message translates to:
  /// **'以后要是密码被人知道了，换个密码重新导出没有用，原来的文件照样打得开：{kind, select, key{要更换密钥} other{要重新设置加密}}，再把原来的文件删掉。'**
  String backupLeakedText(String kind);

  /// Button that starts writing the file
  ///
  /// In zh, this message translates to:
  /// **'导出'**
  String get backupExportGo;

  /// Heading while the file is written
  ///
  /// In zh, this message translates to:
  /// **'正在导出'**
  String get backupExporting;

  /// Below the heading while something takes a while that stops when the app is closed
  ///
  /// In zh, this message translates to:
  /// **'做完以前，不要离开这一页，也不要锁屏。'**
  String get backupStay;

  /// What is going on: the file is read once before anything is taken from it
  ///
  /// In zh, this message translates to:
  /// **'正在检查文件'**
  String get backupStageCheck;

  /// What is going on: the keys are written or read
  ///
  /// In zh, this message translates to:
  /// **'正在处理密钥'**
  String get backupStageKeys;

  /// What is going on: the messages are written or read
  ///
  /// In zh, this message translates to:
  /// **'正在处理聊天记录'**
  String get backupStageMessages;

  /// What is going on: the pictures, voice messages and files of the messages are written or read
  ///
  /// In zh, this message translates to:
  /// **'正在处理图片和文件'**
  String get backupStageFiles;

  /// How much of the file is done, such as "12 MB of 80 MB"
  ///
  /// In zh, this message translates to:
  /// **'{done}，共 {total}'**
  String backupProgress(String done, String total);

  /// Button that stops writing or reading a file
  ///
  /// In zh, this message translates to:
  /// **'停下'**
  String get backupStop;

  /// Heading: the file is written, and the user has to put it somewhere
  ///
  /// In zh, this message translates to:
  /// **'还差一步：把文件存下来'**
  String get backupKeepHeading;

  /// Below backupKeepHeading
  ///
  /// In zh, this message translates to:
  /// **'文件写好了，但是还在 App 里，离开这一页就没有了。存到没有这台手机也拿得到的地方，例如电脑或者网盘。'**
  String get backupKeepText;

  /// Button that opens the dialog of the system for choosing where a file goes
  ///
  /// In zh, this message translates to:
  /// **'选地方存'**
  String get backupKeep;

  /// Suggested name of a backup file
  ///
  /// In zh, this message translates to:
  /// **'U社备份 {date}.usir'**
  String backupFileName(String date);

  /// The user closed the dialog of the system without saving the file
  ///
  /// In zh, this message translates to:
  /// **'文件还没有存下来。'**
  String get backupNotKept;

  /// Question when the user leaves without having saved the file
  ///
  /// In zh, this message translates to:
  /// **'不存了？'**
  String get backupDropTitle;

  /// Below backupDropTitle
  ///
  /// In zh, this message translates to:
  /// **'文件还没有存下来，离开就没有了。'**
  String get backupDropText;

  /// Button that leaves without saving the file
  ///
  /// In zh, this message translates to:
  /// **'离开'**
  String get backupDrop;

  /// Heading: the backup file is where the user wants it
  ///
  /// In zh, this message translates to:
  /// **'备份文件存好了'**
  String get backupSaved;

  /// Below backupSaved: what is in the file
  ///
  /// In zh, this message translates to:
  /// **'里面有 {messages} 条消息，来自 {conversations} 个聊天和频道{files, plural, =0{} other{，还有 {files} 个图片、语音和文件}}。'**
  String backupSavedCount(int messages, int conversations, int files);

  /// Title of the notice on the page that exports: the pictures and files of the messages would go into the file, too, and there is no space for them
  ///
  /// In zh, this message translates to:
  /// **'这台手机放不下这份备份文件'**
  String get backupNoSpace;

  /// Below backupNoSpace
  ///
  /// In zh, this message translates to:
  /// **'图片、语音和文件也要写进去，很占地方。腾出一些地方再导出，或者这一次不带它们。'**
  String get backupNoSpaceText;

  /// Below backupNoSpaceText, when the file is one of the account and not another one of an archive
  ///
  /// In zh, this message translates to:
  /// **'要换手机的话，把两台手机放在一起直接传，不占这台手机的地方。'**
  String get backupNoSpaceMove;

  /// Button below backupNoSpaceText: writes the file with everything but the pictures, voice messages and files
  ///
  /// In zh, this message translates to:
  /// **'不带图片和文件导出'**
  String get backupWithoutFiles;

  /// Notice after the user has exported without the pictures and files (backupWithoutFiles)
  ///
  /// In zh, this message translates to:
  /// **'图片、语音和文件这次没有写进去。腾出地方以后，再导出一份带上它们的。'**
  String get backupSavedWithoutFiles;

  /// Notice: some messages could not be written to the file
  ///
  /// In zh, this message translates to:
  /// **'有 {count} 处读不出来，没有写进去。别的都在。'**
  String backupSavedLeftOut(int count);

  /// Advice after saving a backup file, above backupSavedElsewhereText
  ///
  /// In zh, this message translates to:
  /// **'别只存在这台手机里'**
  String get backupSavedElsewhere;

  /// Below backupSavedElsewhere
  ///
  /// In zh, this message translates to:
  /// **'手机丢了，它也就没了。再复制一份到电脑或者网盘。'**
  String get backupSavedElsewhereText;

  /// Advice after saving a backup file, above backupSavedAgainText
  ///
  /// In zh, this message translates to:
  /// **'隔一段时间再导出一份'**
  String get backupSavedAgain;

  /// Below backupSavedAgain
  ///
  /// In zh, this message translates to:
  /// **'以后的消息不会自己加进去。'**
  String get backupSavedAgainText;

  /// Below backupOpen on its page
  ///
  /// In zh, this message translates to:
  /// **'选出文件，输入它的密码。先看看是谁的，再决定怎么用。'**
  String get backupOpenIntro;

  /// Button that opens the chosen file
  ///
  /// In zh, this message translates to:
  /// **'打开'**
  String get backupOpenGo;

  /// Heading of the page about a backup file that is open
  ///
  /// In zh, this message translates to:
  /// **'备份文件打开了'**
  String get backupOf;

  /// Heading of the page about a key file that is open
  ///
  /// In zh, this message translates to:
  /// **'这是一个密钥文件'**
  String get backupOfKey;

  /// Below backupOfKey
  ///
  /// In zh, this message translates to:
  /// **'里面只有身份，没有聊天记录。'**
  String get backupOfKeyText;

  /// Whose backup file it is, above an account ID
  ///
  /// In zh, this message translates to:
  /// **'账号'**
  String get backupAccount;

  /// Above when a backup file was written
  ///
  /// In zh, this message translates to:
  /// **'导出的时间'**
  String get backupTime;

  /// Button that takes the messages of the file into the account on this phone
  ///
  /// In zh, this message translates to:
  /// **'导入到这个账号'**
  String get backupImport;

  /// What importing a file does to the messages that are on this phone
  ///
  /// In zh, this message translates to:
  /// **'导入时，这台手机上已有的都不变，只补上缺的。'**
  String get backupImportText;

  /// Warning before importing a file, above backupImportOwnText
  ///
  /// In zh, this message translates to:
  /// **'只导入自己导出的文件'**
  String get backupImportOwn;

  /// Below backupImportOwn
  ///
  /// In zh, this message translates to:
  /// **'密码是别人告诉你的，就不要导入，只打开来看：里面写的可能都是假的。'**
  String get backupImportOwnText;

  /// Notice about a file that was exported before the key of the account was replaced
  ///
  /// In zh, this message translates to:
  /// **'这是更换密钥以前导出的'**
  String get backupBefore;

  /// Below backupBefore
  ///
  /// In zh, this message translates to:
  /// **'只能导入里面的聊天记录。拿到旧密钥的人也写得出这样的文件，所以导入的消息都会标明：不能证明是谁发的。'**
  String get backupBeforeText;

  /// Button that opens the file to read it, apart from the account
  ///
  /// In zh, this message translates to:
  /// **'只打开来看'**
  String get backupRead;

  /// Notice: this file cannot be imported here
  ///
  /// In zh, this message translates to:
  /// **'这份文件只能打开来看'**
  String get backupUnknown;

  /// Below backupUnknown: nobody is logged in on this phone
  ///
  /// In zh, this message translates to:
  /// **'想导入聊天记录，先登录这个账号。'**
  String get backupUnknownSignedOut;

  /// Below backupUnknown: another account is on this phone
  ///
  /// In zh, this message translates to:
  /// **'这台手机上是另一个账号。'**
  String get backupUnknownOther;

  /// Below backupUnknown: the account of the file is on this phone, but has to log in again
  ///
  /// In zh, this message translates to:
  /// **'想导入聊天记录，先重新登录。'**
  String get backupUnknownLoggedOut;

  /// Below backupUnknown: the file is of the account on this phone, but its keys are not those of the account
  ///
  /// In zh, this message translates to:
  /// **'里面的密钥不是这个账号现在用的，例如后来重新设置过加密。'**
  String get backupUnknownKeys;

  /// Heading while a file is imported
  ///
  /// In zh, this message translates to:
  /// **'正在导入'**
  String get backupImporting;

  /// Question when a file turns out to be damaged while it is checked
  ///
  /// In zh, this message translates to:
  /// **'文件坏了，或者不完整'**
  String get backupDamagedTitle;

  /// Below backupDamagedTitle
  ///
  /// In zh, this message translates to:
  /// **'坏掉的地方往后都读不出来，前面好的部分还能导入。'**
  String get backupDamagedText;

  /// Button that imports what is good of a damaged file
  ///
  /// In zh, this message translates to:
  /// **'导入好的部分'**
  String get backupDamagedGo;

  /// Heading: the file is imported
  ///
  /// In zh, this message translates to:
  /// **'导入好了'**
  String get backupImported;

  /// Below backupImported: the messages of the file that are on this phone now, and their pictures, voice messages and files
  ///
  /// In zh, this message translates to:
  /// **'文件里的 {messages} 条消息都在这台手机上了，来自 {conversations} 个聊天和频道{files, plural, =0{} other{，还有 {files} 个图片、语音和文件}}。'**
  String backupImportedCount(int messages, int conversations, int files);

  /// Notice: some of the file could not be read
  ///
  /// In zh, this message translates to:
  /// **'有 {count} 处读不出来，没有导入。别的都在。'**
  String backupImportedLeftOut(int count);

  /// Notice: the file has something in it that only a newer version of the app reads, above backupImportedUpdateText
  ///
  /// In zh, this message translates to:
  /// **'还有这一版 App 读不了的内容'**
  String get backupImportedUpdate;

  /// Below backupImportedUpdate
  ///
  /// In zh, this message translates to:
  /// **'更新 App 以后，把这个文件再导入一次。'**
  String get backupImportedUpdateText;

  /// Notice: there were messages in the file that had not been sent, above backupImportedUnsentText
  ///
  /// In zh, this message translates to:
  /// **'有 {count} 条消息还没发出去'**
  String backupImportedUnsent(int count);

  /// Below backupImportedUnsent
  ///
  /// In zh, this message translates to:
  /// **'它们在各自的聊天和频道里等着。看一眼再发：可能已经过时，也可能旧手机后来已经发出去了。'**
  String get backupImportedUnsentText;

  /// Heading while a file is opened to read it
  ///
  /// In zh, this message translates to:
  /// **'正在打开'**
  String get backupReading;

  /// Title of the list of chats in a backup file that is opened to read it
  ///
  /// In zh, this message translates to:
  /// **'存档'**
  String get backupArchive;

  /// Above everything in an archive: whose it is and from when
  ///
  /// In zh, this message translates to:
  /// **'存档：{date} 导出，账号 {account}'**
  String backupArchiveOf(String date, String account);

  /// What an archive is, for a tap on backupArchiveOf
  ///
  /// In zh, this message translates to:
  /// **'这里的内容是从备份文件里读出来的，和你的账号分开，也不联网，只能看。\n\n写文件的人可以随便写，所以它证明不了消息真的是谁发的。'**
  String get backupArchiveText;

  /// In place of the list when a backup file has no messages in it
  ///
  /// In zh, this message translates to:
  /// **'里面没有聊天记录'**
  String get backupArchiveEmpty;

  /// Notice above the list of an archive: only the good part of a damaged file is in it
  ///
  /// In zh, this message translates to:
  /// **'文件坏了：坏掉的地方往后的都看不到。'**
  String get backupArchivePart;

  /// Error: a picture, voice message or file in an archive cannot be shown or saved, because the backup file is damaged where it is
  ///
  /// In zh, this message translates to:
  /// **'备份文件在这一处坏了，读不出来。'**
  String get backupArchiveFileDamaged;

  /// Notice above the list of an archive: some of the file could not be read
  ///
  /// In zh, this message translates to:
  /// **'有 {count} 处读不出来，这里没有。'**
  String backupArchiveLeftOut(int count);

  /// Notice above the list of an archive, below backupImportedUpdate
  ///
  /// In zh, this message translates to:
  /// **'更新 App 以后，把这个文件再打开一次。'**
  String get backupArchiveUpdate;

  /// Button and heading: writes the messages of an archive to another file
  ///
  /// In zh, this message translates to:
  /// **'再导出一份'**
  String get backupAgain;

  /// Below backupAgain on its page
  ///
  /// In zh, this message translates to:
  /// **'把这份存档里的聊天记录另写一份，用新的密码锁着。'**
  String get backupAgainIntro;

  /// Above backupAgainKeepText
  ///
  /// In zh, this message translates to:
  /// **'原来的文件不要删'**
  String get backupAgainKeep;

  /// On exporting an archive again
  ///
  /// In zh, this message translates to:
  /// **'新的这一份也只能打开来看。想把聊天记录导入到账号里，只能用原来的。'**
  String get backupAgainKeepText;

  /// Below backupContacts on its page
  ///
  /// In zh, this message translates to:
  /// **'把联系人和加入的社群写成一份文本，每个都带链接。以后账号或者服务器不在了，还能凭它找回来。'**
  String get backupContactsIntro;

  /// Above backupContactsOpenText
  ///
  /// In zh, this message translates to:
  /// **'这份文本不加密'**
  String get backupContactsOpen;

  /// On exporting the contacts and communities
  ///
  /// In zh, this message translates to:
  /// **'谁打开都看得到你和谁联系、在哪些社群里。存到只有你打得开的地方。'**
  String get backupContactsOpenText;

  /// Suggested name of the text file with the contacts and communities
  ///
  /// In zh, this message translates to:
  /// **'U社联系人和社群 {date}.txt'**
  String backupContactsName(String date);

  /// After the text file is saved
  ///
  /// In zh, this message translates to:
  /// **'存好了：{contacts} 个联系人，{communities} 个社群'**
  String backupContactsSaved(int contacts, int communities);

  /// This phone does not have enough memory right now to open or write a file
  ///
  /// In zh, this message translates to:
  /// **'手机的内存不够用。关掉别的 App，再试一次。'**
  String get backupErrorNoMemory;

  /// This file cannot be imported into the account on this phone
  ///
  /// In zh, this message translates to:
  /// **'这个文件不能导入，只能打开来看。'**
  String get backupErrorNotOwn;

  /// Nothing can be exported while this phone replaces the key of the account
  ///
  /// In zh, this message translates to:
  /// **'正在更换密钥，换完才能导出。'**
  String get backupErrorHalfReplaced;

  /// Button on the page about a file that is open: logs in to the key identity in it
  ///
  /// In zh, this message translates to:
  /// **'用它登录'**
  String get backupLogIn;

  /// Notice about a key file that belongs to the account on this phone
  ///
  /// In zh, this message translates to:
  /// **'它是这个账号的密钥文件，打得开，也是对的。以后换手机或者重新登录时用它。'**
  String get backupKeyFileGood;

  /// Notice after the user has stopped importing a file
  ///
  /// In zh, this message translates to:
  /// **'停下了。已经导入的会留着，再导入一次就接着补上缺的。'**
  String get backupStopped;

  /// Error: the phone ran out of storage while a file was being imported
  ///
  /// In zh, this message translates to:
  /// **'这台手机的存储空间不够了。已经导入的会留着：腾出一些地方，再导入一次，就接着补上缺的。'**
  String get backupErrorImportFull;

  /// Heading at the end of an import, from a file or from the old phone, that brought all messages but not all of their pictures, voice messages and files
  ///
  /// In zh, this message translates to:
  /// **'消息都在这台手机上了'**
  String get backupFilesLeft;

  /// Below backupFilesLeft; why is "noSpace", "interrupted" or something else, when the user stopped it
  ///
  /// In zh, this message translates to:
  /// **'图片、语音和文件还缺一些{why, select, noSpace{：这台手机放不下} interrupted{：连接断了} other{}}。'**
  String backupFilesLeftIntro(String why);

  /// Name of the row that says how much is missing, above backupFilesLeftSize
  ///
  /// In zh, this message translates to:
  /// **'还缺'**
  String get backupFilesLeftMissing;

  /// How much is missing, such as "3.2 GB"
  ///
  /// In zh, this message translates to:
  /// **'大约 {size}'**
  String backupFilesLeftSize(String size);

  /// Notice below backupFilesLeftIntro: what the user can do, and where the rest is; why is as in backupFilesLeftIntro, and from is "file" or "phone"
  ///
  /// In zh, this message translates to:
  /// **'{why, select, noSpace{腾出一些地方再试一次} other{再试一次}}，只补还缺的。也可以就这样继续：缺的都还在{from, select, file{这个文件里，先不要删掉它} other{旧手机上，先不要清空它}}。'**
  String backupFilesLeftText(String why, String from);

  /// Button that brings what is missing
  ///
  /// In zh, this message translates to:
  /// **'再试一次'**
  String get backupFilesLeftAgain;

  /// Button that leaves it at that: the user goes on without the missing files
  ///
  /// In zh, this message translates to:
  /// **'就这样继续'**
  String get backupFilesLeftGo;

  /// File name of an archive that is exported again; it differs from backupFileName, so that it does not take the place of the original
  ///
  /// In zh, this message translates to:
  /// **'U社存档 {date}.usir'**
  String backupArchiveFileName(String date);

  /// In the list of an archive, below the name of the other person: a private chat
  ///
  /// In zh, this message translates to:
  /// **'私聊'**
  String get backupArchiveChat;

  /// Name of a chat or a channel in an archive that has none
  ///
  /// In zh, this message translates to:
  /// **'没有名字'**
  String get backupArchiveNameless;

  /// Row on the pages that log out or delete something: leads to exporting a backup file
  ///
  /// In zh, this message translates to:
  /// **'先导出一份备份文件'**
  String get backupFirst;

  /// Below backupFirst, before logging out
  ///
  /// In zh, this message translates to:
  /// **'有些聊天记录只在这台手机上。有了文件，以后换手机也找得回来。'**
  String get backupFirstLogOut;

  /// Below backupFirst, before logging out of a key identity
  ///
  /// In zh, this message translates to:
  /// **'有些聊天记录只在这台手机上。退出以后再导出的文件只能看，不能导入。'**
  String get backupFirstLogOutKey;

  /// Below backupFirst, before the account or its messages are deleted
  ///
  /// In zh, this message translates to:
  /// **'账号没有了，这个文件也打得开，聊天记录还能看。'**
  String get backupFirstDelete;

  /// Button on the page about an account that can only be read: leads to the page that exports messages and contacts
  ///
  /// In zh, this message translates to:
  /// **'导出聊天记录和联系人'**
  String get backupReadOnly;

  /// Small button on the first page of the app, for whoever has no account on this phone
  ///
  /// In zh, this message translates to:
  /// **'打开备份文件（不用登录）'**
  String get backupOpenWelcome;

  /// Notice after the good part of a damaged file was imported
  ///
  /// In zh, this message translates to:
  /// **'文件坏了：坏掉的地方往后的都没有导入。'**
  String get backupImportedPart;

  /// Below backupUnknown: the account of the file is on this phone, and was deleted on its server or closed by the operator
  ///
  /// In zh, this message translates to:
  /// **'服务器上没有这个账号了，聊天记录没有地方可以导入。'**
  String get backupUnknownDeleted;

  /// Subtitle of the row that leads to the page about bringing messages over: the ways that are there.
  ///
  /// In zh, this message translates to:
  /// **'用备份文件，或者从服务器恢复'**
  String get backupBringOver;

  /// Notice: the file is of the account on this phone, and nobody has told yet whether it holds its keys
  ///
  /// In zh, this message translates to:
  /// **'还不知道能不能导入'**
  String get backupNotChecked;

  /// Below backupNotChecked, above a button that asks again
  ///
  /// In zh, this message translates to:
  /// **'文件里的密钥是不是这个账号现在用的，要问过服务器才知道。'**
  String get backupNotCheckedText;

  /// First lines of the text file with the contacts and communities, below the heading of which each has a name and a link
  ///
  /// In zh, this message translates to:
  /// **'{time} 从 U社 导出的联系人和社群。\n在装了 U社 的手机上点开链接，就能重新找到他们。'**
  String backupContactsTitle(String time);

  /// Heading above the contacts in the text file
  ///
  /// In zh, this message translates to:
  /// **'联系人'**
  String get backupContactsPeople;

  /// Heading above the communities in the text file
  ///
  /// In zh, this message translates to:
  /// **'社群'**
  String get backupContactsCommunities;

  /// In place of the text file, when it would be empty
  ///
  /// In zh, this message translates to:
  /// **'你还没有联系人，也没有加入社群，没有可以写下来的。'**
  String get backupContactsNobody;
}

class _BackupLocalizationsDelegate
    extends LocalizationsDelegate<BackupLocalizations> {
  const _BackupLocalizationsDelegate();

  @override
  Future<BackupLocalizations> load(Locale locale) {
    return SynchronousFuture<BackupLocalizations>(
      lookupBackupLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_BackupLocalizationsDelegate old) => false;
}

BackupLocalizations lookupBackupLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return BackupLocalizationsEn();
    case 'zh':
      return BackupLocalizationsZh();
  }

  throw FlutterError(
    'BackupLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
