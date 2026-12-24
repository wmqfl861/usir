// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'me_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class MeLocalizationsZh extends MeLocalizations {
  MeLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get meTab => '我的';

  @override
  String get meTitle => '我的';

  @override
  String get meNoName => '没有名字';

  @override
  String meOnServer(String server) {
    return '账号在 $server';
  }

  @override
  String get meCode => '我的二维码';

  @override
  String get meSettings => '设置';

  @override
  String get mePrivacy => '私聊和隐私';

  @override
  String get meNotifications => '通知';

  @override
  String get meLanguage => '语言';

  @override
  String get meServer => '服务器信息';

  @override
  String meUnreadAnnouncements(int count) {
    return '$count 条没看过';
  }

  @override
  String get meAbout => '关于 U社';

  @override
  String get meProfile => '个人资料';

  @override
  String get meName => '名字';

  @override
  String get meNameWho => '知道你账号的人都看得到名字和头像。在每个社群里可以另外用别的名字。';

  @override
  String get meNameKeyIdentity =>
      '密钥身份一开始没有名字和头像。填了名字、放了头像，知道你账号的人就都看得到。在每个社群里可以另外用别的名字。';

  @override
  String get meNameHeading => '你的名字';

  @override
  String get meNameHelper => '最多 64 个字，也可以不填。';

  @override
  String get meNameTooLong => '太长了，最多 64 个字。';

  @override
  String get meSave => '保存';

  @override
  String get meAccountId => '账号 ID';

  @override
  String get meAccountIdText => '注册时自动生成，不能改。让别人找到你，用二维码或者链接更方便。';

  @override
  String get meCodeHint => '让对方用 U社 扫一扫，就能向你发起私聊。面对面扫，还能核对是不是你本人。';

  @override
  String get meCodeCopy => '复制链接';

  @override
  String get meCodeLink => '不在一起时，把链接发给对方。拿到链接的人只能向你发请求，你接受了才能聊。';

  @override
  String get meCodeNotReady => '还在为这个账号准备加密，连上服务器就好。好了这里就有二维码和链接。';

  @override
  String get meCodeNotHeld => '这台手机上还没有这个账号的加密密钥，所以现在没有二维码。';

  @override
  String get meCodeLeaked => '你的密钥可能被别人拿到了。换一把新的，才能再给人看二维码。';

  @override
  String get meCodeReplaced => '这个账号的加密密钥在别的地方被换过。弄清楚是怎么回事之前，不要让人扫你的二维码。';

  @override
  String get meCodeUnderWay => '正在更换密钥，换好了这里就有新的二维码。';

  @override
  String get meCodeUnreadable => '这台手机现在读不出这个账号的密钥，所以没有二维码。';

  @override
  String get meCodeRenewing => '正在更新二维码，一会儿就好。';

  @override
  String get meDeliveryAll => '对所有私聊有效。哪一段私聊想不一样，在它的私聊信息里单独改。';

  @override
  String get meReach => '谁可以找你';

  @override
  String get meNudges => '允许别人叫我上线';

  @override
  String get meNudgesText =>
      '别人找你而你不在线时，可以发来一条提醒，请你打开 App。提醒里没有消息内容，要经过服务器和手机系统的推送。';

  @override
  String get meFromCommunities => '同社群的人可以找我私聊';

  @override
  String get meFromCommunitiesText =>
      '关掉以后，从社群成员列表发来的私聊请求会自动拒绝，不打扰你。扫了你的二维码或者有你链接的人，照常可以发来请求。';

  @override
  String get meNotificationContent => '通知里显示什么';

  @override
  String get meNotificationName => '只显示私聊或频道的名字';

  @override
  String get meNotificationText => '谁发的，还有消息的开头';

  @override
  String get meNotificationNote =>
      '锁屏上也是这样显示。不管选哪一种，推送里都没有消息内容：手机收到信号以后，自己取来消息再显示。';

  @override
  String get meLanguagePhone => '跟随手机';

  @override
  String get meLanguageChinese => '简体中文';

  @override
  String get meLanguageEnglish => 'English';

  @override
  String get meServerName => '服务器名称';

  @override
  String get meServerLimits => '额度';

  @override
  String get meServerOwned => '你能建的社群';

  @override
  String get meServerJoined => '你能加入的社群';

  @override
  String get meServerMembers => '每个社群的成员';

  @override
  String get meServerChannels => '每个社群的频道';

  @override
  String get meServerRelayFile => '经中继发的文件';

  @override
  String meServerCount(int count) {
    return '最多 $count 个';
  }

  @override
  String meServerPeople(int count) {
    return '最多 $count 人';
  }

  @override
  String meServerSize(String size) {
    return '最大 $size';
  }

  @override
  String get meServerNewKey => '新的密钥身份头几天的额度会少一些。';

  @override
  String get meServerUnknown => '还没有连上服务器。连上以后，这里显示消息保留多久和各种额度。';

  @override
  String meCoreVersion(String version) {
    return '核心库 $version';
  }

  @override
  String get meOpenSource => 'U社 是开源的，源代码按 AGPL-3.0 许可公开。';

  @override
  String get meLicences => '用到的开源软件';

  @override
  String meNewAnnouncementsIntro(String server) {
    return '$server 的运营者发来的。以后想再看，在“我的”里的“服务器公告”。';
  }

  @override
  String get meNewAnnouncementsSeen => '知道了';

  @override
  String get meStorage => '存储空间';

  @override
  String get meStorageHere => '这台手机上';

  @override
  String get meStorageMessages => '聊天记录';

  @override
  String get meStorageMessagesText => '文字、语音这些。一直留着，不在这里清理。';

  @override
  String get meStorageFiles => '图片、视频和文件';

  @override
  String get meStorageCache => '缓存';

  @override
  String get meStorageCacheText => '头像、社群的图片这些，要用时会再取。';

  @override
  String get meStorageClearCache => '清掉';

  @override
  String get meStorageCacheCleared => '缓存清掉了';

  @override
  String get meStorageByChat => '按聊天清理';

  @override
  String get meStorageAll => '所有聊天';

  @override
  String get meStorageNone => '哪个聊天里都没有图片、视频和文件。';

  @override
  String get meClearHeading => '清理图片和文件';

  @override
  String meClearIntro(String name) {
    return '“$name”里的图片和文件会从这台手机上删掉。消息都还在，只是写着文件已经清理。';
  }

  @override
  String get meClearIntroAll => '所有聊天里的图片和文件会从这台手机上删掉。消息都还在，只是写着文件已经清理。';

  @override
  String get meClearPictures => '图片和视频';

  @override
  String get meClearFiles => '其他文件';

  @override
  String meClearGo(String size) {
    return '清理 $size';
  }

  @override
  String meClearSure(String size) {
    return '清理 $size？';
  }

  @override
  String get meClearSureText =>
      '服务器上还留着的，以后点开可以再取。两台手机直接传的，和服务器已经删掉的，清理以后就没有了。要留的，先存到别的地方。';

  @override
  String get meClearConfirm => '清理';

  @override
  String get meClearing => '正在清理';

  @override
  String meClearingFiles(int done, int total) {
    return '$done / $total 个文件';
  }

  @override
  String get meClearStop => '停下';

  @override
  String get meCleared => '清理好了';

  @override
  String get mePicture => '头像';

  @override
  String get meNoPicture => '没有';

  @override
  String get mePictureNew => '换一张';

  @override
  String get mePictureRemove => '去掉头像';

  @override
  String get mePictureQuota => '账号在服务器上的文件空间用完了，头像传不上去。';

  @override
  String get mePictureUnsupported => '这张图片用不了，换一张试试。';
}
