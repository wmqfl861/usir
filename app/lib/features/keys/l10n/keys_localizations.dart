// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'keys_localizations_en.dart';
import 'keys_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of KeysLocalizations
/// returned by `KeysLocalizations.of(context)`.
///
/// Applications need to include `KeysLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/keys_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: KeysLocalizations.localizationsDelegates,
///   supportedLocales: KeysLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the KeysLocalizations.supportedLocales
/// property.
abstract class KeysLocalizations {
  KeysLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static KeysLocalizations of(BuildContext context) {
    return Localizations.of<KeysLocalizations>(context, KeysLocalizations)!;
  }

  static const LocalizationsDelegate<KeysLocalizations> delegate =
      _KeysLocalizationsDelegate();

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

  /// Heading of the page where the user chooses between a new key identity and one they have.
  ///
  /// In zh, this message translates to:
  /// **'密钥身份'**
  String get keysHeading;

  /// Under the heading of the page about key identities.
  ///
  /// In zh, this message translates to:
  /// **'不用邮箱，也不用手机号。这台手机会生成一把密钥，谁拿着它，谁就是这个账号。'**
  String get keysIntro;

  /// Button that starts a new account with a key identity.
  ///
  /// In zh, this message translates to:
  /// **'新建密钥身份'**
  String get keysNew;

  /// Button that leads to logging in to an account with a key identity.
  ///
  /// In zh, this message translates to:
  /// **'登录已有的密钥身份'**
  String get keysLogIn;

  /// Shown instead of the button for a new account when the server takes none with a key.
  ///
  /// In zh, this message translates to:
  /// **'这台服务器现在不接受新的密钥身份，只能登录已有的。'**
  String get keysNoNew;

  /// Heading of the page with the three risks of a key identity.
  ///
  /// In zh, this message translates to:
  /// **'先确认三件事'**
  String get keysRisksHeading;

  /// Under the heading of the page with the three risks.
  ///
  /// In zh, this message translates to:
  /// **'密钥身份没有“忘记密码”。请逐条看清楚，打上勾再继续。'**
  String get keysRisksIntro;

  /// The first risk, which the user ticks.
  ///
  /// In zh, this message translates to:
  /// **'服务器不保存任何能找回账号的东西。'**
  String get keysRiskServer;

  /// The second risk, which the user ticks.
  ///
  /// In zh, this message translates to:
  /// **'手机丢了，或者卸载了 App，又没有备份，账号和聊天记录就都找不回来了。'**
  String get keysRiskBackup;

  /// The third risk, which the user ticks.
  ///
  /// In zh, this message translates to:
  /// **'做这个 App 的人也没有办法替你恢复。'**
  String get keysRiskMakers;

  /// Button that makes the key, once the three risks are ticked.
  ///
  /// In zh, this message translates to:
  /// **'都清楚了，生成密钥'**
  String get keysCreate;

  /// Heading of the page that starts the backup of the key.
  ///
  /// In zh, this message translates to:
  /// **'备份密钥'**
  String get keysBackupHeading;

  /// Below the heading of the page with the two ways to make a backup of a new key
  ///
  /// In zh, this message translates to:
  /// **'备份好并且核对过，才能开始使用。两种办法选一种。'**
  String get keysBackupIntro;

  /// Title of the warning about whoever gets hold of the backup.
  ///
  /// In zh, this message translates to:
  /// **'谁拿到备份，谁就是你'**
  String get keysBackupRiskTitle;

  /// The warning about whoever gets hold of the backup.
  ///
  /// In zh, this message translates to:
  /// **'拿到备份的人能接管这个账号；被接管以后，你再更换密钥也收不回来。他还能到别的服务器上注册出同样的身份，没见过你新密钥的联系人分辨不出来。'**
  String get keysBackupRisk;

  /// Button that shows the 12 words of the key.
  ///
  /// In zh, this message translates to:
  /// **'抄下 12 个助记词'**
  String get keysBackupWords;

  /// Heading of the page with the 12 words.
  ///
  /// In zh, this message translates to:
  /// **'按顺序抄下这 12 个词'**
  String get keysWordsHeading;

  /// Under the heading of the page with the 12 words.
  ///
  /// In zh, this message translates to:
  /// **'抄在纸上，收在别人看不到的地方。不要截屏或者拍照，也不要发给任何人。'**
  String get keysWordsIntro;

