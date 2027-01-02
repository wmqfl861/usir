// SPDX-License-Identifier: AGPL-3.0-only
import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:material_ui/material_ui.dart' show GlobalMaterialLocalizations;
import 'package:intl/intl.dart' as intl;

import 'account_localizations_en.dart';
import 'account_localizations_zh.dart';

// ignore_for_file: type=lint

/// Callers can lookup localized strings with an instance of AccountLocalizations
/// returned by `AccountLocalizations.of(context)`.
///
/// Applications need to include `AccountLocalizations.delegate()` in their app's
/// `localizationDelegates` list, and the locales they support in the app's
/// `supportedLocales` list. For example:
///
/// ```dart
/// import 'l10n/account_localizations.dart';
///
/// return MaterialApp(
///   localizationsDelegates: AccountLocalizations.localizationsDelegates,
///   supportedLocales: AccountLocalizations.supportedLocales,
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
/// be consistent with the languages listed in the AccountLocalizations.supportedLocales
/// property.
abstract class AccountLocalizations {
  AccountLocalizations(String locale)
    : localeName = intl.Intl.canonicalizedLocale(locale.toString());

  final String localeName;

  static AccountLocalizations of(BuildContext context) {
    return Localizations.of<AccountLocalizations>(
      context,
      AccountLocalizations,
    )!;
  }

  static const LocalizationsDelegate<AccountLocalizations> delegate =
      _AccountLocalizationsDelegate();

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

  /// One line about the app below its name on the first page.
  ///
  /// In zh, this message translates to:
  /// **'开源的社群和私聊'**
  String get accountSlogan;

  /// Title of the row with the server the user signs up or logs in on.
  ///
  /// In zh, this message translates to:
  /// **'服务器'**
  String get accountServer;

  /// Says that the chosen server is the one of the makers of the app.
  ///
  /// In zh, this message translates to:
  /// **'官方服务器'**
  String get accountServerOfficial;

  /// Says that the chosen server is run by somebody else than the makers of the app.
  ///
  /// In zh, this message translates to:
  /// **'自建服务器'**
  String get accountServerOwn;

  /// Below the ways to continue on the first page: signing up and logging in are the same.
  ///
  /// In zh, this message translates to:
  /// **'没有账号会自动注册，有账号会直接登录。'**
  String get accountOneWay;

  /// Button: sign up or log in with an email address.
  ///
  /// In zh, this message translates to:
  /// **'用邮箱继续'**
  String get accountWithEmail;

  /// Button: sign up or log in with a phone number.
  ///
  /// In zh, this message translates to:
  /// **'用手机号继续'**
  String get accountWithPhone;

  /// Shown on the first page when the chosen server has closed the sign-up.
  ///
  /// In zh, this message translates to:
  /// **'这台服务器现在只让已有账号登录，不接受新账号。'**
  String get accountOnlyLogIn;

  /// Shown on the first page for the ways that the chosen server takes for logging in and not for signing up.
  ///
  /// In zh, this message translates to:
  /// **'{ways}：只能登录已有账号，不能注册新的。'**
  String accountOnlyLogInWith(String ways);

  /// At the bottom of the first page, above the links to the two texts. The age is the one in the rules of use.
  ///
  /// In zh, this message translates to:
  /// **'继续即表示你已满 16 岁，同意使用规则，看过隐私说明。'**
  String get accountTerms;

  /// Link to the rules of use on the website.
  ///
  /// In zh, this message translates to:
  /// **'使用规则'**
  String get accountRules;

  /// Link to the privacy policy on the website.
  ///
  /// In zh, this message translates to:
  /// **'隐私说明'**
  String get accountPrivacy;

  /// Link to the page on the website that answers the usual questions and says how to write to the makers of the app.
  ///
  /// In zh, this message translates to:
  /// **'帮助和联系'**
  String get accountHelp;

  /// Notice on the first page after a takeover from another phone ended early.
  ///
  /// In zh, this message translates to:
  /// **'上次的登录没有做完，已经取消。账号还在原来的手机上，那边一切照旧。'**
  String get accountTakeoverEnded;

  /// Notice on the first page: the server had deleted the account at the wish of the user, who only learns of it now
  ///
  /// In zh, this message translates to:
  /// **'账号已经注销，这台手机上的聊天记录也删掉了。'**
  String get accountDeletedHere;

  /// A way to sign up and log in.
  ///
  /// In zh, this message translates to:
  /// **'邮箱'**
  String get accountMethodEmail;

  /// A way to sign up and log in.
  ///
  /// In zh, this message translates to:
  /// **'手机号'**
  String get accountMethodPhone;

  /// A way to sign up and log in.
  ///
  /// In zh, this message translates to:
  /// **'Google 账号'**
  String get accountMethodGoogle;

  /// A way to sign up and log in.
  ///
  /// In zh, this message translates to:
  /// **'Apple 账号'**
  String get accountMethodApple;

  /// A way to sign up and log in: an account without any personal information, which a key on the phone stands for.
  ///
  /// In zh, this message translates to:
  /// **'密钥身份'**
  String get accountMethodKey;

  /// As accountMethodEmail and the others, in a list after the first one: languages with capital letters begin only the list with one
  ///
  /// In zh, this message translates to:
  /// **'{method, select, email{邮箱} phone{手机号} google{Google 账号} apple{Apple 账号} other{密钥身份}}'**
  String accountMethodInList(String method);

  /// Between the entries of a list in one line.
  ///
  /// In zh, this message translates to:
  /// **'、'**
  String get accountListComma;

  /// Heading of the page on which the user chooses the server.
  ///
  /// In zh, this message translates to:
  /// **'选择服务器'**
  String get accountServerHeading;

  /// Below the heading of the page on which the user chooses the server.
  ///
  /// In zh, this message translates to:
  /// **'账号建在一台服务器上，以后不能换到别的服务器。不同 U社 服务器上的人可以互相聊天，也可以加入对方服务器上的社群。'**
  String get accountServerIntro;

  /// Below the choice of a self-hosted server.
  ///
  /// In zh, this message translates to:
  /// **'群主或个人自己架设的'**
  String get accountServerOwnHint;

  /// Label of the field for the name of a self-hosted server.
  ///
  /// In zh, this message translates to:
  /// **'服务器名称'**
  String get accountServerName;

