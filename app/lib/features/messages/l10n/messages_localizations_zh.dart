// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'messages_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class MessagesLocalizationsZh extends MessagesLocalizations {
  MessagesLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get messagesTab => '消息';

  @override
  String get messagesTitle => '消息';

  @override
  String get messagesEmpty => '还没有私聊';

  @override
  String get messagesEmptyHint => '用对方的链接或账号 ID 发起私聊，也可以从社群的成员列表里发起。';

  @override
  String get messagesStart => '发起私聊';

  @override
  String get messagesReadOnly => '这部手机现在只能查看，不能发送。';

  @override
  String get messagesNameless => '没有名字的账号';

  @override
  String get messagesMuted => '免打扰';

  @override
  String messagesUnread(int count) {
    return '$count 条未读';
  }

  @override
  String get messagesDirect => '直连';

  @override
  String get messagesRelayed => '经中继';

  @override
  String get messagesViaServer => '经服务器';

  @override
  String get messagesWaiting => '待发送';

  @override
  String messagesOwn(String text) {
    return '我：$text';
  }

  @override
  String get messagesImage => '[图片]';

  @override
  String get messagesVoice => '[语音]';

  @override
  String get messagesVideo => '[视频]';

  @override
  String messagesFile(String name) {
    return '[文件] $name';
  }

  @override
  String get messagesRecalledOwn => '你撤回了一条消息';

  @override
  String get messagesRecalledPeer => '对方撤回了一条消息';

  @override
  String get messagesUnknownKind => '[更新 App 之后才能看]';

  @override
  String get messagesRequested => '请求已发出，等对方接受';

  @override
  String get messagesDeclined => '对方没有接受请求';

  @override
  String get messagesPeerLeft => '对方已退出';

  @override
  String get messagesBlocked => '已拉黑';

  @override
  String get messagesExtraAccount => '多出了一个别的账号';

  @override
  String get messagesExtraAccountText =>
      '只有服务器能把别的账号加进来。它读不到你们的消息，它发的内容也不会显示。你们可以照常聊天。';

  @override
  String get messagesIdentityChanged => '对方的身份变了，确认之前不能发送';

  @override
  String get messagesIdentityChangedText =>
      '对方可能换了手机，或者重置了加密，也可能有人在冒充。最好先当面或者打电话问一问，不要在这个聊天里问。确认之前，什么都不会发给对方。';

  @override
  String get messagesIdentityUpdating => '对方正在更新，暂时不能发送';

  @override
  String get messagesIdentityUpdatingText =>
      '对方正在更换身份密钥，一般几秒钟就好。这期间什么都不会发给对方，好了会自己恢复，不用你做什么。';

  @override
  String get messagesIdentityRefused => '对方的身份没有通过核对，不能发送';

  @override
  String get messagesIdentityRefusedText =>
      '可能有人在冒充对方，比如用对方已经换掉的密钥。请当面扫对方手机上的二维码核对。核对之前，什么都不会发给对方。';

  @override
  String get messagesPeerChoice => '需要确认对方，确认之前不能发送';

  @override
  String get messagesPeerChoiceText =>
      '这段私聊是从服务器恢复的，里面不止一个别的账号，手机分不出哪个是对方。你选定之前，什么都不会发出去。';

  @override
  String get messagesPeerUnconfirmed => '对方没有经过本机确认，不能发送';

  @override
  String get messagesPeerUnconfirmedText =>
      '这段私聊是从服务器恢复的，对方是谁，手机只能听服务器的。最好当面扫对方手机上的二维码核对，也可以自己确认。在这之前，什么都不会发出去。';

  @override
  String get messagesNotices => '通知';

  @override
  String messagesNoticeCount(int count) {
    return '$count 条通知';
  }

  @override
  String get messagesNoNotices => '没有通知';

  @override
  String get messagesNoNoticesHint => '私聊请求、入群申请、举报、身份变化和运营者的公告会出现在这里。';

  @override
  String get messagesNoticeRequest => '私聊请求';

  @override
  String get messagesNoticeApplication => '入群申请';

  @override
  String get messagesNoticeReport => '新的举报';

  @override
  String get messagesNoticeIdentity => '对方的身份变了';

  @override
  String get messagesNoticeAnnouncement => '服务器公告';

  @override
  String messagesNoticeAbout(String what, String whom) {
    return '$what：$whom';
  }

  @override
  String get messagesRequestTitle => '私聊请求';

  @override
  String messagesRequestSource(String name) {
    return '来自社群“$name”的成员列表';
  }

  @override
  String get messagesRequestSourceUnknown => '来自一个社群的成员列表';

  @override
  String get messagesNote => '附言';

  @override
  String get messagesNoNote => '对方没有写附言。';

  @override
  String get messagesIpTitle => '接受以后，对方可能看到你的 IP 地址';

  @override
  String get messagesIpText => '两部手机直接相连时，双方看得到彼此的 IP 地址。';

  @override
  String get messagesIpHiddenTitle => '对方看不到你的 IP 地址';

  @override
  String get messagesIpHiddenText => '你们的消息改经中继转发，中继不保存消息。';

  @override
  String get messagesHideIpForPeer => '对这个人隐藏 IP';

  @override
  String get messagesHideIpForPeerText => '以后可以在私聊信息里改。';

  @override
  String get messagesNoRelay => '你的服务器没有中继，不能隐藏 IP。';

  @override
  String get messagesAccept => '接受';

  @override
  String get messagesDecline => '拒绝';

  @override
  String get messagesDeclinedToast => '已拒绝';

  @override
  String get messagesRequestGone => '这个请求已经不在了';

  @override
  String get messagesRequestGoneText => '对方可能撤回了请求。';

  @override
  String get messagesStartField => '对方的链接或账号 ID';

  @override
  String get messagesStartHelper => '对方可以在“我的”页里复制自己的链接。账号 ID 的样子是 @名字:服务器。';

  @override
  String get messagesStartPaste => '粘贴';

  @override
  String get messagesStartUnknown => '认不出这个链接或账号 ID，请核对一遍。';

  @override
  String get messagesStartMalformed => '这个链接不完整或者有错，请对方重新复制一次。';

  @override
  String get messagesStartCommunity => '这是社群的链接，不是一个人的。请到“社群”页打开它。';

  @override
  String get messagesStartSelf => '这是你自己的账号。';

  @override
  String get messagesComposeTitle => '发送私聊请求';

  @override
  String get messagesComposeText => '对方接受以后，你们才能互相发消息。';

  @override
  String get messagesNoteField => '附言，可以不写';

  @override
  String get messagesNoteHelper => '只能写文字，不能带文件，链接也点不开。附言会加密，经服务器转交。';

  @override
  String messagesNoteTooLong(int max, int over) {
    return '最多 $max 个字，现在多了 $over 个。';
  }

  @override
  String get messagesSendRequest => '发送请求';

  @override
  String get messagesAlreadyChatting => '你们已经有一段私聊，没有再发请求。';

  @override
  String get messagesNoteServerTitle => '附言要经服务器转交';

  @override
  String get messagesNoteServerText =>
      '你开着“绝不使用服务器”，可是附言要在对方接受之前送到，只能加密后经服务器转交。服务器看不到内容。不想这样，就去掉附言，只发请求。';

  @override
  String get messagesNoteServerConfirm => '带附言发送';

  @override
  String get messagesErrorBlocked => '你拉黑了对方，先取消拉黑才能私聊。';

  @override
  String get messagesErrorUnavailable =>
      '找不到这个账号，或者对方还没有设好加密。请核对账号 ID，或者请对方打开一次 App。';

  @override
  String get messagesErrorIdentityChanged => '对方的身份变了，要先确认是本人。什么都没有发出去。';

  @override
  String messagesErrorIdentityUpdating(String wait) {
    return '对方正在更换身份密钥，一般几秒钟就好。请 $wait后再试。';
  }

  @override
  String get messagesErrorIdentityRefused =>
      '没有核对出对方的身份：对方的服务器拿不出证明，或者有人在冒充。请当面扫对方手机上的二维码，核对之后才能私聊。';

  @override
  String messagesErrorRequestLimit(String wait) {
    return '今天发出的私聊请求已经到了上限，请 $wait后再试。';
  }

  @override
  String get messagesErrorState => '这段私聊刚刚有了变化，请返回再看一眼。';

  @override
  String get messagesErrorGone => '这段私聊已经不在了。';

  @override
  String get messagesInfo => '私聊信息';

  @override
  String get messagesGone => '这段私聊已经删除';

  @override
  String get messagesRequestedPanel => '请求已发出。对方接受以后，你们才能互相发消息。';

  @override
  String get messagesDeclinedPanel => '对方没有接受请求。';

  @override
  String get messagesPeerLeftPanel => '对方退出了这段私聊，你发的消息对方收不到。记录还在这部手机上。';

  @override
  String get messagesBlockedPanel => '你拉黑了对方，收不到对方的消息，也不能发送。';

  @override
  String get messagesRequestAgain => '再发一次请求';

  @override
  String get messagesAccountId => '账号 ID';

  @override
  String get messagesDelivery => '消息怎么送达';

  @override
  String get messagesNeverServer => '绝不使用服务器';

  @override
  String get messagesNeverServerText =>
      '消息不在任何服务器上保存；对方不在线时，每条消息都先问你。登录、建立连接和“叫对方上线”的提醒仍然经过服务器；直连打不通或者开了“隐藏 IP”时，消息经不保存内容的中继转发。';

  @override
  String get messagesHideIp => '隐藏 IP';

  @override
  String get messagesHideIpText => '消息改经中继转发，对方看不到你的 IP 地址。中继只转发，不保存。';

  @override
  String get messagesHideIpStuck =>
      '你的服务器现在没有中继，所以和对方建立不了连接。消息会经服务器送达，开着“绝不使用服务器”时就留在手机上等。';

  @override
  String get messagesFollowsOn => '跟随默认：开';

  @override
  String get messagesFollowsOff => '跟随默认：关';

  @override
  String get messagesOn => '开';

  @override
  String get messagesOff => '关';

  @override
  String get messagesFollow => '跟随默认设置';

  @override
  String get messagesFollowText => '在“我的”页里改默认设置，这段私聊跟着变。';

  @override
  String get messagesBlock => '拉黑对方';

  @override
  String messagesBlockTitle(String name) {
    return '拉黑$name？';
  }

  @override
  String get messagesBlockText => '对方的消息和请求都不再送到你这里，包括对方在社群里发的消息。对方不会知道。';

  @override
  String get messagesBlockConfirm => '拉黑';

  @override
  String get messagesBlockedToast => '已拉黑';

  @override
  String get messagesUnblock => '取消拉黑';

  @override
  String get messagesUnblockedToast => '已取消拉黑';

  @override
  String get messagesDelete => '删除私聊';

  @override
  String get messagesDeleteText => '聊天记录会从这部手机上删掉，找不回来。对方会看到你退出了。';

  @override
  String get messagesDeleteLeftText => '聊天记录会从这部手机上删掉，找不回来。';

  @override
  String get messagesDeleteKept =>
      '手机和以后的备份里仍留着对方的账号 ID 和身份密钥，不留消息。这样，以后有人冒充这个账号，手机认得出来。';

  @override
  String get messagesDeleteConfirm => '删除';

  @override
  String get messagesDeletedToast => '已删除';

  @override
  String get messagesWithdraw => '撤回请求';

  @override
  String get messagesWithdrawText => '对方不会再看到这个请求，附言也从这部手机上删掉。';

  @override
  String get messagesWithdrawConfirm => '撤回';

  @override
  String get messagesWithdrawnToast => '已撤回请求';

  @override
  String get messagesBlockedTitle => '拉黑名单';

  @override
  String get messagesBlockedEmpty => '没有拉黑任何人';

  @override
  String get messagesBlockedFromMembers => '来自社群的成员列表';
}