  /// On the page with the 12 words after the user filled in a wrong one.
  ///
  /// In zh, this message translates to:
  /// **'刚才有词对不上。请拿着抄下的词和这里逐个比一遍，把抄错的改过来。下次核对会问别的位置。'**
  String get keysWordsWrong;

  /// Button on the page with the 12 words that leads to checking them.
  ///
  /// In zh, this message translates to:
  /// **'抄好了，去核对'**
  String get keysWordsDone;

  /// Button that changes the 12 words from Chinese to English ones.
  ///
  /// In zh, this message translates to:
  /// **'换成英文词'**
  String get keysWordsToEnglish;

  /// Button that changes the 12 words from English to Chinese ones.
  ///
  /// In zh, this message translates to:
  /// **'换成中文词'**
  String get keysWordsToChinese;

  /// Title of the question before the language of the 12 words changes.
  ///
  /// In zh, this message translates to:
  /// **'换一种语言的词？'**
  String get keysWordsChangeTitle;

  /// What changing the language of the 12 words means.
  ///
  /// In zh, this message translates to:
  /// **'会重新生成一把密钥，已经抄下的词就作废了，要重新抄。'**
  String get keysWordsChangeText;

  /// Confirms changing the language of the 12 words.
  ///
  /// In zh, this message translates to:
  /// **'重新生成'**
  String get keysWordsChange;

  /// Heading of the page that asks for three of the 12 words.
  ///
  /// In zh, this message translates to:
  /// **'核对抄下的词'**
  String get keysQuizHeading;

  /// Under the heading of the page that asks for three of the 12 words.
  ///
  /// In zh, this message translates to:
  /// **'看着你抄的那张纸，填出这几个位置的词。'**
  String get keysQuizIntro;

  /// Label of a field for one of the 12 words, by its place.
  ///
  /// In zh, this message translates to:
  /// **'第 {number} 个词'**
  String keysQuizWord(int number);

  /// Button that compares the three words.
  ///
  /// In zh, this message translates to:
  /// **'核对'**
  String get keysQuizCheck;

  /// Heading of the page that registers the account, once the backup has been checked.
  ///
  /// In zh, this message translates to:
  /// **'备份没有问题'**
  String get keysRegisterHeading;

  /// Under the heading of the page that registers the account.
  ///
  /// In zh, this message translates to:
  /// **'最后一步：在 {server} 上注册这个账号。'**
  String keysRegisterIntro(String server);

  /// Reminds the user to keep the backup, on the page that registers the account.
  ///
  /// In zh, this message translates to:
  /// **'备份要一直留着。换手机，或者重新安装 App 以后，都要用它登录。'**
  String get keysRegisterKeep;

  /// Button that registers the account.
  ///
  /// In zh, this message translates to:
  /// **'注册'**
  String get keysRegister;

  /// On the first page, title of the card about a key identity that was made and not registered.
  ///
  /// In zh, this message translates to:
  /// **'有一个密钥身份还没有注册完'**
  String get keysWaitingTitle;

  /// On the first page, about a key identity that was made and not registered.
  ///
  /// In zh, this message translates to:
  /// **'密钥已经生成，在这台手机里，要注册到 {server}。'**
  String keysWaitingText(String server);

  /// Goes on with the key identity that is not registered yet.
  ///
  /// In zh, this message translates to:
  /// **'接着做'**
  String get keysWaitingGo;

  /// Deletes a key that is not registered or cannot be read.
  ///
  /// In zh, this message translates to:
  /// **'丢掉'**
  String get keysWaitingDrop;

  /// Title of the question before a key that waits on this phone is deleted.
  ///
  /// In zh, this message translates to:
  /// **'丢掉这把密钥？'**
  String get keysDropTitle;

  /// What deleting a key that is not registered means.
  ///
  /// In zh, this message translates to:
  /// **'账号没有注册成功的话，已经抄下的词也就没有用了。'**
  String get keysDropText;

  /// Below keysHereTitle on the first page: the account exists on the server, but the login on this phone was not completed or has been cancelled.
  ///
  /// In zh, this message translates to:
  /// **'账号在 {server} 上。直接用这把密钥登录，不用输入 12 个词。'**
  String keysHereText(String server);

  /// Asks before the key of an account that exists on the server is deleted from this phone (keysDropTitle).
  ///
  /// In zh, this message translates to:
  /// **'账号已经注册了，这台手机可能是唯一有这把密钥的。没有 12 个词，也没有密钥文件或者备份文件的话，丢掉以后这个账号就找不回来了。'**
  String get keysHereDropText;