  /// Below the field for the name of a self-hosted server.
  ///
  /// In zh, this message translates to:
  /// **'向运营者要，例如 chat.example.org'**
  String get accountServerNameHelper;

  /// Button: chooses the server that the page shows.
  ///
  /// In zh, this message translates to:
  /// **'使用这台服务器'**
  String get accountServerUse;

  /// Below the name of a self-hosted server, before the user chooses it.
  ///
  /// In zh, this message translates to:
  /// **'只用你信得过的人运营的服务器。运营者看不到加密的聊天内容，但是看得到你加入了哪些社群、和谁联系、什么时候收发消息，还有你的 IP 地址。'**
  String get accountServerTrust;

  /// Row about a server: the ways to sign up there.
  ///
  /// In zh, this message translates to:
  /// **'注册方式'**
  String get accountServerSignUp;

  /// Row about a server: nobody can sign up there.
  ///
  /// In zh, this message translates to:
  /// **'不接受新账号'**
  String get accountServerNoSignUp;

  /// Row about a server: whether signing up needs an invite code.
  ///
  /// In zh, this message translates to:
  /// **'新账号'**
  String get accountServerInvite;

  /// Row about a server: signing up needs an invite code.
  ///
  /// In zh, this message translates to:
  /// **'要邀请码'**
  String get accountServerInviteNeeded;

  /// Row about a server: signing up needs no invite code.
  ///
  /// In zh, this message translates to:
  /// **'不要邀请码'**
  String get accountServerInviteFree;

  /// Label of how long a server keeps private messages
  ///
  /// In zh, this message translates to:
  /// **'私聊消息'**
  String get accountServerPrivateDays;

  /// Label of how long a server keeps the messages of communities
  ///
  /// In zh, this message translates to:
  /// **'社群消息'**
  String get accountServerCommunityDays;

  /// Below the row about how long community messages are kept.
  ///
  /// In zh, this message translates to:
  /// **'默认值，群主可以改成 {min} 到 {max} 天'**
  String accountServerCommunityDaysHint(int min, int max);

  /// A number of days.
  ///
  /// In zh, this message translates to:
  /// **'{count} 天'**
  String accountDays(int count);

  /// Row about a server: whether private chats can hide the IP address of the user there.
  ///
  /// In zh, this message translates to:
  /// **'隐藏 IP'**
  String get accountServerRelay;

  /// Row about a server: hiding the IP address works there.
  ///
  /// In zh, this message translates to:
  /// **'可以用'**
  String get accountServerRelayYes;

  /// Row about a server: hiding the IP address does not work there.
  ///
  /// In zh, this message translates to:
  /// **'不能用，没有中继'**
  String get accountServerRelayNo;

  /// Row about a server: the version of its software.
  ///
  /// In zh, this message translates to:
  /// **'服务器软件的版本'**
  String get accountServerVersion;

  /// Above the email address and the web page that the operator of a server left for whoever looks for them
  ///
  /// In zh, this message translates to:
  /// **'怎样找到 {server} 的运营者'**
  String accountContactTitle(String server);

  /// Row with the web address that the operator of a server left. A tap copies it
  ///
  /// In zh, this message translates to:
  /// **'网页'**
  String get accountContactPage;

  /// Below the email address and the web page that the operator of a server left. Somebody else may have got into the operator's account and written them, so commonOperatorNeeds follows on a line of its own, or stands further up on the page
  ///
  /// In zh, this message translates to:
  /// **'是运营者自己留的，App 没有核实过。'**
  String get accountContactText;

  /// Next to a progress line, where the email address and the web page of the operator will be
  ///
  /// In zh, this message translates to:
  /// **'正在问服务器怎样找到运营者'**
  String get accountContactAsking;

  /// Below accountContactTitle when the operator of a server has left neither an email address nor a web page
  ///
  /// In zh, this message translates to:
  /// **'运营者没有留下联系方式。可以问介绍你来这台服务器的人。'**
  String get accountContactNone;

  /// Title of the row and of the page with what the operator of the server announces.
  ///
  /// In zh, this message translates to:
  /// **'服务器公告'**
  String get accountAnnouncements;

  /// Shown on the page of announcements when there are none.
  ///
  /// In zh, this message translates to:
  /// **'目前没有公告'**
  String get accountAnnouncementsNone;

  /// Heading of the page that asks for the email address.
  ///
  /// In zh, this message translates to:
  /// **'你的邮箱'**
  String get accountEmailHeading;

  /// Below the heading of the page that asks for the email address.
  ///
  /// In zh, this message translates to:
  /// **'会发一个 6 位数字的验证码到这个邮箱。服务器不保存邮箱地址本身，只保存由它算出来的一个值，用来在登录时认出账号。别的用户看不到你的邮箱。'**
  String get accountEmailIntro;

  /// Label of the field for the email address.
  ///
  /// In zh, this message translates to:
  /// **'邮箱地址'**
  String get accountEmailLabel;

  /// Heading of the page that asks for the phone number.
  ///
  /// In zh, this message translates to:
  /// **'你的手机号'**
  String get accountPhoneHeading;

  /// Below the heading of the page that asks for the phone number.
  ///
  /// In zh, this message translates to:
  /// **'会用短信发一个 6 位数字的验证码到这个号码。服务器不保存号码本身，只保存由它算出来的一个值，用来在登录时认出账号。别的用户看不到你的手机号。'**
  String get accountPhoneIntro;

  /// Label of the field for the phone number.
  ///
  /// In zh, this message translates to:
  /// **'手机号，带国家或地区代码'**
  String get accountPhoneLabel;

  /// Notice on the page that asks for the phone number when it is one of mainland China.
  ///
  /// In zh, this message translates to:
  /// **'中国大陆的手机号在运营商那里是实名登记的，查得到是谁的。重视匿名的话，可以改用邮箱或者密钥身份。'**
  String get accountPhoneRealName;

  /// Label of the field for the invite code.
  ///
  /// In zh, this message translates to:
  /// **'邀请码'**
  String get accountInviteLabel;

  /// Below the field for the invite code.
  ///
  /// In zh, this message translates to:
  /// **'注册新账号要用，向 {server} 的运营者要。已有账号的不用填'**
  String accountInviteHelper(String server);

