// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'recovery_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class RecoveryLocalizationsZh extends RecoveryLocalizations {
  RecoveryLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get recoveryHeading => '留一把恢复密钥';

  @override
  String get recoveryIntro =>
      '你的消息是加密的，只有这台手机打得开。换了手机，或者手机丢了，用恢复密钥就能在新手机上接着用，找回服务器上还留着的消息，也不用逐个重新确认联系人。';

  @override
  String get recoveryWarningTitle => '丢了就没有别的办法';

  @override
  String get recoveryWarning =>
      '手机丢了，又没有恢复密钥，也没有备份文件，聊天记录就找不回来了。服务器打不开它们，做这个 App 的人也没有办法替你恢复。';

  @override
  String get recoveryMakeKey => '生成恢复密钥';

  @override
  String get recoveryOwnPassword => '改用自己想的密码';

  @override
  String get recoveryLater => '以后再说';

  @override
  String get recoveryLaterTitle => '先不留恢复密钥？';

  @override
  String get recoveryLaterText => '以后可以在“我的”里补上。在那之前手机要是丢了，聊天记录就找不回来了。';

  @override
  String get recoveryKeyHeading => '你的恢复密钥';

  @override
  String get recoveryKeyIntro =>
      '抄下来，或者存进密码管理器，放在没有这台手机也拿得到的地方。不要给别人：有了它又能登录你的账号的人，看得到你的消息。';

  @override
  String get recoveryKeyOnce => '离开这一页就看不到了。以后找不到了，只要这台手机还在，就能在“我的”里换一把新的。';

  @override
  String get recoveryPasswordHeading => '设一个恢复密码';

  @override
  String get recoveryPasswordIntro =>
      '换手机时要输入它，所以要记得住。忘了的话，谁也帮不了你找回。几个不相干的词连起来就很好。';

  @override
  String get recoveryNotReady => '还在为这个账号准备加密，连上服务器就好。好了才能完成这一步。';

  @override
  String get recoveryKeySet => '恢复密钥设好了';

  @override
  String get recoveryPasswordSet => '恢复密码设好了';

  @override
  String get recoveryHaveKey => '恢复密钥已经设好';

  @override
  String get recoveryHavePassword => '恢复密码已经设好';

  @override
  String get recoveryHaveIntro =>
      '换了手机，或者手机丢了，在新手机上输入它，就能接着用这个账号，找回服务器上还留着的消息。';

  @override
  String get recoveryReplace =>
      '找不到了，或者可能被别人看到过，就换一个新的。不用输入原来的；换好以后，原来的什么也打不开了。';

  @override
  String get recoveryAnotherKey => '换一把恢复密钥';

  @override
  String get recoveryAnotherPassword => '换一个恢复密码';

  @override
  String get recoveryToKey => '改用恢复密钥';

  @override
  String get recoveryReset => '重新设置加密';

  @override
  String get recoveryResetText =>
      '账号的加密密钥全部换成新的。只有两种情况要这样做：原来的带不过来了，或者可能在别人手里。做了就不能撤回。';

  @override
  String get recoveryResetAfter => '设置好以后';

  @override
  String get recoveryResetMessages => '服务器上的旧消息打不开了';

  @override
  String get recoveryResetMessagesMay => '服务器上的旧消息可能打不开';

  @override
  String get recoveryResetMessagesStay => '以前的消息照常能看';

  @override
  String get recoveryResetMessagesText => '已经在这台手机上的照常能看。';

  @override
  String get recoveryResetContacts => '联系人要重新确认是你';

  @override
  String get recoveryResetContactsText => 'App 会提醒他们。当面核对过的，要再见面核对一次。';

  @override
  String get recoveryResetSecret => '原来的恢复密钥作废';

  @override
  String get recoveryResetSecretText => '恢复密码也一样。下一步先设一个新的，再开始。';

  @override
  String get recoveryResetKeyTitle => '密钥可能在别人手里？';

  @override
  String get recoveryResetKeyText => '那就更换密钥，这里挡不住他：新的加密，他用你的密钥照样打得开。';

  @override
  String get recoveryResetGo => '重新设置';

  @override
  String get recoveryResetSure => '真的要重新设置吗？';

  @override
  String get recoveryResetSureText => '联系人要重新确认是你，不能撤回。';

  @override
  String get recoveryResetVerify => '验证通过，加密密钥就马上换成新的，不能撤回。';

  @override
  String get recoveryResetDone => '加密重新设置好了';

  @override
  String get recoveryResetDoneText => '新的恢复密钥或者恢复密码收好，以后靠它找回消息。原来的可以扔了。';

  @override
  String get recoveryResetDoneKeyText => '12 个词和密钥文件还是原来的，照常用。';

  @override
  String get recoveryResetTell => '告诉重要的联系人';

  @override
  String get recoveryResetTellText =>
      '他们会看到你的身份变了，分不清是你换的还是别人冒充。当面说一声，顺便互相扫一扫二维码。';

  @override
  String get recoveryResetRowText => '加密密钥可能在别人手里，就换成新的';

  @override
  String get recoveryResetReplaced =>
      '这个账号换过密钥，加密不能单独重新设置。再更换一次密钥，加密密钥就跟着换成新的。';
}