  /// On the first page, title of the card about a key that cannot be read.
  ///
  /// In zh, this message translates to:
  /// **'手机里有一把读不出来的密钥'**
  String get keysUnreadableTitle;

  /// On the first page, about a key that cannot be read.
  ///
  /// In zh, this message translates to:
  /// **'谁也用不了它了。要在这台手机上用密钥身份，先丢掉它；有它的备份的话，之后可以用备份登录。'**
  String get keysUnreadableText;

  /// What deleting a key that cannot be read means.
  ///
  /// In zh, this message translates to:
  /// **'读不出来的密钥留着也没有用。没有备份的话，那个账号就找不回来了。'**
  String get keysUnreadableDropText;

  /// On the first page, about a key that a newer version of the app has made.
  ///
  /// In zh, this message translates to:
  /// **'更新版本的 App 在这台手机上留下了一把密钥，这个版本用不了它。要用密钥身份，请先更新 App。'**
  String get keysNewer;

  /// Heading of the page for logging in with the 12 words.
  ///
  /// In zh, this message translates to:
  /// **'输入你的 12 个助记词'**
  String get keysLogInHeading;

  /// Under the heading of the page for logging in with the 12 words.
  ///
  /// In zh, this message translates to:
  /// **'照抄下的顺序输入。中文词之间可以不加空格。'**
  String get keysLogInIntro;

  /// Warns against the words of a wallet for cryptocurrency, where the user types 12 words.
  ///
  /// In zh, this message translates to:
  /// **'只输入这个 App 给你的词，不要输入加密货币钱包的助记词。它们看起来一样，但是输进来以后，会留在这台手机和它的备份里。'**
  String get keysWallet;

  /// Label of the field for the 12 words.
  ///
  /// In zh, this message translates to:
  /// **'12 个词'**
  String get keysWordsLabel;

  /// Under the field for the 12 words: how many the user has typed.
  ///
  /// In zh, this message translates to:
  /// **'已输入 {count} 个，共 12 个'**
  String keysWordsCount(int count);

  /// Under the field for the 12 words: one of them is not in the list.
  ///
  /// In zh, this message translates to:
  /// **'词表里没有“{word}”，请检查'**
  String keysWordUnknown(String word);

  /// Under the field for the 12 words: there are more than 12.
  ///
  /// In zh, this message translates to:
  /// **'一共只有 12 个词，现在有 {count} 个'**
  String keysWordsTooMany(int count);

  /// Under the field for the 12 words: they do not belong together.
  ///
  /// In zh, this message translates to:
  /// **'这 12 个词对不上：有一个抄错了，或者顺序不对'**
  String get keysWordsChecksum;

  /// Error when no account on the server has the key of the 12 words.
  ///
  /// In zh, this message translates to:
  /// **'{server} 上没有这些词的账号。请核对每个词和它们的顺序，再想一想是不是在别的服务器上注册的。'**
  String keysErrorNotRegistered(String server);

  /// Error when the account has replaced the key.
  ///
  /// In zh, this message translates to:
  /// **'这个账号换过密钥，这份备份已经作废，要用换密钥时做的新备份。要是你没有换过，那就是别人换的：账号已经被人接管，谁也收不回来。'**
  String get keysErrorSuperseded;

  /// Error when the 12 words are those of a new key of an account, and its server has nothing that shows whose key it is.
  ///
  /// In zh, this message translates to:
  /// **'这 12 个词没有错。它们的账号换过密钥，{server} 上却没有更换的记录，这台手机核对不了是哪个账号，所以没有登录。请用换密钥以后存的密钥文件或者备份文件登录。'**
  String keysErrorHistoryMissing(String server);

  /// Error when the clock of the phone is wrong.
  ///
  /// In zh, this message translates to:
  /// **'手机的时间差得太多，服务器不接受。请在系统设置里打开自动设置时间，然后再试一次。'**
  String get keysErrorClock;

  /// Error when the account of the key was deleted, or closed by the operator: the server does not say which.
  ///
  /// In zh, this message translates to:
  /// **'这个账号已经注销，或者被服务器的运营者停用了。它的密钥以后也不能再注册。'**
  String get keysErrorDeleted;

  /// Error when the server takes no new accounts with a key.
  ///
  /// In zh, this message translates to:
  /// **'这台服务器现在不接受新的密钥身份。密钥还在这台手机里，可以以后再来注册。'**
  String get keysErrorNoNew;