  /// Button: sends a code to the address.
  ///
  /// In zh, this message translates to:
  /// **'发送验证码'**
  String get accountSendCode;

  /// Next to a progress bar, while the phone solves the puzzle of the server.
  ///
  /// In zh, this message translates to:
  /// **'正在做人机检查，用来挡住批量注册'**
  String get accountHumanCheck;

  /// Heading of the page that asks for the code.
  ///
  /// In zh, this message translates to:
  /// **'输入验证码'**
  String get accountCodeHeading;

  /// Below the heading of the page that asks for the code.
  ///
  /// In zh, this message translates to:
  /// **'已经发到 {address}，{minutes} 分钟内有效。'**
  String accountCodeIntro(String address, int minutes);

  /// Label of the field for the code.
  ///
  /// In zh, this message translates to:
  /// **'6 位数字'**
  String get accountCodeLabel;

  /// Button: sends another code to the same address.
  ///
  /// In zh, this message translates to:
  /// **'重新发送'**
  String get accountCodeResend;

  /// On the button that sends another code, while it is too early for that.
  ///
  /// In zh, this message translates to:
  /// **'{wait}后可以重新发送'**
  String accountCodeResendIn(String wait);

  /// Shown for a moment after another code was sent.
  ///
  /// In zh, this message translates to:
  /// **'已经发了一个新的验证码'**
  String get accountCodeResent;

  /// Below the code field when the code went to an email address.
  ///
  /// In zh, this message translates to:
  /// **'没有收到时，看看是不是在垃圾邮件里，地址有没有写错。'**
  String get accountCodeNone;

  /// Below the code field when the code went to a phone number.
  ///
  /// In zh, this message translates to:
  /// **'没有收到时，检查一下号码有没有写错，手机信号好不好。'**
  String get accountCodeNoneSms;

  /// Heading once the code is right and the account has a login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'输入登录保护口令'**
  String get accountGuardHeading;

  /// Below the heading that asks for the login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'验证码对了。这个账号设了登录保护口令，在新手机上登录还要输入它。'**
  String get accountGuardIntro;

  /// Label of the field for the login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'登录保护口令'**
  String get accountGuardLabel;

  /// Button: what to do without the login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'忘了口令'**
  String get accountGuardForgot;

  /// What to do without the login passphrase.
  ///
  /// In zh, this message translates to:
  /// **'如果还有登录着这个账号的手机，在那台手机的“我的”里打开“账号与备份”，收一次验证码就能更改或者关掉口令。\n\n没有这样的手机时，联系 {server} 的运营者。运营者核实是你本人以后，可以替你关掉口令。没有自动的办法。'**
  String accountGuardForgotText(String server);

  /// Button: logs in with what was typed.
  ///
  /// In zh, this message translates to:
  /// **'登录'**
  String get accountLogIn;

  /// The typed text cannot be the name of a server.
  ///
  /// In zh, this message translates to:
  /// **'这不是服务器名称。请填运营者给你的名称，例如 chat.example.org，不是网页的地址。'**
  String get accountErrorNotServerName;

  /// Nothing answers at the typed name.
  ///
  /// In zh, this message translates to:
  /// **'连不上 {server}。请检查名称有没有写错，再检查网络。'**
  String accountErrorServerUnreachable(String server);

  /// Something answers at the typed name that the app cannot use.
  ///
  /// In zh, this message translates to:
  /// **'{server} 不是 U社 的服务器，或者它的版本这个 App 用不了。'**
  String accountErrorServerUnsupported(String server);

  /// The server gives itself another name than the typed one.
  ///
  /// In zh, this message translates to:
  /// **'{server} 自报的名称不是这个，App 没有继续。请向运营者核对服务器名称。'**
  String accountErrorServerMismatch(String server);

  /// The typed text is no email address.
  ///
  /// In zh, this message translates to:
  /// **'这不是完整的邮箱地址，请检查。'**
  String get accountErrorEmailInvalid;

  /// The typed text is no number that can get an SMS.
  ///
  /// In zh, this message translates to:
  /// **'这个号码收不了短信。请连国家或地区代码一起写，例如 +86 138 0013 8000。固定电话不行。'**
  String get accountErrorPhoneInvalid;

  /// The server does not take this way of logging in.
  ///
  /// In zh, this message translates to:
  /// **'这台服务器不再接受{method, select, email{用邮箱} phone{用手机号} google{用 Google 账号} apple{用 Apple 账号} key{用密钥身份} other{这样}}登录。请返回，换一种方式。'**
  String accountErrorMethodDisabled(String method);

  /// The code is right, there is no account, and nobody can sign up this way.
  ///
  /// In zh, this message translates to:
  /// **'{method, select, email{这个邮箱} phone{这个手机号} google{这个 Google 账号} apple{这个 Apple 账号} other{它}}在这台服务器上没有账号，这台服务器现在也不接受这样注册。请返回，换一种方式，或者换一台服务器。'**
  String accountErrorNoSignUp(String method);

  /// The code is right, there is no account, and a new one needs an invite code.
  ///
  /// In zh, this message translates to:
  /// **'{method, select, phone{这个手机号} other{这个邮箱}}在这台服务器上还没有账号，注册新账号要邀请码。请返回上一步填写。'**
  String accountErrorInviteRequired(String method);

  /// The server does not take the invite code.
  ///
  /// In zh, this message translates to:
  /// **'这个邀请码用不了：写错了，过期了，或者已经用完。已有账号的可以不填。'**
  String get accountErrorInviteInvalid;

  /// The server sends no more codes for now.
  ///
  /// In zh, this message translates to:
  /// **'验证码发得太频繁了，请稍后再试。'**
  String get accountErrorTooManyCodes;

  /// The server sends no more codes for now, and says how long.
  ///
  /// In zh, this message translates to:
  /// **'验证码发得太频繁了，请 {wait}后再试。'**
  String accountErrorTooManyCodesWait(String wait);

  /// The server could not send the code.
  ///
  /// In zh, this message translates to:
  /// **'验证码没有发出去。请过一会儿再试，或者返回换一种方式。'**
  String get accountErrorDelivery;

  /// Below the code field: the code is wrong.
  ///
  /// In zh, this message translates to:
  /// **'验证码不对，请看清楚再输一次'**
  String get accountErrorCodeInvalid;

