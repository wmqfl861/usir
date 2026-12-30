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
      '这个 App 只用来测量，不能聊天。结果只留在这台手机上，由你自己分享出去，里面没有消息内容、账号和 IP 地址。';

  @override
  String get measureTests => '测什么';

  @override
  String get measureConnection => '连接测试服务器';

  @override
  String get measureConnectionAbout => '在你的网络上能不能连上、要多久。约 5 分钟';

  @override
  String get measureArchive => '手机上的聊天记录';

  @override
  String get measureArchiveAbout => '存有一百万条消息时，这台手机打开和翻看有多快。约 15 分钟';

  @override
  String get measureScrolling => '滚动很长的聊天';

  @override
  String get measureScrollingAbout => '翻一万条消息时画面流不流畅。约 4 分钟，结果在测完的那一页上复制';

  @override
  String get measureNotices => '消息提醒';

  @override
  String get measureNoticesAbout => 'App 没打开的时候，新消息的提醒来不来、晚多久。要一天，照常用手机就行';

  @override
  String get measureResults => '结果';

  @override
  String get measureNoResults => '还没有结果';

  @override
  String measureResultCount(int count) {
    return '$count 条';
  }

  @override
  String get measurePhone => '这台手机';

  @override
  String get measureModel => '型号';

  @override
  String get measureSystem => '系统';

  @override
  String get measureKernel => '内核';

  @override
  String get measureKey => '密钥放在';

  @override
  String get measureKeyInHardware => '安全硬件里';

  @override
  String get measureKeyInSoftware => '系统的软件里';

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

  @override
  String get measureNoticesHow =>
      'App 会在测试服务器上建两个只用一次的账号，请服务器在一天里不定时地发些消息来。你关掉 App，照常用手机，第二天再回来看来了几条、晚了多久。';

  @override
  String get measureServerName => '服务器名称';

  @override
  String get measureServerNameHelper => '测试服务器的名称，例如 chat.example.org';

  @override
  String get measureInviteCode => '邀请码';

  @override
  String get measureInviteCodeHelper => '我们没有给你的话，就空着';

  @override
  String get measurePrepare => '准备';

  @override
  String get measureNoticesWay => '怎样知道有新消息';

  @override
  String get measureWayApple => '苹果推送';

  @override
  String get measureWayGoogle => '谷歌推送';

  @override
  String get measureWayGoogleAbout => '手机上要有谷歌服务';

  @override
  String get measureWayUnifiedPush => 'UnifiedPush';

  @override
  String get measureWayUnifiedPushAbout => '手机上要装有支持它的 App，例如 ntfy';

  @override
  String get measureWayOwnConnection => 'App 自己保持连接';

  @override
  String get measureWayOwnConnectionAbout => '不用装别的，多费一点电';

  @override
  String get measureNoticesRegistering => '正在登记，几秒钟就好';

  @override
  String get measureNoticesNotAllowed =>
      '没有允许这个 App 发通知，所以收不到提醒。请在手机的设置里允许，再回到这里。';

  @override
  String get measureNoticesNoService =>
      '这种方式在这台手机上用不了。请选另一种，“App 自己保持连接”每台手机都行。';

  @override
  String get measureNoticesNotSupported =>
      '你的 UnifiedPush 用的推送服务，不在我们支持的名单里。请给它换一个服务，或者选“App 自己保持连接”。';

  @override
  String get measureNoticesHeldBack =>
      '手机睡着以后，可能不让这个 App 联网，提醒会晚到。点“允许”可以放开它；想知道不放开是什么样，就不点，直接测。';

  @override
  String get measureNoticesAllow => '允许';

  @override
  String get measureNoticesTime => '测多久';

  @override
  String get measureNoticesDay => '一天';

  @override
  String get measureNoticesHour => '一小时，先试试';

  @override
  String measureNoticesMessages(int count) {
    return '$count 条消息';
  }

  @override
  String get measurePhoneSettings => '手机的设置';

  @override
  String get measurePhoneSettingsHelper => '和省电、自启动有关的，例如 自启动关-省电默认。改了设置就改一下';

  @override
  String get measurePhoneSettingsOpen => '去手机的设置里改';

  @override
  String measureNoticesOn(String time) {
    return '第一条消息一分钟后就来，先等它一下。然后关掉 App，照常用手机。到 $time 就测完了，那以后再回到这一页。';
  }

  @override
  String get measureNoticesOver => '测完了，请保存结果。';

  @override
  String get measureNoticesLook => '看现在的结果';

  @override
  String get measureNoticesEnd => '结束并保存';

  @override
  String get measureNoticesEndAsk => '现在就结束？';

  @override
  String get measureNoticesEndText => '后面的消息就不算了。到现在的结果会存好。';

  @override
  String get measureNoticesDiscard => '不测了';

  @override
  String get measureNoticesDiscardAsk => '不要这次的结果？';

  @override
  String get measureNoticesDiscardText => '到现在的结果会删掉，不能恢复。';

  @override
  String get measureIcon => '图标上的数字';

  @override
  String get measureIconAbout => '收到通知时，桌面的图标上有没有数字。去看一眼，不到一分钟';

  @override
  String measureIconHow(int count) {
    return '点下面的按钮，App 出一条通知，请桌面在图标上写 $count。然后回到桌面看一眼 App 的图标，再回来选看到的是什么。';
  }

  @override
  String get measureIconShow => '出一条通知';

  @override
  String get measureIconSeen => '图标上有什么';

  @override
  String measureIconNumber(int count) {
    return '数字 $count';
  }

  @override
  String get measureIconOther => '别的数字';

  @override
  String get measureIconDot => '只有一个圆点';

  @override
  String get measureIconNothing => '什么也没有';

  @override
  String measureMinutes(String min) {
    return '$min 分钟';
  }

  @override
  String get measureErrorMissing => '没有收到';

  @override
  String get measureAccountInUse => '这个 App 里已经有一个账号，不是测试用的，所以没有动它。请换一台手机测这一项。';

  @override
  String get measureNothingLater => '这台服务器不能定时发消息，这一项测不了。请填我们给你的测试服务器。';

  @override
  String get measureDirect => '两台手机直连';

  @override
  String get measureDirectAbout => '两台手机能不能直接连上、要多久。要两个人一起，约 2 分钟';

  @override
  String get measureDirectHow =>
      '要两个人、两台手机，各用各的网络：一台等着，另一台去连 20 次，约 2 分钟。连上以后，两台手机彼此看得到对方的 IP 地址。结果里没有它，只有你们各自写的网络。';

  @override
  String get measureDirectPrepare => '先在测试服务器上建一个只用一次的账号，两台手机都要建。';

  @override
  String get measurePlace => '这台手机在哪里';

  @override
  String get measureInMainland => '中国大陆';

  @override
  String get measureElsewhere => '其他地方';

  @override
  String get measureRole => '这台手机做什么';

  @override
  String get measureRoleWait => '等着对方来连';

  @override
  String get measureRoleConnect => '去连对方，记下结果';

  @override
  String get measureTestAccount => '这台手机的测试账号';

  @override
  String get measureTestAccountAbout =>
      '发给对方，请对方填上。不要发给别人：知道它的人也能来连，看得到这台手机的 IP 地址。';

  @override
  String get measureWait => '开始等';

  @override
  String get measureWaiting => '正在等对方来连，请不要离开这个 App';

  @override
  String measureWaitingCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '连上过 $count 次',
      zero: '还没有连上过',
    );
    return '$_temp0';
  }

  @override
  String get measureOtherAccount => '对方的测试账号';

  @override
  String get measureOtherAccountHelper => '写在对方手机的这一页上，以 @ 开头';

  @override
  String get measureOtherAccountWrong => '这不是测试账号。请让对方点一下账号，复制以后发给你。';

  @override
  String get measureNobodyThere => '对方的手机没有回答。请对方点“开始等”，留在这一页上；再核对一下账号。';

  @override
  String get measureLeaveWaiting => '对方就连不上这台手机了。';

  @override
  String get measureEndAccount => '测完了，退出测试账号';

  @override
  String get measureSumDirect => '直接连上';

  @override
  String get measureSumRelayed => '经中继连上';

  @override
  String get measureSumFailed => '没有连上';

  @override
  String measureSumInTime(String limit) {
    return '$limit内连上';
  }

  @override
  String measureSumOf(int part, int total) {
    return '$part / $total 次';
  }

  @override
  String get measureStepP2pAnswer => '等到对方应答';

  @override
  String get measureStepP2pCandidates => '找齐自己的网络地址';

  @override
  String get measureStepP2pHandshake => '从应答到连通';

  @override
  String get measureStepP2pDirect => '直接连上，全程';

  @override
  String get measureStepP2pRelayed => '经中继连上，全程';

  @override
  String get measureStepP2pDirectRtt => '直连时一来一回';

  @override
  String get measureStepP2pRelayedRtt => '经中继时一来一回';

  @override
  String get measureErrorNoPath => '两台手机之间没有通的路';

  @override
  String get measureErrorPeerLeft => '对方中断了';

  @override
  String get measureErrorPeerUnreachable => '请求送不到对方';
}