  /// Error when the server does not let anybody log in with a key.
  ///
  /// In zh, this message translates to:
  /// **'这台服务器不再接受用密钥身份登录。'**
  String get keysErrorDisabled;

  /// Error when a new account with a key needs an invite code.
  ///
  /// In zh, this message translates to:
  /// **'在这台服务器上注册新账号要邀请码，请填上。'**
  String get keysErrorInviteRequired;

  /// Error when the invite code for a new account with a key is not good.
  ///
  /// In zh, this message translates to:
  /// **'这个邀请码用不了：写错了，过期了，或者已经用完。请向运营者再要一个。'**
  String get keysErrorInviteInvalid;

  /// Error when a key that waits on this phone stands in the way: one that is not registered yet, or another one whose login was not completed.
  ///
  /// In zh, this message translates to:
  /// **'手机上还有一把密钥等着处理。请先回到第一页，接着用它，或者丢掉它，然后再试一次。'**
  String get keysErrorWaiting;

  /// Title of a note: this phone still has the key of the account, though nobody is logged in here. keysHereLogIn is the button that goes with it.
  ///
  /// In zh, this message translates to:
  /// **'账号的密钥还在这台手机上'**
  String get keysHereTitle;

  /// The text of that card, above the button to log in with the key
  ///
  /// In zh, this message translates to:
  /// **'直接用它登录，账号还是原来的。登录以后，手机上这份打不开的记录会删掉，再从备份文件或者服务器找回能找回的。'**
  String get keysArchiveText;

  /// Button that logs in with the key that is on this phone (keysHereTitle).
  ///
  /// In zh, this message translates to:
  /// **'用手机上的密钥登录'**
  String get keysHereLogIn;

  /// In the question before the user deletes everything on a phone that still has the key of their key identity
  ///
  /// In zh, this message translates to:
  /// **'手机上的密钥也会一起删掉。没有 12 个词，也没有密钥文件或者备份文件的话，这个账号就找不回来了。'**
  String get keysArchiveStartOver;

  /// Error when logging in with the key on this phone: the account has another key by now
  ///
  /// In zh, this message translates to:
  /// **'这个账号换过密钥，手机上的这一把已经作废，要用换密钥时做的新备份登录。要是你没有换过，那就是别人换的：账号已经被人接管，谁也收不回来。'**
  String get keysErrorStoredSuperseded;

  /// Error when logging in with the key on this phone: it is damaged
  ///
  /// In zh, this message translates to:
  /// **'手机上的密钥坏了，用不了。请用 12 个词、密钥文件或者备份文件登录。'**
  String get keysErrorStoredUnreadable;

  /// Button: the second way to make a backup of a new key
  ///
  /// In zh, this message translates to:
  /// **'存成密钥文件'**
  String get keysBackupFile;

  /// Heading of the page that writes a key file
  ///
  /// In zh, this message translates to:
  /// **'存一份密钥文件'**
  String get keysFileHeading;

  /// Below that heading
  ///
  /// In zh, this message translates to:
  /// **'文件里是这个账号的密钥，用你设的密码锁着。以后有文件和密码，就能登录。'**
  String get keysFileIntro;

  /// Title of a warning on the page that writes a key file
  ///
  /// In zh, this message translates to:
  /// **'文件和密码分开放'**
  String get keysFileApartTitle;

  /// That warning
  ///
  /// In zh, this message translates to:
  /// **'文件存到没有这台手机也拿得到的地方，例如电脑或者网盘，密码记在别处。两样都拿到的人能登录你的账号，所以都不要给别人。忘了密码，文件就打不开了，谁也没有办法。'**
  String get keysFileApart;

  /// Button: writes the key file and opens the system’s dialog for where to keep it
  ///
  /// In zh, this message translates to:
  /// **'存文件'**
  String get keysFileSave;

  /// Button: for users who have saved the key file before, for example before the app was closed
  ///
  /// In zh, this message translates to:
  /// **'已经存过了，去核对'**
  String get keysFileSaved;

  /// After the user has closed the system’s dialog without saving the key file
  ///
  /// In zh, this message translates to:
  /// **'文件还没有存下来。'**
  String get keysFileNotKept;

  /// The name that a key file gets unless the user changes it; the date is like 2026-07-01
  ///
  /// In zh, this message translates to:
  /// **'U社密钥文件 {date}.usir'**
  String keysFileName(String date);

