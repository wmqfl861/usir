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
  String get accountTerms => '继续即表示你已满 16 岁，同意使用规则，看过隐私说明。';

  @override
  String get accountRules => '使用规则';

  @override
  String get accountPrivacy => '隐私说明';

  @override
  String get accountHelp => '帮助和联系';

  @override
  String get accountTakeoverEnded => '上次的登录没有做完，已经取消。账号还在原来的手机上，那边一切照旧。';

  @override
  String get accountDeletedHere => '账号已经注销，这台手机上的聊天记录也删掉了。';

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
  String accountMethodInList(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'email': '邮箱',
      'phone': '手机号',
      'google': 'Google 账号',
      'apple': 'Apple 账号',
      'other': '密钥身份',
    });
    return '$_temp0';
  }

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
  String accountContactTitle(String server) {
    return '怎样找到 $server 的运营者';
  }

  @override
  String get accountContactPage => '网页';

  @override
  String get accountContactText => '是运营者自己留的，App 没有核实过。';

  @override
  String get accountContactAsking => '正在问服务器怎样找到运营者';

  @override
  String get accountContactNone => '运营者没有留下联系方式。可以问介绍你来这台服务器的人。';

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
  String get accountErrorDeleted => '这个账号已经注销，或者被服务器的运营者停用了，不能再登录。';

  @override
  String get accountErrorOtherAccount => '这次登录的是另一个账号，手机上的内容没有变。请用原来的账号登录。';

  @override
  String get accountArchiveHeading => '打不开手机上的聊天记录';

  @override
  String get accountArchiveKeyMissing =>
      '打开它的密钥不在了，常见的原因是记录从另一台手机复制过来。这份记录谁也打不开了。原来那台手机还在的话，那上面的记录是好的。';

  @override
  String get accountArchiveDamaged => '文件损坏了，读不出来。';

  @override
  String get accountArchiveRepairable => '存聊天记录的文件坏了一部分。先试试修复：还读得出的都能留下来。';

  @override
  String get accountArchiveRepairFirst =>
      '修不好的话，就用它登录：账号还是原来的，只是手机上这份打不开的记录会删掉，再从备份文件或者服务器找回能找回的。';

  @override
  String get accountRepair => '修复聊天记录';

  @override
  String get accountRepairIntro =>
      '手机上存聊天记录的文件坏了一部分，那里面的消息读不出来了。修复会把还读得出的抄进一份新的，以后就用新的。';

  @override
  String get accountRepairLost => '读不出来的找不回来';

  @override
  String get accountRepairLostText => '坏掉的那些消息，修复以后也不会回来。';

  @override
  String get accountRepairRests => 'App 要停几秒钟';

  @override
  String accountRepairRestsText(String login) {
    String _temp0 = intl.Intl.selectLogic(login, {
      'here': '这段时间不收发消息，还没发出去的，修好以后接着发。记录很多的话，要久一点。',
      'other': '记录很多的话，要久一点。',
    });
    return '$_temp0';
  }

  @override
  String get accountRepairLogIn => '可能要重新登录一次';

  @override
  String accountRepairLogInText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '密钥还在这台手机上，点一下就行。',
      'other': '登录以后，这台手机接着用原来的密钥。中间在别的手机上登录过的，要用恢复密钥、恢复密码或者备份文件取回密钥。',
    });
    return '$_temp0';
  }

  @override
  String get accountRepairNoRecovery => '先留一把恢复密钥';

  @override
  String get accountRepairNoRecoveryText =>
      '这个账号还没有恢复密钥。这台手机上的密钥要是也坏了，没有它就只能重新设置加密，和你私聊的人都会看到提醒。';

  @override
  String get accountRepairGo => '开始修复';

  @override
  String get accountRepairing => '正在抄还读得出的记录';

  @override
  String get accountRepaired => '修好了';

  @override
  String get accountRepairedAll => '聊天记录一条也没有少。';

  @override
  String accountRepairedLost(int count) {
    return '有 $count 条消息没能找回，其余的都在。';
  }

  @override
  String get accountRepairedSettings => '看一眼设置';

  @override
  String get accountRepairedSettingsText => '有些设置可能回到了最初的样子，比如通知和隐私。';

  @override
  String get accountRepairedLogIn => '登录以后，留下来的聊天记录接着用。';

  @override
  String get accountRepairSuspended =>
      'App 到了后台，系统让修复停下了，什么也没有变。请再试一次，做完以前不要离开 App。';

  @override
  String get accountRepairNoSpace =>
      '手机的存储空间不够了，什么也没有变。修复要先抄出一份新的，和现在的记录差不多大。请腾出一些地方再试。';

  @override
  String get accountRepairNothing => '这份记录一点也读不出来，修不好了。返回以后，可以从头再来。';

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
      '密钥身份的账号要用 12 个词或者密钥文件才能再登录。两样都没有的话，这个账号就找不回来了。';

  @override
  String get accountNewHeading => '账号建好了';

  @override
  String get accountNewIntro => '账号里不含你的邮箱或手机号，别人看不到你是用什么注册的。';

  @override
  String get accountNewUnexpected =>
      '本来想登录原来的账号？那就是上次用的是另一个邮箱、手机号、Google 或 Apple 账号，或者另一台服务器。可以在“我的”里退出登录，再用原来的那一个登录。';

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
    return '这个 $service 账号还没有在这台服务器上注册过。注册新账号要邀请码，请填好再继续。';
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
    return '这台手机打不开 $service 的登录页。先装一个能打开网页的 App，再试一次。';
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

  @override
  String get accountNoticeLoggedOut => '你退出了登录，现在只能看';

  @override
  String get accountNoticeLogInAgain => '要重新登录，才能收发消息';

  @override
  String get accountNoticeDeviceGone => '账号不在这台手机上登录了，现在只能看';

  @override
  String get accountNoticeStopped => '账号多半被运营者停用了，现在只能看';

  @override
  String get accountNoticeGone => '服务器上没有这个账号了，留下的记录只能看';

  @override
  String get accountNoticeDeleted => '账号已经注销，留下的记录只能看';

  @override
  String get accountNoticeSuspended => '账号被暂停了，只能收，不能发';

  @override
  String get accountNoticeTakeoverEnded => '上次登录没有做完，现在只能看';

  @override
  String get accountNoNetwork => '没有网络，连上以后自动收发消息';

  @override
  String get accountServerSilent => '连不上你的服务器，正在重试';

  @override
  String get accountWrongDate => '连不上你的服务器，请看看手机的日期对不对';

  @override
  String get accountStorageFull => '手机的存储空间不够了，收不到新消息';

  @override
  String get accountConnecting => '正在连接服务器';

  @override
  String get accountLogInAgain => '重新登录';

  @override
  String get accountLoggedOutHeading => '你退出了登录';

  @override
  String get accountLoggedOutText => '聊天记录还在这台手机上，只能看。重新登录以后，就能接着收发消息。';

  @override
  String get accountLogInAgainHeading => '要重新登录一次';

  @override
  String get accountLogInAgainText =>
      '服务器的运营者让每台手机都重新登录，或者这台手机上的登录信息坏了、修复聊天记录时没能留住。聊天记录还在，登录以后接着用。不要删掉 App：删了，记录就没有了。';

  @override
  String get accountDeviceGoneHeading => '账号不在这台手机上了';

  @override
  String get accountDeviceGoneText =>
      '多半是你在另一台手机上登录了：一个账号同一时间只在一台手机上用。也可能是有人移除了这台手机、更换了密钥、注销了账号，或者服务器的运营者停用了它。这台手机上的聊天记录还在，只能看。';

  @override
  String get accountDeviceGoneNotYou => '都不是你做的？';

  @override
  String accountDeviceGoneNotYouText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '对方手里有你的 12 个词或者密钥文件，登录以后要更换密钥。',
      'other': '登录以后，换掉邮箱、Google 或者 Apple 账号的密码。用验证码登录的，还要设一个登录保护口令。',
    });
    return '那多半是有人进了你的账号。马上在这里重新登录，让那台手机退出。$_temp0';
  }

  @override
  String get accountStoppedHeading => '账号多半被停用了';

  @override
  String get accountStoppedText =>
      '服务器的运营者暂停过这个账号。现在申诉的时间过了，服务器也不认得这台手机了：多半是运营者停用了它，那就恢复不了了；也可能是账号在另一台手机上登录了。重新登录一次就知道。这台手机上的聊天记录还能看，也能导出。';

  @override
  String get accountStoppedStillIn => '要是还登录得了';

  @override
  String accountStoppedStillInText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '对方手里有你的 12 个词或者密钥文件，登录以后马上更换密钥。',
      'other': '登录以后，马上换掉邮箱、Google 或者 Apple 账号的密码。用验证码登录的，还要设一个登录保护口令。',
    });
    return '那账号没有被停用，是在另一台手机上登录过。如果那不是你，就是有人进了你的账号。$_temp0';
  }

  @override
  String get accountGoneHeading => '服务器上没有这个账号了';

  @override
  String get accountGoneText =>
      '它已经注销，或者被服务器的运营者停用了，不能再登录，也不能再注册。留在这台手机上的聊天记录只能看。不想留了，或者要用别的账号，先把它从这台手机上删掉。';

  @override
  String get accountDeletedHeading => '账号已经注销';

  @override
  String get accountDeletedText =>
      '这个账号不能再登录，也不能再注册。留在这台手机上的聊天记录只能看。不想留了，或者要用别的账号，先把它从这台手机上删掉。';

  @override
  String get accountSuspendedHeading => '账号被暂停了';

  @override
  String get accountSuspendedText =>
      '服务器的运营者暂停了这个账号。它还能收到消息，但是不能发消息，也不能加入社群。重新登录没有用。';

  @override
  String get accountSuspendedSince => '暂停的时间';

  @override
  String get accountSuspendedReason => '理由';

  @override
  String get accountSuspendedNoReason => '运营者没有写明，可以去问。';

  @override
  String get accountAppeal => '可以申诉';

  @override
  String accountAppealOfficial(String until) {
    return '$until 以前都可以申诉，账号在这之前不会被停用。申诉用邮件，地址和可能的理由都在官网上。';
  }

  @override
  String accountAppealOwn(String until) {
    return '这台服务器不是我们运营的，请直接找它的运营者。$until 以前都可以申诉。';
  }

  @override
  String get accountAppealKeep => '这段时间里不要自己注销账号：注销以后，申诉成功也恢复不了。';

  @override
  String get accountAppealOver => '申诉的时间过了';

  @override
  String accountAppealOverText(String until) {
    return '期限是 $until。现在运营者可以停用这个账号，停用了就恢复不了。聊天记录在这台手机上，停用以后照样能看、能导出。';
  }

  @override
  String get accountAppealHow => '看理由和申诉的办法';

  @override
  String get accountSuspensionOver => '暂停解除了，账号照常可以用';

  @override
  String get accountSuspendedNotNow =>
      '这一步要改你在服务器上的公开资料，联系人才认得新的密钥。账号暂停的时候，服务器不让改。等暂停解除以后再来。';

  @override
  String get accountSuspendedWhy => '看账号为什么被暂停';

  @override
  String get accountTakeoverEndedHeading => '上次登录没有做完';

  @override
  String get accountTakeoverEndedText =>
      '账号还在另一台手机上，那边一切照旧。App 关得太久，或者那台手机停掉了这次登录，就会这样。这台手机上的聊天记录还在，只能看。';

  @override
  String get accountLogInAgainMethod => '登录方式';

  @override
  String get accountLogInAgainCode => '点“重新登录”，验证码就发到这里。';

  @override
  String get accountLogInAgainStoredKey => '密钥还在这台手机上，不用输入 12 个词。';

  @override
  String get accountLogInAgainBackup => '要用 12 个词、密钥文件，或者这个账号的备份文件。';

  @override
  String get accountLoginForgotten =>
      '手机不记得你是怎样登录这个账号的了。想接着用它，请先导出聊天记录，把账号从这台手机上删掉，登录以后再导入。';

  @override
  String get accountLogInWithBackup => '用 12 个词或者密钥文件登录';

  @override
  String get accountErrorGone => '服务器上已经没有原来的账号了，不能再登录。手机上的聊天记录没有动，还能看。';

  @override
  String accountErrorNotSameAccount(String service) {
    return '刚才登录的不是原来那个 $service 账号，或者原来的账号已经注销了。手机上的内容没有变。';
  }

  @override
  String accountErrorWayClosed(String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'email': '用邮箱',
      'phone': '用手机号',
      'google': '用 Google 账号',
      'apple': '用 Apple 账号',
      'other': '这样',
    });
    return '这台服务器不再接受$_temp0登录，这个账号又没有别的登录方式。请联系服务器的运营者。';
  }

  @override
  String get accountNoticeDamaged => '聊天记录坏了一部分，可以修复';

  @override
  String get accountNoticeRepaired => '聊天记录修好了，有的没能找回';

  @override
  String get accountNoticeKeyReplacement => '正在换密钥，加密的消息换完再发';

  @override
  String get accountNoticeNotHeld => '这台手机还读不了加密的消息';

  @override
  String get accountNoticeNoNotifications => 'App 没有打开时，收不到新消息的提醒';
}
