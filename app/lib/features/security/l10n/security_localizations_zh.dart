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
}