  /// Heading of the page that reads a key file back
  ///
  /// In zh, this message translates to:
  /// **'核对密钥文件'**
  String get keysFileCheckHeading;

  /// Below that heading
  ///
  /// In zh, this message translates to:
  /// **'从你存的地方选出那个文件，再输一遍密码。打得开，才算备份好了；打不开，就回上一页重新存一份。'**
  String get keysFileCheckIntro;

  /// Error: the file that the user has chosen holds another key
  ///
  /// In zh, this message translates to:
  /// **'这个文件打得开，但是里面是另一把密钥。请选刚才存的那个。'**
  String get keysFileOther;

  /// Button on the page for logging in with the 12 words
  ///
  /// In zh, this message translates to:
  /// **'用密钥文件登录'**
  String get keysFileInstead;

  /// Heading of the page for logging in with a key file
  ///
  /// In zh, this message translates to:
  /// **'用密钥文件登录'**
  String get keysFileLogInHeading;

  /// Below that heading
  ///
  /// In zh, this message translates to:
  /// **'选出你存的密钥文件，再输入它的密码。密钥身份的备份文件也可以。'**
  String get keysFileLogInIntro;

  /// Heading of the page that shows whose account a file is of
  ///
  /// In zh, this message translates to:
  /// **'登录这个账号？'**
  String get keysFileAccountHeading;

  /// Label: the account ID
  ///
  /// In zh, this message translates to:
  /// **'账号'**
  String get keysFileAccount;

  /// Label: when the file was written
  ///
  /// In zh, this message translates to:
  /// **'存文件的时间'**
  String get keysFileTime;

  /// Title of a warning before logging in with a file
  ///
  /// In zh, this message translates to:
  /// **'只用自己存的文件登录'**
  String get keysFileForeignTitle;

  /// That warning
  ///
  /// In zh, this message translates to:
  /// **'文件要是别人给你的，登进去就是他的账号，你在里面写的话他都看得到。'**
  String get keysFileForeign;

  /// Heading of the same page when the file cannot log in
  ///
  /// In zh, this message translates to:
  /// **'这个文件不能用来登录'**
  String get keysFileNoKeyHeading;

  /// Why, and what to do instead
  ///
  /// In zh, this message translates to:
  /// **'它是一份聊天记录的备份，里面没有密钥身份的密钥。请先用原来的方式登录，再导入它。'**
  String get keysFileNoKey;

  /// Label: the name of the server that the account is on
  ///
  /// In zh, this message translates to:
  /// **'服务器'**
  String get keysFileServer;

  /// Asks for the 12 words of the account, to see that what the user wrote down is right. Also the row that opens the page.
  ///
  /// In zh, this message translates to:
  /// **'核对 12 个词'**
  String get keysCheckWordsHeading;

  /// Below keysCheckWordsHeading.
  ///
  /// In zh, this message translates to:
  /// **'看着抄下的词，按顺序输入。'**
  String get keysCheckWordsIntro;

  /// Asks for a key file of the account, to see that it is right.
  ///
  /// In zh, this message translates to:
  /// **'从你存的地方选出密钥文件，输入它的密码。'**
  String get keysCheckFileIntro;

  /// Row that opens the page for saving another key file of the account. The dialog of the system says it, too.
  ///
  /// In zh, this message translates to:
  /// **'再存一份密钥文件'**
  String get keysFileAnother;

  /// The user’s backup of the account is right.
  ///
  /// In zh, this message translates to:
  /// **'它打得开这个账号。继续收在别人看不到的地方。'**
  String get keysBackupGood;

  /// The user’s backup is right, and it is the one of the new key, which has not replaced the old one yet.
  ///
  /// In zh, this message translates to:
  /// **'这是新密钥的备份。更换密钥还没有做完，原来的备份也先留着。'**
  String get keysBackupNext;

  /// The user’s backup is of a key that the account has replaced.
  ///
  /// In zh, this message translates to:
  /// **'这份备份已经作废：它是更换密钥以前做的，什么也打不开了，请把它销毁。用更换密钥时做的那一份。'**
  String get keysBackupEarlier;

  /// The 12 words are right and belong to another account.
  ///
  /// In zh, this message translates to:
  /// **'这 12 个词是另一个密钥身份的，打不开这个账号。请再核对一遍。'**
  String get keysBackupOtherWords;