  /// The code is too old or was wrong too often.
  ///
  /// In zh, this message translates to:
  /// **'这个验证码不能用了：过了时间，或者错了太多次。请重新发送一个。'**
  String get accountErrorCodeExpired;

  /// Below the field for the login passphrase: it is wrong.
  ///
  /// In zh, this message translates to:
  /// **'口令不对，请再输一次'**
  String get accountErrorGuardInvalid;

  /// Below the field for the login passphrase: it is wrong, and cannot be tried again yet.
  ///
  /// In zh, this message translates to:
  /// **'口令不对，而且错得太多了，请 {wait}后再试。在那之前输对了也不行。'**
  String accountErrorGuardWait(String wait);

  /// The account was deleted, or the operator closed it: the server does not say which.
  ///
  /// In zh, this message translates to:
  /// **'这个账号已经注销，或者被服务器的运营者停用了，不能再登录。'**
  String get accountErrorDeleted;

  /// The login was for another account than the one on this phone.
  ///
  /// In zh, this message translates to:
  /// **'这次登录的是另一个账号，手机上的内容没有变。请用原来的账号登录。'**
  String get accountErrorOtherAccount;

  /// Heading when the message history of the account cannot be opened.
  ///
  /// In zh, this message translates to:
  /// **'打不开手机上的聊天记录'**
  String get accountArchiveHeading;

  /// Why the message history cannot be opened: its key is missing.
  ///
  /// In zh, this message translates to:
  /// **'打开它的密钥不在了，常见的原因是记录从另一台手机复制过来。这份记录谁也打不开了。原来那台手机还在的话，那上面的记录是好的。'**
  String get accountArchiveKeyMissing;

  /// Why the message history cannot be opened: it is damaged.
  ///
  /// In zh, this message translates to:
  /// **'文件损坏了，读不出来。'**
  String get accountArchiveDamaged;

  /// Why the message history cannot be opened when accountRepair can help.
  ///
  /// In zh, this message translates to:
  /// **'存聊天记录的文件坏了一部分。先试试修复：还读得出的都能留下来。'**
  String get accountArchiveRepairable;

  /// Below keysHereTitle, for a key identity whose message history cannot be opened and can perhaps be repaired (accountRepair): what logging in with the key does.
  ///
  /// In zh, this message translates to:
  /// **'修不好的话，就用它登录：账号还是原来的，只是手机上这份打不开的记录会删掉，再从备份文件或者服务器找回能找回的。'**
  String get accountArchiveRepairFirst;

  /// Button and heading of the page that saves what can still be read of a damaged message history.
  ///
  /// In zh, this message translates to:
  /// **'修复聊天记录'**
  String get accountRepair;

  /// Below accountRepair: what it does.
  ///
  /// In zh, this message translates to:
  /// **'手机上存聊天记录的文件坏了一部分，那里面的消息读不出来了。修复会把还读得出的抄进一份新的，以后就用新的。'**
  String get accountRepairIntro;

  /// First of the things to know before accountRepairGo.
  ///
  /// In zh, this message translates to:
  /// **'读不出来的找不回来'**
  String get accountRepairLost;

  /// Below accountRepairLost.
  ///
  /// In zh, this message translates to:
  /// **'坏掉的那些消息，修复以后也不会回来。'**
  String get accountRepairLostText;

  /// Second of the things to know before accountRepairGo.
  ///
  /// In zh, this message translates to:
  /// **'App 要停几秒钟'**
  String get accountRepairRests;

  /// Below accountRepairRests; whether this phone is still logged in.
  ///
  /// In zh, this message translates to:
  /// **'{login, select, here{这段时间不收发消息，还没发出去的，修好以后接着发。记录很多的话，要久一点。} other{记录很多的话，要久一点。}}'**
  String accountRepairRestsText(String login);

  /// Third of the things to know before accountRepairGo: what the phone is logged in with can be damaged as well.
  ///
  /// In zh, this message translates to:
  /// **'可能要重新登录一次'**
  String get accountRepairLogIn;

  /// Below accountRepairLogIn; by the kind of account.
  ///
  /// In zh, this message translates to:
  /// **'{kind, select, key{密钥还在这台手机上，点一下就行。} other{登录以后，这台手机接着用原来的密钥。中间在别的手机上登录过的，要用恢复密钥、恢复密码或者备份文件取回密钥。}}'**
  String accountRepairLogInText(String kind);

  /// Title of a warning before accountRepairGo: the account has no recovery key. recoveryHeading is the button that goes with it.
  ///
  /// In zh, this message translates to:
  /// **'先留一把恢复密钥'**
  String get accountRepairNoRecovery;

  /// Below accountRepairNoRecovery.
  ///
  /// In zh, this message translates to:
  /// **'这个账号还没有恢复密钥。这台手机上的密钥要是也坏了，没有它就只能重新设置加密，和你私聊的人都会看到提醒。'**
  String get accountRepairNoRecoveryText;

  /// Button that begins with accountRepair.
  ///
  /// In zh, this message translates to:
  /// **'开始修复'**
  String get accountRepairGo;

  /// Above the progress of accountRepair.
  ///
  /// In zh, this message translates to:
  /// **'正在抄还读得出的记录'**
  String get accountRepairing;

  /// Heading once accountRepair is through.
  ///
  /// In zh, this message translates to:
  /// **'修好了'**
  String get accountRepaired;

  /// Below accountRepaired when nothing was lost.
  ///
  /// In zh, this message translates to:
  /// **'聊天记录一条也没有少。'**
  String get accountRepairedAll;

  /// Below accountRepaired: how many messages were lost.
  ///
  /// In zh, this message translates to:
  /// **'有 {count} 条消息没能找回，其余的都在。'**
  String accountRepairedLost(int count);

  /// Title of a note below accountRepaired: some settings were lost.
  ///
  /// In zh, this message translates to:
  /// **'看一眼设置'**
  String get accountRepairedSettings;

  /// Below accountRepairedSettings.
  ///
  /// In zh, this message translates to:
  /// **'有些设置可能回到了最初的样子，比如通知和隐私。'**
  String get accountRepairedSettingsText;

  /// Below accountLogInAgainHeading on the page with accountRepaired.
  ///
  /// In zh, this message translates to:
  /// **'登录以后，留下来的聊天记录接着用。'**
  String get accountRepairedLogIn;

