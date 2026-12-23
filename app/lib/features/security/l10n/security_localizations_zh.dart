// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'security_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class SecurityLocalizationsZh extends SecurityLocalizations {
  SecurityLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get securityLockedTitle => 'U社 已锁定';

  @override
  String get securityLockedText => '用这部手机的指纹、面容或者锁屏密码打开。';

  @override
  String get securityUnlock => '解锁';

  @override
  String get securityUnlockReason => '解锁 U社';

  @override
  String get securityLockUseless => '这部手机没有设锁屏密码，App 锁现在不起作用。';

  @override
  String get securityAppLock => 'App 锁';

  @override
  String get securityAppLockText => '每次打开 App，先用指纹、面容或者锁屏密码解锁。';

  @override
  String get securityAppLockOn => '打开 App 锁';

  @override
  String get securityAppLockOff => '关掉 App 锁';

  @override
  String get securityNoScreenLockTitle => '先给手机设一个锁屏密码';

  @override
  String get securityNoScreenLockText =>
      'App 锁用的就是手机自己的锁屏密码、指纹或者面容，这部手机还没有设。请在手机的设置里设好，再来打开 App 锁。';

  @override
  String get securityAccount => '账号与备份';

  @override
  String get securityLogin => '登录';

  @override
  String get securityLoginKey => '用 12 个词或者密钥文件登录';

  @override
  String get securityIsSet => '已设';

  @override
  String get securityNotSet => '没有设';

  @override
  String get securityGuard => '登录保护口令';

  @override
  String get securityGuardIntro =>
      '手机号可能被收回给别人，邮箱也可能被盗。设了口令，在新手机上登录除了验证码还要输入它，拿到号码或者邮箱的人就进不来。';

  @override
  String get securityGuardSetAt => '上次设置';

  @override
  String get securityGuardForgotten => '忘了口令，也在这里更改或者关掉：收一次验证码就行，不用输入原来的。';

  @override
  String get securityGuardSet => '设一个口令';

  @override
  String get securityGuardChange => '更改口令';

  @override
  String get securityGuardRemove => '关掉口令';

  @override
  String get securityGuardWrongTitle => '有人输错过登录保护口令';

  @override
  String securityGuardWrong(int count, String time, String method) {
    String _temp0 = intl.Intl.selectLogic(method, {
      'email': '请马上换掉邮箱的密码',
      'other': '请马上问运营商，号码有没有被补卡或者转走',
    });
    return '一共 $count 次，最近一次在 $time。先输对验证码才会问口令。不是你自己输错的话，就是有人看得到发给你的验证码，$_temp0。';
  }

  @override
  String get securityGuardNewHeading => '设一个登录保护口令';

  @override
  String get securityGuardChangeHeading => '更改登录保护口令';

  @override
  String get securityGuardRemoveHeading => '关掉登录保护口令';

  @override
  String get securityGuardNewIntro =>
      '至少 8 个字符，几个不相干的词连起来就很好。不要用邮箱的密码、你的号码或者生日。请记牢它：手机丢了，又忘了口令，就只能找服务器的运营者帮忙。';

  @override
  String get securityGuardNew => '口令';

  @override
  String get securityGuardNewHint => '至少 8 个字符';

  @override
  String get securityGuardWeak => '太好猜了，请换一个。不要用常见的口令，也不要用你的邮箱或者号码。';

  @override
  String get securityGuardOthers => '设好以后，登录着这个账号的其他设备都会退出，正在登录的那台也一样。';

  @override
  String get securityGuardChangeText => '确认以后，新的口令才算数，登录着这个账号的其他设备都会退出。';

  @override
  String get securityGuardRemoveText => '关掉以后，在新手机上登录只要验证码。';

  @override
  String get securityGuardIsSet => '登录保护口令设好了';

  @override
  String get securityGuardIsOff => '登录保护口令关掉了';

  @override
  String get securityLostPhone => '丢了手机怎么办';

  @override
  String get securityLostPhoneText => '在新手机上登录以后输入它，就能接着用这个账号，找回服务器上还留着的消息。';

  @override
  String get securityRecoveryKey => '恢复密钥';

  @override
  String get securityRecoveryPassword => '恢复密码';

  @override
  String get securityRecoveryMissing => '没有恢复密钥';

  @override
  String get securityRecoveryMissingText => '这部手机要是丢了，聊天记录就找不回来了，谁也没有办法替你恢复。';

  @override
  String get securityRecoverySetUp => '去设置';

  @override
  String get securityRecoveryNotHeld =>
      '这部手机上还没有这个账号的加密密钥。用旧手机、备份文件或者恢复密钥把它带过来以后，才能在这里换恢复密钥。';

  @override
  String get securityIdentityBackup => '身份备份';

  @override
  String get securityIdentityBackupText =>
      '手机丢了，就靠它登录，找回服务器上还留着的消息。隔一段时间核对一次，看看备份还在不在、对不对。';

  @override
  String get securityDevices => '登录设备';

  @override
  String get securityThisPhone => '这台手机';

  @override
  String get securityOtherDevices => '其他设备';

  @override
  String get securityDevicesNone => '没有别的设备登录着这个账号。';

  @override
  String get securityDevicesNote => '名字是那台设备登录的时候自己报的，不一定是真的。点一台设备，可以移除它。';

  @override
  String get securityDeviceNoName => '没有名字的设备';

  @override
  String get securityDeviceTakingOver => '正在登录这个账号';

  @override
  String securityDeviceSeen(String time) {
    return '最近在线：$time';
  }

  @override
  String get securityDeviceSeenTitle => '最近在线';

  @override
  String get securityDeviceNeverSeen => '没有记录';

  @override
  String get securityDeviceVerification => '验证';

  @override
  String get securityDeviceVerified => '验证过';

  @override
  String get securityDeviceUnverified => '没有验证过';

  @override
  String securityDeviceWarning(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '不是的话，有人拿到了你的 12 个词或者密钥文件：先移除它，再更换密钥。',
      'other': '不是的话，有人登进了你的账号：先移除它，再换掉邮箱、Google 或者 Apple 账号的密码。用验证码登录的，还要设一个登录保护口令。',
    });
    return '它读不了加密的消息。是你自己正在登录的新手机，就去那台手机上继续。$_temp0';
  }

  @override
  String get securityDeviceRemove => '移除这台设备';

  @override
  String securityDeviceRemoveText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '它会马上退出这个账号。它上面的聊天记录和密钥还留在它那里：拿着它的人看得到记录，也能用密钥再登录。手机丢了或者被人拿走了，移除之后还要更换密钥。',
      'other': '它会马上退出这个账号。它上面已经有的聊天记录还留在它那里，拿着它的人照样看得到。',
    });
    return '$_temp0';
  }

  @override
  String get securityDeviceRemoveGo => '移除';

  @override
  String get securityDeviceRemoved => '设备已经移除';

  @override
  String get securityDeviceGone => '这台设备已经不在这个账号里了。';

  @override
  String get securityLogOut => '退出登录';

  @override
  String get securityLogOutText => '退出以后，这台手机收不到新消息，也发不了消息。账号还在，可以重新登录。';

  @override
  String get securityMessagesHere => '这台手机上的聊天记录';

  @override
  String get securityMessagesKeep => '留着';

  @override
  String get securityMessagesKeepLogOut => '退出以后只能看，重新登录了接着用。';

  @override
  String get securityMessagesKeepDelete => '注销以后只能看。';

  @override
  String get securityMessagesDelete => '全部删掉';

  @override
  String get securityMessagesDeleteText =>
      '聊天记录、密钥和设置都从这台手机上删掉。两台手机直接传的私聊别处没有，删掉就找不回来了。';

  @override
  String get securityLogOutKeyLeaves => '退出以后，密钥不留在这台手机上';

  @override
  String get securityLogOutKeyLeavesText =>
      '再登录要用 12 个词或者密钥文件。两样都没有，这个账号就永远找不回来了。先核对一遍你手里的备份。';

  @override
  String get securityLogOutCheck => '去核对';

  @override
  String get securityLogOutNoRecovery =>
      '重新登录以后，服务器上加密的聊天记录谁也读不了，包括你自己。先设一个恢复密钥，再退出。';

  @override
  String get securityLogOutSure => '手里有备份吗？';

  @override
  String get securityLogOutSureText => '没有 12 个词，也没有密钥文件的话，退出以后这个账号就找不回来了。';

  @override
  String get securityLogOutSureGo => '有，退出登录';

  @override
  String get securityLogOutDelete => '退出，并删掉聊天记录？';

  @override
  String get securityLogOutDeleteText => '这个账号的聊天记录、密钥和设置都会从这台手机上删掉，找不回来。';

  @override
  String get securityLogOutDeleteGo => '退出并删掉';

  @override
  String get securityLoggedOut => '已经退出登录';

  @override
  String get securityRemoveAccount => '删掉这台手机上的账号';

  @override
  String get securityRemoveAccountText =>
      '这个账号的聊天记录和设置都会从这台手机上删掉，找不回来。之后可以登录别的账号。';

  @override
  String get securityDelete => '注销账号';

  @override
  String get securityDeleteText => '注销以后，这个账号永远恢复不了。';

  @override
  String securityDeleteOwns(int count) {
    return '名下还有 $count 个社群';
  }

  @override
  String get securityDeleteOwnsText => '先转让给别人，或者解散，才能注销。';

  @override
  String get securityDeleteOwnsError => '这个账号名下还有社群，先转让或者解散，才能注销。';

  @override
  String get securityDeleteAfter => '注销之后';

  @override
  String get securityDeleteLeaves => '退出所有的设备、聊天和社群';

  @override
  String get securityDeleteLeavesText => '昵称和头像也会清空。';

  @override
  String get securityDeleteStays => '发过的消息还在';

  @override
  String get securityDeleteStaysText =>
      '当时在聊天里的人仍然看得到，以后加入的人看不到。其他服务器上已有的副本删不掉。';

  @override
  String get securityDeleteId => '账号 ID 不能再用';

  @override
  String securityDeleteIdText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'key': '谁也不能再注册它，包括你自己：你的密钥在这台服务器上不能再注册账号。',
      'other': '谁也不能再注册它。注册时用的邮箱、手机号或者 Google、Apple 账号可以再注册，得到的是一个新账号。',
    });
    return '$_temp0';
  }

  @override
  String get securityDeleteVerify => '验证通过，账号就马上注销，没有办法恢复。';

  @override
  String get securityDeleteGuard => '验证码对了。这个账号设了登录保护口令，注销也要用它。';

  @override
  String get securityDeleteGuardForgot =>
      '回到“我的”，打开“账号与备份”，收一次验证码就能更改或者关掉口令。然后再来注销。';

  @override
  String get securityDeleteSure => '真的要注销吗？';

  @override
  String get securityDeleteSureText => '点“注销账号”，账号就马上注销，没有办法恢复。';

  @override
  String get securityDeleted => '账号已经注销';

  @override
  String get securityDeletedKept => '这台手机上的聊天记录还在，只能看。不想留了，可以在“我的”里删掉。';

  @override
  String get securityDeletedAll => '这台手机上的聊天记录也删掉了。';

  @override
  String get securityDeletedApple => '还有一步要你自己做';

  @override
  String get securityDeletedAppleText =>
      'Apple 那边仍然记着你在 U社 用过“通过 Apple 登录”，服务器去不掉。在 iPhone 上打开“设置”，点你的名字，点“通过 Apple 登录”，选 U社，再点“删除”。';

  @override
  String get securityDeletedAppleHelp => 'Apple 的说明';

  @override
  String get securityDeletedAppleUrl =>
      'https://support.apple.com/zh-cn/102571';

  @override
  String get securityDone => '知道了';

  @override
  String get securityNewPhoneStrip => '另一台手机正在登录你的账号';

  @override
  String get securityNewPhone => '另一台手机正在登录';

  @override
  String get securityNewPhoneText => '登录做完以后，账号换到那台手机上用，这台手机会退出登录。';

  @override
  String get securityNewPhoneNameNote => '名字是它自己报的，不能当真。';

  @override
  String get securityNewPhoneYou => '是你自己？';

  @override
  String get securityNewPhoneYouText => '去那台手机上接着做就行，这里什么都不用点。';

  @override
  String get securityNewPhoneNotYou => '不是你？';

  @override
  String securityNewPhoneNotYouText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'email': '那就有人看得到你邮箱里的验证码。马上设一个登录保护口令：那台手机会退出，以后登录也要用它。然后换掉邮箱的密码。',
      'emailGuard': '那就有人看得到你邮箱里的验证码，还知道登录保护口令。马上换一个口令，那台手机就会退出。然后换掉邮箱的密码。',
      'phone': '那就有人收得到你的短信。马上设一个登录保护口令：那台手机会退出，以后登录也要用它。然后问问运营商，号码是不是被人补办了。',
      'phoneGuard':
          '那就有人收得到你的短信，还知道登录保护口令。马上换一个口令，那台手机就会退出。然后问问运营商，号码是不是被人补办了。',
      'google': '那就有人进了你的 Google 账号。马上移除那台手机，然后换掉 Google 账号的密码。',
      'apple': '那就有人进了你的 Apple 账号。马上移除那台手机，然后换掉 Apple 账号的密码。',
      'key': '那就有人拿到了你的 12 个词或者密钥文件。马上移除那台手机，然后更换密钥。',
      'other': '马上移除那台手机。',
    });
    return '$_temp0';
  }

  @override
  String get securityNewPhoneSetGuard => '不是我，设登录保护口令';

  @override
  String get securityNewPhoneChangeGuard => '不是我，换登录保护口令';

  @override
  String get securityNewPhoneRemove => '不是我，移除那台手机';

  @override
  String get securityNewPhoneOnlyRemove => '只移除那台手机';

  @override
  String get securityNewPhoneOver => '那台手机不再登录了';

  @override
  String get securityNewPhoneOverText => '账号还在这台手机上，和原来一样。';

  @override
  String get securityNewPhoneAfter => '刚才不是你的话';

  @override
  String securityNewPhoneAfterText(String kind) {
    String _temp0 = intl.Intl.selectLogic(kind, {
      'email': '还没有换邮箱密码的，现在就换：有人看得到里面的验证码。',
      'phone': '问问运营商，号码是不是被人补办了：有人收得到你的短信。',
      'google': '还没有换 Google 账号密码的，现在就换：有人进得去。',
      'apple': '还没有换 Apple 账号密码的，现在就换：有人进得去。',
      'key': '更换密钥：那个人手里有你的 12 个词或者密钥文件，随时能再登录。',
      'other': '看看“登录设备”里还有没有不认识的。',
    });
    return '$_temp0';
  }
}