  /// The key file opens and belongs to another account.
  ///
  /// In zh, this message translates to:
  /// **'这个文件里是另一个密钥身份的密钥，打不开这个账号。请换一个文件。'**
  String get keysBackupOtherFile;

  /// Warning on the page where the user enters their 12 words to check them
  ///
  /// In zh, this message translates to:
  /// **'只输入这个 App 给你的词。加密货币钱包的助记词看起来一样，别输到这里来。'**
  String get keysCheckWallet;

  /// Logging in again on a phone that still has the messages of an account: the backup is of another one
  ///
  /// In zh, this message translates to:
  /// **'这份备份是另一个账号的。手机上还有原来账号的聊天记录，要用原来那个账号的备份登录。'**
  String get keysErrorOtherAccount;

  /// Title of the page on which a key identity gets a new key in place of the one it has, and of the row and the buttons that lead there
  ///
  /// In zh, this message translates to:
  /// **'更换密钥'**
  String get keysReplace;

  /// Below keysReplace: when to do it, and what stays
  ///
  /// In zh, this message translates to:
  /// **'12 个词或者密钥文件可能被别人看到过，就换一把新的密钥。账号还是原来的，这台手机上的聊天记录也都在。'**
  String get keysReplaceIntro;

  /// Heading above what replacing the key does
  ///
  /// In zh, this message translates to:
  /// **'换好以后'**
  String get keysReplaceAfter;

  /// Under keysReplaceAfter
  ///
  /// In zh, this message translates to:
  /// **'以前的备份作废'**
  String get keysReplaceOld;

  /// Below keysReplaceOld. A backup file holds the chats; it is not a key file
  ///
  /// In zh, this message translates to:
  /// **'原来的 12 个词和密钥文件都不能再登录。以前的备份文件只剩里面的聊天记录能用，要重新做一份。'**
  String get keysReplaceOldText;

  /// Under keysReplaceAfter
  ///
  /// In zh, this message translates to:
  /// **'其他手机退出登录'**
  String get keysReplacePhones;

  /// Below keysReplacePhones
  ///
  /// In zh, this message translates to:
  /// **'要在那里接着用，得拿新的备份登录。'**
  String get keysReplacePhonesText;

  /// Under keysReplaceAfter
  ///
  /// In zh, this message translates to:
  /// **'联系人要重新确认是你'**
  String get keysReplaceContacts;

  /// Below keysReplaceContacts
  ///
  /// In zh, this message translates to:
  /// **'App 会提醒他们。当面核对过的，要再见面核对一次。'**
  String get keysReplaceContactsText;

  /// Heading above what replacing the key cannot do
  ///
  /// In zh, this message translates to:
  /// **'换密钥也做不到的事'**
  String get keysReplaceLimits;

  /// Under keysReplaceLimits
  ///
  /// In zh, this message translates to:
  /// **'收回已经被接管的账号'**
  String get keysReplaceTaken;

  /// Below keysReplaceTaken
  ///
  /// In zh, this message translates to:
  /// **'拿到旧密钥的人要是抢先换了一把，账号就归他了。'**
  String get keysReplaceTakenText;

  /// Under keysReplaceLimits
  ///
  /// In zh, this message translates to:
  /// **'让旧密钥在别的服务器上失效'**
  String get keysReplaceElsewhere;

  /// Below keysReplaceElsewhere
  ///
  /// In zh, this message translates to:
  /// **'他还能到那里注册出同样的身份。见过你新密钥的联系人会看到警告，没见过的分辨不出来。'**
  String get keysReplaceElsewhereText;

  /// Under keysReplaceLimits
  ///
  /// In zh, this message translates to:
  /// **'看出联系人有没有被换过'**
  String get keysReplaceAltered;

  /// Below keysReplaceAltered. The account keeps on the server, encrypted, who each contact is
  ///
  /// In zh, this message translates to:
  /// **'他可能改过账号里记着的联系人身份。换好以后，重要的联系人请当面核对一次。'**
  String get keysReplaceAlteredText;

  /// Above keysReplaceUpdateText
  ///
  /// In zh, this message translates to:
  /// **'先更新 App'**
  String get keysReplaceUpdate;

  /// On the page about replacing the key, when a newer version of the app has left something that this one cannot read
  ///
  /// In zh, this message translates to:
  /// **'这个账号用过更新版本的 App。不更新就换密钥，有些以前的消息以后在新手机上找不回来。'**
  String get keysReplaceUpdateText;

