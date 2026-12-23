// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'measure_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class MeasureLocalizationsZh extends MeasureLocalizations {
  MeasureLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get measureTitle => '测量';

  @override
  String get measureAbout =>
      '这个 App 只用来测量，不能聊天。结果只留在这部手机上，由你自己分享出去，里面没有消息内容、账号和 IP 地址。';

  @override
  String get measureTests => '测什么';

  @override
  String get measureConnection => '连接测试服务器';

  @override
  String get measureConnectionAbout => '在你的网络上能不能连上、要多久。约 5 分钟';

  @override
  String get measureArchive => '手机上的聊天记录';

  @override
  String get measureArchiveAbout => '存有一百万条消息时，这部手机打开和翻看有多快。约 15 分钟';

  @override
  String get measureScrolling => '滚动很长的聊天';

  @override
  String get measureScrollingAbout => '翻一万条消息时画面流不流畅。约 4 分钟，结果在测完的那一页上复制';

  @override
  String get measureResults => '结果';

  @override
  String get measureNoResults => '还没有结果';

  @override
  String measureResultCount(int count) {
    return '$count 条';
  }

  @override
  String get measurePhone => '这部手机';

  @override
  String get measureModel => '型号';

  @override
  String get measureSystem => '系统';

  @override
  String get measureKernel => '内核';

  @override
  String get measureServer => '服务器地址';

  @override
  String get measureServerHelper => '以 https:// 开头';

  @override
  String get measureNetwork => '网络';

  @override
  String get measureNetworkHelper => '运营商、网络和城市，例如 移动-5G-广州。换了网络就改一下';

  @override
  String get measureConnectionHow =>
      '一共测 10 轮，每轮隔 30 秒，约 5 分钟。测的时候不要离开这个 App，也不要开 VPN。';

  @override
  String get measureStart => '开始测量';

  @override
  String get measureStop => '停止';

  @override
  String get measureRunning => '正在测量';

  @override
  String measureRounds(int done, int total) {
    return '$done / $total 轮';
  }

  @override
  String get measureLeave => '停止测量并离开？';

  @override
  String get measureLeaveConnection => '已经测到的结果会留下。';

  @override
  String get measureLeaveArchive => '写了一半的消息会删掉，下次从头开始。';

  @override
  String get measureSaved => '结果存好了。请分享给我们。';

  @override
  String get measureShare => '分享';

  @override
  String get measureDelete => '删除';

  @override
  String get measureDeleteAsk => '删除这份结果？';

  @override
  String get measureDeleteText => '没有分享出去的话，就找不回来了。';

  @override
  String get measureArchiveHow =>
      '先写入编造的消息，再像平常那样打开和翻看。中间要把 App 关掉、再打开一次。不会读到也不会改动你自己的聊天记录。';

  @override
  String get measureArchiveSize => '写入多少条消息';

  @override
  String get measureArchiveMillion => '一百万条';

  @override
  String get measureArchiveMillionAbout => '需要 1.4 GB 空间，写入约 5 到 10 分钟';

  @override
  String get measureArchiveTenth => '十万条';

  @override
  String get measureArchiveTenthAbout => '手机空间不够时用，需要 320 MB';

  @override
  String get measureFilling => '正在写入消息';

  @override
  String measureFilled(String done, String total) {
    return '$done / $total 条';
  }

  @override
  String get measureRestart => '消息写好了。请重启手机，再打开这个 App，回到这一页接着测。';

  @override
  String get measureReady => '可以接着测了，约 1 分钟。请不要离开这个 App。';

  @override
  String get measureContinue => '接着测';

  @override
  String get measureDiscard => '不测了，删掉这些消息';

  @override
  String get measurePlug => '请先接上充电器，测的时候不要离开这个 App。';

  @override
  String measureMilliseconds(String ms) {
    return '$ms 毫秒';
  }

  @override
  String measureSeconds(String s) {
    return '$s 秒';
  }

  @override
  String measureSpread(int count, String time) {
    return '$count 次，九成在 $time以内';
  }

  @override
  String measureFailed(int count, String reasons) {
    return '$count 次失败：$reasons';
  }

  @override
  String get measureNever => '没有成功过';

  @override
  String measureLimitMet(String limit) {
    return '达标，要求 $limit以内';
  }

  @override
  String measureLimitMissed(String limit) {
    return '没有达标，要求 $limit以内';
  }

  @override
  String measureFamilyStep(String step, String family) {
    return '$step，$family';
  }

  @override
  String measureReasonTimes(String reason, int count) {
    return '$reason $count 次';
  }

  @override
  String get measureReasonComma => '，';

  @override
  String get measureStepDns => '查询域名';

  @override
  String get measureStepTcp => '建立连接';

  @override
  String get measureStepTls => '加密握手';

  @override
  String get measureStepVersions => '读取版本';

  @override
  String get measureStepServerInfo => '读取服务器信息';

  @override
  String get measureStepStunUdp => '中继，UDP';

  @override
  String get measureStepStunTcp => '中继，TCP';

  @override
  String get measureStepStunTcp443 => '中继，TCP 的 443 端口';

  @override
  String get measureStepAppStart => '启动 App';

  @override
  String get measureStepArchiveFill => '写入全部消息';

  @override
  String get measureStepArchiveFillSlowest => '最慢的一次写入，200 条';

  @override
  String get measureStepArchiveReceive => '收到一条消息';

  @override
  String get measureStepArchiveOpen => '打开聊天记录';

  @override
  String get measureStepArchiveList => '从打开到看见会话列表';

  @override
  String get measureStepArchiveOtherPreviews => '读出其余会话的最新一条';

  @override
  String get measureStepArchiveFirstChat => '第一次打开会话';

  @override
  String get measureStepArchiveFirstPage => '第一次向上翻一页';

  @override
  String get measureStepArchiveChat => '打开一个会话';

  @override
  String get measureStepArchivePage => '向上翻一页';

  @override
  String get measureStepArchiveJump => '跳到一条旧消息';

  @override
  String get measureStepArchiveExport => '全部读出，用于备份';

  @override
  String get measureStepArchiveDeleteChat => '删掉最大的会话';

  @override
  String get measureErrorDns => '查不到域名';

  @override
  String get measureErrorTimeout => '超时';

  @override
  String get measureErrorRefused => '被拒绝';

  @override
  String get measureErrorReset => '被中断';

  @override
  String get measureErrorClosed => '被关闭';

  @override
  String get measureErrorTls => '加密握手失败';

  @override
  String get measureErrorCertificate => '证书不对';

  @override
  String get measureErrorUnreachable => '网络不通';

  @override
  String get measureErrorAnswer => '答复的不是服务器';

  @override
  String measureErrorHttp(String status) {
    return '服务器答 $status';
  }

  @override
  String measureErrorOther(String code) {
    return '其他：$code';
  }

  @override
  String get measureBusy => '另一项测量还没有结束，请等一会儿。';

  @override
  String get measureServerInvalid => '地址不对。要以 https:// 开头，后面是服务器的名称。';
}