  /// Error: accountRepair was stopped because the app went to the background.
  ///
  /// In zh, this message translates to:
  /// **'App 到了后台，系统让修复停下了，什么也没有变。请再试一次，做完以前不要离开 App。'**
  String get accountRepairSuspended;

  /// Error: no space for accountRepair.
  ///
  /// In zh, this message translates to:
  /// **'手机的存储空间不够了，什么也没有变。修复要先抄出一份新的，和现在的记录差不多大。请腾出一些地方再试。'**
  String get accountRepairNoSpace;

  /// Error: accountRepair cannot help. accountArchiveStartOver is on the page before.
  ///
  /// In zh, this message translates to:
  /// **'这份记录一点也读不出来，修不好了。返回以后，可以从头再来。'**
  String get accountRepairNothing;

  /// Why the message history cannot be opened: the app is too old.
  ///
  /// In zh, this message translates to:
  /// **'它是更新版本的 App 写的，这个版本打不开。请更新 App，记录没有改动，也没有删除。'**
  String get accountArchiveTooNew;

  /// Button: deletes the message history that cannot be opened.
  ///
  /// In zh, this message translates to:
  /// **'从头再来'**
  String get accountArchiveStartOver;

  /// What starting over does.
  ///
  /// In zh, this message translates to:
  /// **'从头再来会删掉手机上这份打不开的记录和账号的数据，然后可以重新登录。有备份文件或者恢复密钥的，登录以后可以用来找回聊天记录。'**
  String get accountArchiveStartOverHint;

  /// Title of the question before starting over.
  ///
  /// In zh, this message translates to:
  /// **'删掉这份记录？'**
  String get accountArchiveStartOverTitle;

  /// Added to the question before starting over: what key identities need.
  ///
  /// In zh, this message translates to:
  /// **'密钥身份的账号要用 12 个词或者密钥文件才能再登录。两样都没有的话，这个账号就找不回来了。'**
  String get accountArchiveStartOverKey;

  /// Heading after the login has made a new account.
  ///
  /// In zh, this message translates to:
  /// **'账号建好了'**
  String get accountNewHeading;

  /// Below the heading after the login has made a new account.
  ///
  /// In zh, this message translates to:
  /// **'账号里不含你的邮箱或手机号，别人看不到你是用什么注册的。'**
  String get accountNewIntro;

  /// For whoever expected to get into their old account.
  ///
  /// In zh, this message translates to:
  /// **'本来想登录原来的账号？那就是上次用的是另一个邮箱、手机号、Google 或 Apple 账号，或者另一台服务器。可以在“我的”里退出登录，再用原来的那一个登录。'**
  String get accountNewUnexpected;

  /// Button on the first page that signs up or logs in with a key identity.
  ///
  /// In zh, this message translates to:
  /// **'用密钥身份继续'**
  String get accountWithKey;

  /// The name of the login service Google.
  ///
  /// In zh, this message translates to:
  /// **'Google'**
  String get accountServiceGoogle;

  /// The name of the login service Apple.
  ///
  /// In zh, this message translates to:
  /// **'Apple'**
  String get accountServiceApple;

  /// Button on the first page, and the heading of the page after it: sign up or log in with an account of this service, Google or Apple.
  ///
  /// In zh, this message translates to:
  /// **'用 {service} 账号继续'**
  String accountWithService(String service);

  /// What logging in with Google or Apple means, before the user goes there.
  ///
  /// In zh, this message translates to:
  /// **'在 {service} 那里登录，由它告诉服务器你是谁。服务器不保存你的邮箱和名字，只保存由账号编号算出来的一个值，用来在登录时认出账号。{service} 会知道你登录了 U社。'**
  String accountServiceIntro(String service);

  /// While the login page of Google or Apple is open in the browser.
  ///
  /// In zh, this message translates to:
  /// **'请在打开的网页上登录 {service}，登录完会回到这里。网页关掉了或者打不开，可以再打开一次，也可以换一种方式。'**
  String accountServiceInBrowser(String service);

  /// Button: opens the login page of Google or Apple in the browser once more.
  ///
  /// In zh, this message translates to:
  /// **'再打开一次登录页'**
  String get accountServiceOpenAgain;

  /// Heading once Google or Apple has answered in the browser: asks whether to go on with that account.
  ///
  /// In zh, this message translates to:
  /// **'登录这个账号？'**
  String get accountServiceAskHeading;

  /// Below the email address of the Google account that the answer from the browser is for.
  ///
  /// In zh, this message translates to:
  /// **'不是你刚才登录的账号，就不要继续：登进去会是别人的账号，你在里面写的，那个人都看得到。'**
  String get accountServiceAsk;

  /// Instead of accountServiceAsk when the service, Apple, gave no email address.
  ///
  /// In zh, this message translates to:
  /// **'{service} 没有说是哪个账号。登录以后要是发现不是你的，就退出登录，换一种方式再试。'**
  String accountServiceUnknown(String service);

  /// Button: the Google or Apple account is not the one of the user.
  ///
  /// In zh, this message translates to:
  /// **'不是我的账号'**
  String get accountServiceNotMine;

  /// This phone has no component for logging in with the service, and its page cannot be opened either.
  ///
  /// In zh, this message translates to:
  /// **'这台手机上用不了 {service} 登录，请换一种方式。'**
  String accountServiceNoWay(String service);

  /// The service sent the user back without letting them in.
  ///
  /// In zh, this message translates to:
  /// **'{service} 没有让你登录，也可能是登录取消了。可以再试一次，或者返回换一种方式。'**
  String accountErrorServiceFailed(String service);

  /// The server refused the token of the service.
  ///
  /// In zh, this message translates to:
  /// **'服务器不认 {service} 的答复。请再登录一次；还是不行的话，返回换一种方式。'**
  String accountErrorServiceAnswer(String service);

  /// More than 10 minutes went by since the user started to log in with Google or Apple.
  ///
  /// In zh, this message translates to:
  /// **'隔得太久，这次登录过期了。请再来一次。'**
  String get accountErrorServiceExpired;

