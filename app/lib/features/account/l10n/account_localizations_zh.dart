// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'account_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class AccountLocalizationsZh extends AccountLocalizations {
  AccountLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get accountSlogan => '开源的社群和私聊';

  @override
  String get accountServer => '服务器';

  @override
  String get accountServerOfficial => '官方服务器';

  @override
  String get accountServerOwn => '自建服务器';

  @override
  String get accountOneWay => '没有账号会自动注册，有账号会直接登录。';

  @override
  String get accountWithEmail => '用邮箱继续';

  @override
  String get accountWithPhone => '用手机号继续';

  @override
  String get accountOnlyLogIn => '这台服务器现在只让已有账号登录，不接受新账号。';

  @override
  String accountOnlyLogInWith(String ways) {
    return '$ways：只能登录已有账号，不能注册新的。';
  }

  @override
  String get accountTerms => '继续即表示你同意使用规则，并且看过隐私说明。';

  @override
  String get accountRules => '使用规则';

  @override
  String get accountPrivacy => '隐私说明';

  @override
  String get accountTakeoverEnded => '上次的登录没有做完，已经取消。账号还在原来的手机上，那边一切照旧。';

  @override
  String get accountMethodEmail => '邮箱';

  @override
  String get accountMethodPhone => '手机号';

  @override
  String get accountMethodGoogle => 'Google 账号';

  @override
  String get accountMethodApple => 'Apple 账号';

  @override
  String get accountMethodKey => '密钥身份';

  @override
  String get accountListComma => '、';

  @override
  String get accountServerHeading => '选择服务器';

  @override
  String get accountServerIntro =>
      '账号建在一台服务器上，以后不能换到别的服务器。不同 U社 服务器上的人可以互相聊天，也可以加入对方服务器上的社群。';

  @override
  String get accountServerOwnHint => '群主或个人自己架设的';

  @override
  String get accountServerName => '服务器名称';

  @override
  String get accountServerNameHelper => '向运营者要，例如 chat.example.org';

  @override
  String get accountServerUse => '使用这台服务器';

  @override
  String get accountServerTrust =>
      '只用你信得过的人运营的服务器。运营者看不到加密的聊天内容，但是看得到你加入了哪些社群、和谁联系、什么时候收发消息，还有你的 IP 地址。';

  @override
  String get accountServerSignUp => '注册方式';

  @override
  String get accountServerNoSignUp => '不接受新账号';

  @override
  String get accountServerInvite => '新账号';

  @override
  String get accountServerInviteNeeded => '要邀请码';

  @override
  String get accountServerInviteFree => '不要邀请码';

  @override
  String get accountServerPrivateDays => '私聊消息';

  @override
  String get accountServerCommunityDays => '社群消息';

  @override
  String accountServerCommunityDaysHint(int min, int max) {
    return '默认值，群主可以改成 $min 到 $max 天';
  }

  @override
  String accountDays(int count) {
    return '$count 天';
  }

  @override
  String get accountServerRelay => '隐藏 IP';

  @override
  String get accountServerRelayYes => '可以用';

  @override
  String get accountServerRelayNo => '不能用，没有中继';

  @override
  String get accountServerVersion => '服务器软件的版本';

  @override
  String get accountAnnouncements => '服务器公告';

  @override
  String get accountAnnouncementsNone => '目前没有公告';

  @override
  String get accountEmailHeading => '你的邮箱';

  @override
  String get accountEmailIntro =>
      '会发一个 6 位数字的验证码到这个邮箱。服务器不保存邮箱地址本身，只保存由它算出来的一个值，用来在登录时认出账号。别的用户看不到你的邮箱。';

  @override
  String get accountEmailLabel => '邮箱地址';

  @override
  String get accountPhoneHeading => '你的手机号';

  @override
  String get accountPhoneIntro =>
      '会用短信发一个 6 位数字的验证码到这个号码。服务器不保存号码本身，只保存由它算出来的一个值，用来在登录时认出账号。别的用户看不到你的手机号。';

  @override
  String get accountPhoneLabel => '手机号，带国家或地区代码';

  @override
  String get accountPhoneRealName =>
      '中国大陆的手机号在运营商那里是实名登记的，查得到是谁的。重视匿名的话，可以改用邮箱或者密钥身份。';

  @override
  String get accountInviteLabel => '邀请码';

  @override
  String accountInviteHelper(String server) {
    return '注册新账号要用，向 $server 的运营者要。已有账号的不用填';
  }

  @override
  String get accountSendCode => '发送验证码';

  @override
  String get accountHumanCheck => '正在做人机检查，用来挡住批量注册';

  @override
  String get accountCodeHeading => '输入验证码';

  @override
  String accountCodeIntro(String address, int minutes) {
    return '已经发到 $address，$minutes 分钟内有效。';
  }

  @override
  String get accountCodeLabel => '6 位数字';

  @override
  String get accountCodeResend => '重新发送';

  @override
  String accountCodeResendIn(String wait) {
    return '$wait后可以重新发送';
  }

  @override
  String get accountCodeResent => '已经发了一个新的验证码';

  @override
  String get accountCodeNone => '没有收到时，看看是不是在垃圾邮件里，地址有没有写错。';

  @override
  String get accountCodeNoneSms => '没有收到时，检查一下号码有没有写错，手机信号好不好。';

  @override
  String get accountGuardHeading => '输入登录保护口令';

  @override
  String get accountGuardIntro => '验证码对了。这个账号设了登录保护口令，在新手机上登录还要输入它。';

  @override
  String get accountGuardLabel => '登录保护口令';

  @override
  String get accountGuardForgot => '忘了口令';

  @override
  String accountGuardForgotText(String server) {
    return '如果还有登录着这个账号的手机，在那台手机的“我的”里打开“账号与备份”，收一次验证码就能更改或者关掉口令。\n\n没有这样的手机时，联系 $server 的运营者。运营者核实是你本人以后，可以替你关掉口令。没有自动的办法。';
  }

  @override
  String get accountLogIn => '登录';

  @override
  String get accountErrorNotServerName =>
      '这不是服务器名称。请填运营者给你的名称，例如 chat.example.org，不是网页的地址。';

  @override
  String accountErrorServerUnreachable(String server) {
    return '连不上 $server。请检查名称有没有写错，再检查网络。';
  }

  @override
  String accountErrorServerUnsupported(String server) {
    return '$server 不是 U社 的服务器，或者它的版本这个 App 用不了。';
  }

  @override
  String accountErrorServerMismatch(String server) {
    return '$server 自报的名称不是这个，App 没有继续。请向运营者核对服务器名称。';
  }

  @override
  String get accountErrorEmailInvalid => '这不是完整的邮箱地址，请检查。';

  @override
  String get accountErrorPhoneInvalid =>
      '这个号码收不了短信。请连国家或地区代码一起写，例如 +86 138 0013 8000。固定电话不行。';

  @override
  String accountErrorMethodDisabled(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'email': '用邮箱',
      'phone': '用手机号',
      'google': '用 Google 账号',
      'apple': '用 Apple 账号',
      'key': '用密钥身份',
      'other': '这样',
    });
    return '这台服务器不再接受$_temp0登录。请返回，换一种方式。';
  }

  @override
  String accountErrorNoSignUp(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'email': '这个邮箱',
      'phone': '这个手机号',
      'google': '这个 Google 账号',
      'apple': '这个 Apple 账号',
      'other': '它',
    });
    return '$_temp0在这台服务器上没有账号，这台服务器现在也不接受这样注册。请返回，换一种方式，或者换一台服务器。';
  }

  @override
  String accountErrorInviteRequired(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'phone': '这个手机号',
      'other': '这个邮箱',
    });
    return '$_temp0在这台服务器上还没有账号，注册新账号要邀请码。请返回上一步填写。';
  }

  @override
  String get accountErrorInviteInvalid => '这个邀请码用不了：写错了，过期了，或者已经用完。已有账号的可以不填。';

  @override
  String get accountErrorTooManyCodes => '验证码发得太频繁了，请稍后再试。';

  @override
  String accountErrorTooManyCodesWait(String wait) {
    return '验证码发得太频繁了，请 $wait后再试。';
  }

  @override
  String get accountErrorDelivery => '验证码没有发出去。请过一会儿再试，或者返回换一种方式。';

  @override
  String get accountErrorCodeInvalid => '验证码不对，请看清楚再输一次';

  @override
  String get accountErrorCodeExpired => '这个验证码不能用了：过了时间，或者错了太多次。请重新发送一个。';

  @override
  String get accountErrorGuardInvalid => '口令不对，请再输一次';

  @override
  String accountErrorGuardWait(String wait) {
    return '口令不对，而且错得太多了，请 $wait后再试。在那之前输对了也不行。';
  }

  @override
  String get accountErrorDeleted => '这个账号已经注销，不能再登录。';

  @override
  String get accountErrorOtherAccount => '这次登录的是另一个账号，手机上的内容没有变。请用原来的账号登录。';

  @override
  String get accountTakeoverHeading => '账号还在另一台手机上';

  @override
  String get accountTakeoverIntro =>
      '一个账号同一时间只在一台手机上用。在这台手机上开始使用以后，那台手机会退出登录，它上面的聊天记录就不能再带过来了。';

  @override
  String get accountTakeoverGo => '不带聊天记录，直接开始用';

  @override
  String get accountTakeoverGoTitle => '不带聊天记录？';

  @override
  String get accountTakeoverGoText =>
      '那台手机会马上退出登录。它上面的聊天记录留在那里，还能看、能导出，但是不能再直接带到这台手机上。';

  @override
  String get accountTakeoverStop => '取消登录';

  @override
  String get accountArchiveHeading => '打不开手机上的聊天记录';

  @override
  String get accountArchiveKeyMissing =>
      '打开它的密钥不在了，常见的原因是记录从另一台手机复制过来。这份记录谁也打不开了。原来那台手机还在的话，那上面的记录是好的。';

  @override
  String get accountArchiveDamaged => '文件损坏了，读不出来。';

  @override
  String get accountArchiveTooNew =>
      '它是更新版本的 App 写的，这个版本打不开。请更新 App，记录没有改动，也没有删除。';

  @override
  String get accountArchiveStartOver => '从头再来';

  @override
  String get accountArchiveStartOverHint =>
      '从头再来会删掉手机上这份打不开的记录和账号的数据，然后可以重新登录。有备份文件或者恢复密钥的，登录以后可以用来找回聊天记录。';

  @override
  String get accountArchiveStartOverTitle => '删掉这份记录？';

  @override
  String get accountArchiveStartOverKey =>
      '密钥身份的账号要用助记词或者密钥文件才能再登录。两样都没有的话，这个账号就找不回来了。';

  @override
  String get accountNewHeading => '账号建好了';

  @override
  String get accountNewIntro => '账号里不含你的邮箱或手机号，别人看不到你是用什么注册的。';

  @override
  String get accountNewUnexpected =>
      '本来想登录原来的账号？那就是上次用的是另一个邮箱、手机号、Google 或 Apple 账号，或者另一台服务器。可以在“我的”里退出登录，再用原来的登录一次。';

  @override
  String get accountWithKey => '用密钥身份继续';

  @override
  String get accountServiceGoogle => 'Google';

  @override
  String get accountServiceApple => 'Apple';

  @override
  String accountWithService(String service) {
    return '用 $service 账号继续';
  }

  @override
  String accountServiceIntro(String service) {
    return '在 $service 那里登录，由它告诉服务器你是谁。服务器不保存你的邮箱和名字，只保存由账号编号算出来的一个值，用来在登录时认出账号。$service 会知道你登录了 U社。';
  }

  @override
  String accountServiceInBrowser(String service) {
    return '请在打开的网页上登录 $service，登录完会回到这里。网页关掉了或者打不开，可以再打开一次，也可以换一种方式。';
  }

  @override
  String get accountServiceOpenAgain => '再打开一次登录页';

  @override
  String get accountServiceAskHeading => '登录这个账号？';

  @override
  String get accountServiceAsk => '不是你刚才登录的账号，就不要继续：登进去会是别人的账号，你在里面写的，那个人都看得到。';

  @override
  String accountServiceUnknown(String service) {
    return '$service 没有说是哪个账号。登录以后要是发现不是你的，就退出登录，换一种方式再试。';
  }

  @override
  String get accountServiceNotMine => '不是我的账号';

  @override
  String accountServiceNoWay(String service) {
    return '这台手机上用不了 $service 登录，请换一种方式。';
  }

  @override
  String accountErrorServiceFailed(String service) {
    return '$service 没有让你登录，也可能是登录取消了。可以再试一次，或者返回换一种方式。';
  }

  @override
  String accountErrorServiceAnswer(String service) {
    return '服务器不认 $service 的答复。请再登录一次；还是不行的话，返回换一种方式。';
  }

  @override
  String get accountErrorServiceExpired => '隔得太久，这次登录过期了。请再来一次。';

  @override
  String accountErrorServiceInvite(String service) {
    return '这个 $service 账号在这台服务器上还没有账号。注册新账号要邀请码，请填好再继续。';
  }

  @override
  String get accountServiceOtherWay => '换一种方式';

  @override
  String get accountServerKeeps => '消息在服务器上保留多久';

  @override
  String get accountServerKeepsText =>
      '到期以后，这台服务器把自己那一份删掉，手机上的聊天记录不受影响。对方在别的服务器上的话，那台服务器按自己的期限删。';

  @override
  String get accountLinkWaits => '登录或注册以后，会接着打开你刚才点的链接。';

  @override
  String get accountReauthCode => '会发一个 6 位数字的验证码到这里，确认是你本人。';

  @override
  String accountErrorCodeInvalidLeft(int count) {
    return '验证码不对，还能再试 $count 次';
  }

  @override
  String accountReauthService(String service) {
    return '去 $service 登录一次，确认是你本人。';
  }

  @override
  String accountReauthServiceGo(String service) {
    return '用 $service 验证';
  }

  @override
  String accountReauthServiceInBrowser(String service) {
    return '请在打开的网页上登录 $service，登录完会回到这里。网页关掉了或者打不开，可以再打开一次。';
  }

  @override
  String accountReauthServiceNoWay(String service) {
    return '这台手机打不开 $service 的登录页。等它能打开网页了，再来一次。';
  }

  @override
  String accountErrorReauthFailed(String service) {
    return '$service 没有让你登录，也可能是登录取消了。请再试一次。';
  }

  @override
  String accountErrorReauthAnswer(String service) {
    return '服务器不认 $service 的答复，请再登录一次。';
  }

  @override
  String accountErrorReauthOther(String service) {
    return '刚才登录的不是这个账号用的 $service 账号，请换一个再试。';
  }

  @override
  String accountErrorReauthOtherThan(String service, String email) {
    return '刚才登录的不是这个账号用的 $service 账号，请用 $email 登录。';
  }
}