  /// Button: makes the new key; nothing is sent yet
  ///
  /// In zh, this message translates to:
  /// **'生成新的密钥'**
  String get keysReplaceMake;

  /// Heading of the page on which the user picks how to back up the new key
  ///
  /// In zh, this message translates to:
  /// **'备份新的密钥'**
  String get keysReplaceBackupHeading;

  /// Below keysReplaceBackupHeading
  ///
  /// In zh, this message translates to:
  /// **'备份好并且核对过，才能换上。两种办法选一种。原来的备份先别扔，两份都写上日期，免得弄混。'**
  String get keysReplaceBackupIntro;

  /// Heading: there is a new key on the phone, and nothing was sent yet
  ///
  /// In zh, this message translates to:
  /// **'新的密钥还没有换上'**
  String get keysReplaceWaiting;

  /// Below keysReplaceWaiting
  ///
  /// In zh, this message translates to:
  /// **'它只在这台手机里，账号用的还是原来那一把。给新的做好备份，核对过，就能换上。'**
  String get keysReplaceWaitingText;

  /// Button: drops the new key and leaves everything as it was
  ///
  /// In zh, this message translates to:
  /// **'不换了'**
  String get keysReplaceDrop;

  /// Question before keysReplaceDrop
  ///
  /// In zh, this message translates to:
  /// **'丢掉新的密钥？'**
  String get keysReplaceDropTitle;

  /// Below keysReplaceDropTitle
  ///
  /// In zh, this message translates to:
  /// **'账号接着用原来的密钥。新的已经做过备份的话，请把那份备份销毁：它什么也打不开，还容易和原来的弄混。'**
  String get keysReplaceDropText;

  /// Shortly after the new key was dropped
  ///
  /// In zh, this message translates to:
  /// **'没有换，还是原来的密钥'**
  String get keysReplaceDropped;

  /// Error: the phone has lost the new key before the server heard of it. {drop} is the button that drops it, keysReplaceDrop
  ///
  /// In zh, this message translates to:
  /// **'这台手机上，新的那把密钥坏了，用不了。点“{drop}”，再重新生成一把。'**
  String keysReplaceLost(String drop);

  /// Heading: the backup of the new key is good, and now it can go in place
  ///
  /// In zh, this message translates to:
  /// **'换上新的密钥'**
  String get keysReplaceReady;

  /// Below keysReplaceReady
  ///
  /// In zh, this message translates to:
  /// **'备份没有问题。从这一步起不能撤回。'**
  String get keysReplaceReadyText;

  /// Above keysReplaceKeepOldText
  ///
  /// In zh, this message translates to:
  /// **'原来的备份再留一会儿'**
  String get keysReplaceKeepOld;

  /// Below keysReplaceKeepOld: the old backup may still be the one that logs in until the new key is in place
  ///
  /// In zh, this message translates to:
  /// **'换完以前，说不准哪一份能登录。等手机说换好了，再把原来的销毁。'**
  String get keysReplaceKeepOldText;

  /// Button: puts the new key in place, for good
  ///
  /// In zh, this message translates to:
  /// **'现在换上'**
  String get keysReplaceGo;

  /// Heading while the new key goes in place
  ///
  /// In zh, this message translates to:
  /// **'正在换密钥'**
  String get keysReplacing;

  /// On the page that shows how far replacing the key has come: the user may leave it, because the phone goes on by itself and says so when it is done; what waits until then
  ///
  /// In zh, this message translates to:
  /// **'可能要几分钟，请连着网。可以离开这一页，手机会自己接着换，换好了告诉你。换完以前，加密的消息先等着，新的和原来的备份都要留着。'**
  String get keysReplacingText;

  /// What goes on: the server is told about the new key
  ///
  /// In zh, this message translates to:
  /// **'正在告诉服务器'**
  String get keysReplacingSubmit;

  /// What goes on: the encryption of the account is set up anew
  ///
  /// In zh, this message translates to:
  /// **'正在重新设置加密'**
  String get keysReplacingIdentity;

  /// What goes on: the keys of earlier messages come from the server and are stored again under the new key
  ///
  /// In zh, this message translates to:
  /// **'正在把以前的消息转到新的密钥下'**
  String get keysReplacingMessages;

  /// Error: the phone has lost the new key, which the server may have by now. Which of the two backups logs in says whether it has
  ///
  /// In zh, this message translates to:
  /// **'这台手机上，新的那把密钥坏了，没法接着换。请退出登录，再用新的备份登录。登录不了的话，用原来的那一份。'**
  String get keysReplacingLost;