  /// Signing up with this Google or Apple account needs an invite code; the field for it is on the same page.
  ///
  /// In zh, this message translates to:
  /// **'这个 {service} 账号还没有在这台服务器上注册过。注册新账号要邀请码，请填好再继续。'**
  String accountErrorServiceInvite(String service);

  /// Button that goes back to the first page, where the user chooses how to log in.
  ///
  /// In zh, this message translates to:
  /// **'换一种方式'**
  String get accountServiceOtherWay;

  /// Title of how long a server keeps messages
  ///
  /// In zh, this message translates to:
  /// **'消息在服务器上保留多久'**
  String get accountServerKeeps;

  /// Below how long the server keeps messages
  ///
  /// In zh, this message translates to:
  /// **'到期以后，这台服务器把自己那一份删掉，手机上的聊天记录不受影响。对方在别的服务器上的话，那台服务器按自己的期限删。'**
  String get accountServerKeepsText;

  /// On the first page: the user opened a link to a person or a community before logging in.
  ///
  /// In zh, this message translates to:
  /// **'登录或注册以后，会接着打开你刚才点的链接。'**
  String get accountLinkWaits;

  /// Below the address, before the user does something that cannot be taken back: a code goes there first.
  ///
  /// In zh, this message translates to:
  /// **'会发一个 6 位数字的验证码到这里，确认是你本人。'**
  String get accountReauthCode;

  /// The code is wrong, and this is how often the user can still try.
  ///
  /// In zh, this message translates to:
  /// **'验证码不对，还能再试 {count} 次'**
  String accountErrorCodeInvalidLeft(int count);

  /// Below the Google or Apple account of the user, before they confirm something with it
  ///
  /// In zh, this message translates to:
  /// **'去 {service} 登录一次，确认是你本人。'**
  String accountReauthService(String service);

  /// Button that sends the user to Google or Apple to confirm that it is them
  ///
  /// In zh, this message translates to:
  /// **'用 {service} 验证'**
  String accountReauthServiceGo(String service);

  /// While the user confirms that it is them on the page of Google or Apple in the browser
  ///
  /// In zh, this message translates to:
  /// **'请在打开的网页上登录 {service}，登录完会回到这里。网页关掉了或者打不开，可以再打开一次。'**
  String accountReauthServiceInBrowser(String service);

  /// The phone has no way to the login page of Google or Apple, which the user needs to confirm that it is them
  ///
  /// In zh, this message translates to:
  /// **'这台手机打不开 {service} 的登录页。先装一个能打开网页的 App，再试一次。'**
  String accountReauthServiceNoWay(String service);

  /// Google or Apple sent the user back without confirming that it is them
  ///
  /// In zh, this message translates to:
  /// **'{service} 没有让你登录，也可能是登录取消了。请再试一次。'**
  String accountErrorReauthFailed(String service);

  /// The server did not accept what Google or Apple answered when the user confirmed that it is them
  ///
  /// In zh, this message translates to:
  /// **'服务器不认 {service} 的答复，请再登录一次。'**
  String accountErrorReauthAnswer(String service);

  /// The user confirmed with another Google or Apple account than that of the account
  ///
  /// In zh, this message translates to:
  /// **'刚才登录的不是这个账号用的 {service} 账号，请换一个再试。'**
  String accountErrorReauthOther(String service);

  /// The same where the app knows the email address of the right Google or Apple account
  ///
  /// In zh, this message translates to:
  /// **'刚才登录的不是这个账号用的 {service} 账号，请用 {email} 登录。'**
  String accountErrorReauthOtherThan(String service, String email);

  /// Banner on every tab: the user logged out here and kept the messages
  ///
  /// In zh, this message translates to:
  /// **'你退出了登录，现在只能看'**
  String get accountNoticeLoggedOut;

  /// Banner on every tab: the user has to log in once more
  ///
  /// In zh, this message translates to:
  /// **'要重新登录，才能收发消息'**
  String get accountNoticeLogInAgain;

  /// Banner on every tab: the server does not know this phone any more
  ///
  /// In zh, this message translates to:
  /// **'账号不在这台手机上登录了，现在只能看'**
  String get accountNoticeDeviceGone;

  /// Banner on every tab: the server does not know this phone any more, and most likely the operator closed the account
  ///
  /// In zh, this message translates to:
  /// **'账号多半被运营者停用了，现在只能看'**
  String get accountNoticeStopped;

  /// Banner on every tab: the server says that the account was deleted or closed
  ///
  /// In zh, this message translates to:
  /// **'服务器上没有这个账号了，留下的记录只能看'**
  String get accountNoticeGone;

  /// Banner on every tab: the account was deleted
  ///
  /// In zh, this message translates to:
  /// **'账号已经注销，留下的记录只能看'**
  String get accountNoticeDeleted;

  /// Banner on every tab: the operator suspended the account
  ///
  /// In zh, this message translates to:
  /// **'账号被暂停了，只能收，不能发'**
  String get accountNoticeSuspended;

  /// Banner on every tab: the last login was not completed
  ///
  /// In zh, this message translates to:
  /// **'上次登录没有做完，现在只能看'**
  String get accountNoticeTakeoverEnded;

  /// Banner on every tab: the phone has no network
  ///
  /// In zh, this message translates to:
  /// **'没有网络，连上以后自动收发消息'**
  String get accountNoNetwork;

  /// Banner on every tab: the server does not answer, and the app keeps trying
  ///
  /// In zh, this message translates to:
  /// **'连不上你的服务器，正在重试'**
  String get accountServerSilent;

  /// Banner on every tab: the server's certificate is not good at the time that the phone has, most likely because the phone's date is wrong. The app keeps trying
  ///
  /// In zh, this message translates to:
  /// **'连不上你的服务器，请看看手机的日期对不对'**
  String get accountWrongDate;

  /// Banner on every tab: this phone has too little space left, so no new messages come in. Opens the page “Storage”
  ///
  /// In zh, this message translates to:
  /// **'手机的存储空间不够了，收不到新消息'**
  String get accountStorageFull;

  /// Banner on every tab: connecting takes longer than usual
  ///
  /// In zh, this message translates to:
  /// **'正在连接服务器'**
  String get accountConnecting;

  /// Button and row: logs in to the account that was on this phone
  ///
  /// In zh, this message translates to:
  /// **'重新登录'**
  String get accountLogInAgain;