  /// Button that leads to the page that shows how far replacing the key has come
  ///
  /// In zh, this message translates to:
  /// **'看看换到哪里了'**
  String get keysReplaceGoOn;

  /// Heading: the new key is in place
  ///
  /// In zh, this message translates to:
  /// **'新的密钥换好了'**
  String get keysReplaced;

  /// Below keysReplaced
  ///
  /// In zh, this message translates to:
  /// **'现在只有新的备份能登录这个账号。'**
  String get keysReplacedText;

  /// Heading above what the user should do after the key was replaced
  ///
  /// In zh, this message translates to:
  /// **'接下来'**
  String get keysReplacedNext;

  /// Under keysReplacedNext
  ///
  /// In zh, this message translates to:
  /// **'销毁原来的备份'**
  String get keysReplacedOld;

  /// Below keysReplacedOld
  ///
  /// In zh, this message translates to:
  /// **'原来的 12 个词和密钥文件什么也打不开了。'**
  String get keysReplacedOldText;

  /// Under keysReplacedNext. A backup file holds the chats; it is not a key file
  ///
  /// In zh, this message translates to:
  /// **'重新做一份备份文件'**
  String get keysReplacedFile;

  /// Below keysReplacedFile
  ///
  /// In zh, this message translates to:
  /// **'以前做过备份文件的话，等新的做好，再把旧的删掉。'**
  String get keysReplacedFileText;

  /// Under keysReplacedNext
  ///
  /// In zh, this message translates to:
  /// **'当面核对重要的联系人'**
  String get keysReplacedContacts;

  /// Below keysReplacedContacts
  ///
  /// In zh, this message translates to:
  /// **'见面时互相扫一扫对方的二维码，就知道中间没有人冒充。'**
  String get keysReplacedContactsText;

  /// Heading: the server says that the key of this account was replaced before, by somebody else
  ///
  /// In zh, this message translates to:
  /// **'有人抢先换了密钥'**
  String get keysReplaceConflict;

  /// Below keysReplaceConflict
  ///
  /// In zh, this message translates to:
  /// **'这个账号归他了，谁也收不回来。这台手机上的聊天记录还能看，要紧的先留下来。再用别的办法告诉联系人，这个账号已经不是你了。'**
  String get keysReplaceConflictText;

  /// Above keysReplaceConflictYouText
  ///
  /// In zh, this message translates to:
  /// **'是你自己换的？'**
  String get keysReplaceConflictYou;

  /// On the page of keysReplaceConflict: the user may have replaced the key on another phone
  ///
  /// In zh, this message translates to:
  /// **'那就在这台手机上退出登录，再用那一次做的备份登录。'**
  String get keysReplaceConflictYouText;

  /// The server refuses another new key
  ///
  /// In zh, this message translates to:
  /// **'这个账号已经换过 64 次密钥，不能再换了。还是不放心，就只能新建一个账号。'**
  String get keysErrorChainFull;

  /// Below keysReplace in the list of what the account has
  ///
  /// In zh, this message translates to:
  /// **'备份可能被别人看到过，就换一把'**
  String get keysReplaceRowText;

  /// Beside keysReplace: a new key waits on the phone
  ///
  /// In zh, this message translates to:
  /// **'还没换上'**
  String get keysReplaceRowWaiting;

  /// Value of the row that leads to replacing the key: the phone is putting the new one in place
  ///
  /// In zh, this message translates to:
  /// **'正在换'**
  String get keysReplaceRowHalf;

  /// After keysBackupEarlier, keysBackupOtherWords or keysBackupOtherFile, on a phone that can read its key.
  ///
  /// In zh, this message translates to:
  /// **'对的那一份找不到了，就在这台手机上再存一份密钥文件。'**
  String get keysBackupSaveAnother;
}

class _KeysLocalizationsDelegate
    extends LocalizationsDelegate<KeysLocalizations> {
  const _KeysLocalizationsDelegate();

  @override
  Future<KeysLocalizations> load(Locale locale) {
    return SynchronousFuture<KeysLocalizations>(
      lookupKeysLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_KeysLocalizationsDelegate old) => false;
}

KeysLocalizations lookupKeysLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return KeysLocalizationsEn();
    case 'zh':
      return KeysLocalizationsZh();
  }

  throw FlutterError(
    'KeysLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