  /// Page about a phone where the user logged out and kept the messages
  ///
  /// In zh, this message translates to:
  /// **'你退出了登录'**
  String get accountLoggedOutHeading;

  /// The same in full
  ///
  /// In zh, this message translates to:
  /// **'聊天记录还在这台手机上，只能看。重新登录以后，就能接着收发消息。'**
  String get accountLoggedOutText;

  /// Page about a phone that has to log in once more
  ///
  /// In zh, this message translates to:
  /// **'要重新登录一次'**
  String get accountLogInAgainHeading;

  /// The same in full: both possible reasons, and that nothing is lost
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者让每台手机都重新登录，或者这台手机上的登录信息坏了、修复聊天记录时没能留住。聊天记录还在，登录以后接着用。不要删掉 App：删了，记录就没有了。'**
  String get accountLogInAgainText;

  /// Page about a phone that the server does not know any more
  ///
  /// In zh, this message translates to:
  /// **'账号不在这台手机上了'**
  String get accountDeviceGoneHeading;

  /// The same in full: all the possible reasons, the usual one first
  ///
  /// In zh, this message translates to:
  /// **'多半是你在另一台手机上登录了：一个账号同一时间只在一台手机上用。也可能是有人移除了这台手机、更换了密钥、注销了账号，或者服务器的运营者停用了它。这台手机上的聊天记录还在，只能看。'**
  String get accountDeviceGoneText;

  /// Title of the note for somebody who did none of that
  ///
  /// In zh, this message translates to:
  /// **'都不是你做的？'**
  String get accountDeviceGoneNotYou;

  /// What to do then; by the kind of account
  ///
  /// In zh, this message translates to:
  /// **'那多半是有人进了你的账号。马上在这里重新登录，让那台手机退出。{kind, select, key{对方手里有你的 12 个词或者密钥文件，登录以后要更换密钥。} other{登录以后，换掉邮箱、Google 或者 Apple 账号的密码。用验证码登录的，还要设一个登录保护口令。}}'**
  String accountDeviceGoneNotYouText(String kind);

  /// Page about an account that the operator has most likely closed
  ///
  /// In zh, this message translates to:
  /// **'账号多半被停用了'**
  String get accountStoppedHeading;

  /// The same in full: why that is likely, what else it can be, and how to find out
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者暂停过这个账号。现在申诉的时间过了，服务器也不认得这台手机了：多半是运营者停用了它，那就恢复不了了；也可能是账号在另一台手机上登录了。重新登录一次就知道。这台手机上的聊天记录还能看，也能导出。'**
  String get accountStoppedText;

  /// Title of the note about an account that turns out not to be closed; it is read before logging in again, because the page is gone afterwards
  ///
  /// In zh, this message translates to:
  /// **'要是还登录得了'**
  String get accountStoppedStillIn;

  /// What that means and what to do then; by the kind of account
  ///
  /// In zh, this message translates to:
  /// **'那账号没有被停用，是在另一台手机上登录过。如果那不是你，就是有人进了你的账号。{kind, select, key{对方手里有你的 12 个词或者密钥文件，登录以后马上更换密钥。} other{登录以后，马上换掉邮箱、Google 或者 Apple 账号的密码。用验证码登录的，还要设一个登录保护口令。}}'**
  String accountStoppedStillInText(String kind);

  /// Page about an account that the server says was deleted or closed
  ///
  /// In zh, this message translates to:
  /// **'服务器上没有这个账号了'**
  String get accountGoneHeading;

  /// The same in full
  ///
  /// In zh, this message translates to:
  /// **'它已经注销，或者被服务器的运营者停用了，不能再登录，也不能再注册。留在这台手机上的聊天记录只能看。不想留了，或者要用别的账号，先把它从这台手机上删掉。'**
  String get accountGoneText;

  /// Page about an account that the user deleted on this phone
  ///
  /// In zh, this message translates to:
  /// **'账号已经注销'**
  String get accountDeletedHeading;

  /// The same in full
  ///
  /// In zh, this message translates to:
  /// **'这个账号不能再登录，也不能再注册。留在这台手机上的聊天记录只能看。不想留了，或者要用别的账号，先把它从这台手机上删掉。'**
  String get accountDeletedText;

  /// Page about an account that the operator suspended
  ///
  /// In zh, this message translates to:
  /// **'账号被暂停了'**
  String get accountSuspendedHeading;

  /// The same in full
  ///
  /// In zh, this message translates to:
  /// **'服务器的运营者暂停了这个账号。它还能收到消息，但是不能发消息，也不能加入社群。重新登录没有用。'**
  String get accountSuspendedText;

  /// Row: when the operator suspended the account
  ///
  /// In zh, this message translates to:
  /// **'暂停的时间'**
  String get accountSuspendedSince;

  /// Row: which rule the account broke, as the operator says. Below it stands one of the reasons that people report something for (reportsSpam and the others)
  ///
  /// In zh, this message translates to:
  /// **'理由'**
  String get accountSuspendedReason;

  /// Below accountSuspendedReason when the operator gave no reason and wrote nothing
  ///
  /// In zh, this message translates to:
  /// **'运营者没有写明，可以去问。'**
  String get accountSuspendedNoReason;

  /// Title of the note about appealing against a suspension
  ///
  /// In zh, this message translates to:
  /// **'可以申诉'**
  String get accountAppeal;

  /// How to appeal on the official server, and until when: a date and a time
  ///
  /// In zh, this message translates to:
  /// **'{until} 以前都可以申诉，账号在这之前不会被停用。申诉用邮件，地址和可能的理由都在官网上。'**
  String accountAppealOfficial(String until);

  /// How to appeal on a self-hosted server, and until when: a date and a time
  ///
  /// In zh, this message translates to:
  /// **'这台服务器不是我们运营的，请直接找它的运营者。{until} 以前都可以申诉。'**
  String accountAppealOwn(String until);

  /// What not to do while the user can still appeal. Also on the page where they delete the account
  ///
  /// In zh, this message translates to:
  /// **'这段时间里不要自己注销账号：注销以后，申诉成功也恢复不了。'**
  String get accountAppealKeep;

  /// Title of the note in place of accountAppeal once that time is over
  ///
  /// In zh, this message translates to:
  /// **'申诉的时间过了'**
  String get accountAppealOver;

  /// Below accountAppealOver: until when it was, a date and a time, and what can come now
  ///
  /// In zh, this message translates to:
  /// **'期限是 {until}。现在运营者可以停用这个账号，停用了就恢复不了。聊天记录在这台手机上，停用以后照样能看、能导出。'**
  String accountAppealOverText(String until);

  /// Button: opens the page about suspensions and appeals on the website
  ///
  /// In zh, this message translates to:
  /// **'看理由和申诉的办法'**
  String get accountAppealHow;

  /// Short message when the operator ends the suspension while the page about it is open, which closes
  ///
  /// In zh, this message translates to:
  /// **'暂停解除了，账号照常可以用'**
  String get accountSuspensionOver;

  /// In place of setting up the encryption of a key identity again, while the account is suspended: why that does not work now. The heading is the name of the step
  ///
  /// In zh, this message translates to:
  /// **'这一步要改你在服务器上的公开资料，联系人才认得新的密钥。账号暂停的时候，服务器不让改。等暂停解除以后再来。'**
  String get accountSuspendedNotNow;

  /// Button below accountSuspendedNotNow: opens the page about the suspension
  ///
  /// In zh, this message translates to:
  /// **'看账号为什么被暂停'**
  String get accountSuspendedWhy;

  /// Page about a phone with messages where the last login was not completed
  ///
  /// In zh, this message translates to:
  /// **'上次登录没有做完'**
  String get accountTakeoverEndedHeading;

  /// The same in full
  ///
  /// In zh, this message translates to:
  /// **'账号还在另一台手机上，那边一切照旧。App 关得太久，或者那台手机停掉了这次登录，就会这样。这台手机上的聊天记录还在，只能看。'**
  String get accountTakeoverEndedText;

  /// Title of the section with the way the account logs in
  ///
  /// In zh, this message translates to:
  /// **'登录方式'**
  String get accountLogInAgainMethod;

  /// Below the address: what the button does
  ///
  /// In zh, this message translates to:
  /// **'点“重新登录”，验证码就发到这里。'**
  String get accountLogInAgainCode;

  /// Below the way of a key identity whose key is still here
  ///
  /// In zh, this message translates to:
  /// **'密钥还在这台手机上，不用输入 12 个词。'**
  String get accountLogInAgainStoredKey;

  /// Below the way of a key identity whose key has left the phone
  ///
  /// In zh, this message translates to:
  /// **'要用 12 个词、密钥文件，或者这个账号的备份文件。'**
  String get accountLogInAgainBackup;

  /// Instead of the way the account logs in, where a repair of the message history has lost that; the buttons below export the messages and delete the account from this phone
  ///
  /// In zh, this message translates to:
  /// **'手机不记得你是怎样登录这个账号的了。想接着用它，请先导出聊天记录，把账号从这台手机上删掉，登录以后再导入。'**
  String get accountLoginForgotten;

  /// Button: the key on this phone is no good, log in with the backup of it
  ///
  /// In zh, this message translates to:
  /// **'用 12 个词或者密钥文件登录'**
  String get accountLogInWithBackup;

  /// Logging in again: the server has no such account any more
  ///
  /// In zh, this message translates to:
  /// **'服务器上已经没有原来的账号了，不能再登录。手机上的聊天记录没有动，还能看。'**
  String get accountErrorGone;

  /// Logging in again with Google or Apple: that was another account
  ///
  /// In zh, this message translates to:
  /// **'刚才登录的不是原来那个 {service} 账号，或者原来的账号已经注销了。手机上的内容没有变。'**
  String accountErrorNotSameAccount(String service);

  /// Logging in again: the server does not take this way of logging in any more, and the account has no other
  ///
  /// In zh, this message translates to:
  /// **'这台服务器不再接受{method, select, email{用邮箱} phone{用手机号} google{用 Google 账号} apple{用 Apple 账号} other{这样}}登录，这个账号又没有别的登录方式。请联系服务器的运营者。'**
  String accountErrorWayClosed(String method);

  /// Strip at the top: a part of the message history cannot be read; leads to accountRepair.
  ///
  /// In zh, this message translates to:
  /// **'聊天记录坏了一部分，可以修复'**
  String get accountNoticeDamaged;

  /// Strip at the top after accountRepair, until the user has seen what was lost.
  ///
  /// In zh, this message translates to:
  /// **'聊天记录修好了，有的没能找回'**
  String get accountNoticeRepaired;

  /// At the top of the tabs: this phone is replacing the key of the account and goes on with that by itself. A tap shows how far it is
  ///
  /// In zh, this message translates to:
  /// **'正在换密钥，加密的消息换完再发'**
  String get accountNoticeKeyReplacement;

  /// At the top of the tabs: this phone has not got the encryption keys of the account; a tap leads to the ways to bring them over
  ///
  /// In zh, this message translates to:
  /// **'这台手机还读不了加密的消息'**
  String get accountNoticeNotHeld;

  /// Banner on the first tab: neither a push service nor the app itself tells the user of new messages while the app is closed. A tap opens the notification settings
  ///
  /// In zh, this message translates to:
  /// **'App 没有打开时，收不到新消息的提醒'**
  String get accountNoticeNoNotifications;
}

class _AccountLocalizationsDelegate
    extends LocalizationsDelegate<AccountLocalizations> {
  const _AccountLocalizationsDelegate();

  @override
  Future<AccountLocalizations> load(Locale locale) {
    return SynchronousFuture<AccountLocalizations>(
      lookupAccountLocalizations(locale),
    );
  }

  @override
  bool isSupported(Locale locale) =>
      <String>['en', 'zh'].contains(locale.languageCode);

  @override
  bool shouldReload(_AccountLocalizationsDelegate old) => false;
}

AccountLocalizations lookupAccountLocalizations(Locale locale) {
  // Lookup logic when only language code is specified.
  switch (locale.languageCode) {
    case 'en':
      return AccountLocalizationsEn();
    case 'zh':
      return AccountLocalizationsZh();
  }

  throw FlutterError(
    'AccountLocalizations.delegate failed to load unsupported locale "$locale". This is likely '
    'an issue with the localizations generation tool. Please file an issue '
    'on GitHub with a reproducible sample app and the gen-l10n configuration '
    'that was used.',
  );
}
