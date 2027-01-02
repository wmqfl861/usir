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
  String get messagesReadOnly => '这台手机现在只能查看，不能发送。';

  @override
  String get messagesNameless => '没有名字的账号';

  @override
  String get messagesUnchosen => '还没有选定对方';

  @override
  String get messagesMuted => '免打扰';

  @override
  String messagesUnread(int count) {
    return '$count 条未读';
  }

  @override
  String messagesOwn(String text) {
    return '我：$text';
  }

  @override
  String get messagesRequested => '请求已发出，等对方接受';

  @override
  String get messagesDeclined => '对方没有接受请求';

  @override
  String get messagesPeerLeft => '对方已退出';

  @override
  String get messagesEnded => '已结束';

  @override
  String get messagesServerBlocked => '你的服务器不再和对方的服务器来往';

  @override
  String get messagesBlocked => '已拉黑';

  @override
  String get messagesExtraAccount => '多出了一个别的账号';

  @override
  String messagesExtraAccountNamed(String account) {
    return '服务器把别的账号加进了这段私聊：$account。它读不到你们的消息。';
  }

  @override
  String get messagesExtraAccountText =>
      '只有服务器能把别的账号加进来。它读不到你们的消息，它发的内容也不会显示。你们可以照常聊天。';

  @override
  String get messagesIdentityChanged => '对方的身份对不上，确认之前不能发送';

  @override
  String get messagesIdentityChangedText =>
      '服务器给出的身份，和这台手机记着的不是同一个。对方可能换了手机，或者重置了加密，也可能有人在冒充。最好先当面或者打电话问一问，不要在这个聊天里问。确认之前，什么都不会发给对方。';

  @override
  String get messagesIdentityUpdating => '对方正在更换密钥，消息会晚一点发出';

  @override
  String get messagesIdentityUpdatingText =>
      '对方正在更换身份密钥，一般几秒钟就好。这期间你发的消息先留在手机上，好了会自己发出，不用你做什么。';

  @override
  String get messagesIdentityRefused => '对方的身份没有通过核对，不能发送';

  @override
  String get messagesIdentityRefusedText =>
      '可能有人在冒充对方，比如用对方已经换掉的密钥；也可能是这个 App 太旧，看不懂对方的身份证明。弄清楚之前，什么都不会发给对方。';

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
  String get messagesNoNoticesHint => '私聊请求、入群申请、举报、举报的结果和身份变化会出现在这里。';

  @override
  String get messagesNoticeRequest => '私聊请求';

  @override
  String get messagesNoticeApplication => '入群申请';

  @override
  String get messagesNoticeReport => '新的举报';

  @override
  String get messagesNoticeReportUnanswered => '举报没有回音';

  @override
  String get messagesNoticeIdentity => '对方的身份对不上';

  @override
  String get messagesNoticeReportDecided => '运营者处理了你的举报';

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
  String get messagesIpText => '两台手机直接相连时，双方看得到彼此的 IP 地址。';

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
  String get messagesOwnNameless => '你还没有名字';

  @override
  String get messagesOwnNamelessText => '对方只看得到你的账号 ID，认不出是谁。可以先起一个名字。';

  @override
  String get messagesOwnNameChoose => '起一个名字';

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
  String get messagesErrorServerBlocked => '你的服务器不和对方的服务器来往，所以不能和对方私聊。';

  @override
  String get messagesErrorThirdAccount =>
      '这段私聊里不只你们两个账号，你的服务器不让你加入。可以请对方重新发一次请求。';

  @override
  String get messagesErrorUnavailable =>
      '找不到这个账号，或者对方还没有设好加密。请核对账号 ID，或者请对方打开一次 App。';

  @override
  String get messagesErrorUnconfirmed =>
      '要先确认对方是本人：对方的身份对不上，或者你们的私聊是从服务器恢复的。请打开和对方的私聊确认。什么都没有发出去。';

  @override
  String messagesErrorIdentityUpdating(String wait) {
    return '对方正在更换身份密钥，一般几秒钟就好。请 $wait后再试。';
  }

  @override
  String get messagesErrorIdentityRefused =>
      '没有核对出对方的身份：服务器拿不出证明，或者有人在冒充。对方删除了账号，也会这样。请当面扫对方手机上的二维码，核对之后才能私聊。';

  @override
  String messagesErrorRequestLimit(String wait) {
    return '今天发出的私聊请求已经到了上限，请 $wait后再试。';
  }

  @override
  String messagesErrorNudgeLimit(String wait) {
    return '暂时不能再叫对方了，请 $wait后再试。对方一打开 App，消息就自动发出。';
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
  String get messagesPeerLeftPanel => '对方退出了这段私聊，你发的消息对方收不到。记录还在这台手机上。';

  @override
  String get messagesServerBlockedPanel =>
      '你的服务器不再和对方的服务器来往，这段私聊结束了。记录还在这台手机上。';

  @override
  String get messagesRequestVoidPanel => '你的服务器不再和对方的服务器来往，这个请求作废了。';

  @override
  String get messagesBlockedPanel => '你拉黑了对方，收不到对方的消息，也不能发送。';

  @override
  String get messagesRequestAgain => '再发一次请求';

  @override
  String get messagesAccountId => '账号 ID';

  @override
  String get messagesMute => '免打扰';

  @override
  String get messagesMuteText => '有新消息时不提醒，未读数照常显示。';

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
  String get messagesBlockText =>
      '对方的消息和请求都不再送到你这里。你们都在的社群里，对方发的消息、公告和文件你也看不到。对方不会知道，但是你的服务器的运营者看得到你拉黑了谁。';

  @override
  String messagesBlockManaged(String name) {
    return '对方也在你管理的“$name”里。拉黑以后你看不到对方在那里说了什么，也就管不了。';
  }

  @override
  String messagesBlockManagedMany(int count) {
    return '对方也在你管理的 $count 个社群里。拉黑以后你看不到对方在那里说了什么，也就管不了。';
  }

  @override
  String get messagesBlockManagedPerhaps =>
      '要是对方也在你管理的社群里，拉黑以后你看不到对方在那里说了什么，也就管不了。';

  @override
  String get messagesBlockRequestText => '要举报的话，先举报再拉黑：拉黑以后，这个请求就不显示了。';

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
  String get messagesDeleteText => '聊天记录会从这台手机上删掉，找不回来。对方会看到你退出了。';

  @override
  String get messagesDeleteLeftText => '聊天记录会从这台手机上删掉，找不回来。';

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
  String get messagesWithdrawText => '对方不会再看到这个请求，附言也从这台手机上删掉。';

  @override
  String get messagesWithdrawConfirm => '撤回';

  @override
  String get messagesWithdrawnToast => '已撤回请求';

  @override
  String get messagesContact => '对方的身份';

  @override
  String get messagesContactRow => '手机凭什么认出对方，当面怎样核对';

  @override
  String get messagesContactVerified => '当面核对过';

  @override
  String get messagesContactVerifiedText => '你扫过对方手机上的二维码，和服务器给出的身份一致。';

  @override
  String get messagesContactWatch => '以后这个身份变了，手机会提醒你。';

  @override
  String get messagesContactFine => '没有发现问题';

  @override
  String get messagesContactFineText =>
      '对方是谁，现在只有服务器说了算。见面时扫一下对方手机上的二维码，就能确定服务器说的是真的。';

  @override
  String get messagesContactFineKey =>
      '对方用自己的密钥证明了这个身份。可是手机不知道拿着密钥的是不是你认识的那个人，见面时扫一下对方手机上的二维码就能确定。';

  @override
  String get messagesContactFineOther => '这不是 U社 的账号。对方是谁只有它的服务器能说明，手机核对不了。';

  @override
  String get messagesContactNotSetUp => '对方还没有设置好加密';

  @override
  String get messagesContactNotSetUpText =>
      '现在什么都发不过去。对方登录以后，App 会自己设好，不用你做什么。';

  @override
  String get messagesContactReset => '对方的加密身份变了';

  @override
  String get messagesContactResetText =>
      '可能是对方重新设置了加密，比如丢了手机又没有备份。也可能是服务器换上了自己的一份。这两种情况在手机上看起来一样。';

  @override
  String get messagesContactResetKey =>
      '可能是对方重新设置了加密，比如丢了手机。新的身份有对方的密钥证明，不会是服务器换的，但是拿到对方密钥的人也换得了。';

  @override
  String get messagesContactKeyReplaced => '对方换了身份密钥';

  @override
  String get messagesContactKeyReplacedText =>
      '以前的密钥证明了新的这一把。可能是对方自己换的，也可能是拿到旧密钥的人换的。这两种情况在手机上看起来一样。';

  @override
  String get messagesContactOtherAccount => '对方用了另一个账号';

  @override
  String get messagesContactOtherAccountText =>
      '你的手机认识这个密钥身份，不过是在另一个账号上。可能是对方换了服务器，也可能是拿到对方密钥的人在这台服务器上注册的。这两种情况在手机上看起来一样。';

  @override
  String get messagesContactOtherUnchecked =>
      '以前的那个账号现在查不到。对方要是在那边换过密钥，这里看不出来。';

  @override
  String get messagesContactMeetAgain => '以前的身份是你当面核对过的，最好再见一次面，扫对方手机上新的二维码。';

  @override
  String get messagesContactAsk =>
      '先当面或者打电话问一问，不要在聊天里问：在那里回答你的，就是拿着新身份的人。确认之前，什么都不会发给对方。';

  @override
  String get messagesContactUnconfirmed => '没有在这台手机上确认过';

  @override
  String get messagesContactUnconfirmedText =>
      '这台手机上的聊天是从服务器恢复的，不记得对方以前的身份。对方是谁，现在只能听服务器的。';

  @override
  String get messagesContactUnconfirmedAsk =>
      '最好当面扫对方手机上的二维码，也可以打电话问清楚再确认。确认之前，什么都不会发给对方。';

  @override
  String get messagesContactUpdating => '对方正在更换密钥';

  @override
  String get messagesContactUpdatingText => '一般几秒钟就好。这里会自己再看，不用你做什么。';

  @override
  String get messagesContactUnproven => '对方还拿不出身份证明';

  @override
  String get messagesContactUnprovenText =>
      '对方用的是密钥身份，应该由对方自己的密钥来证明，可是服务器拿不出这份证明。';

  @override
  String get messagesContactUnprovenAsk =>
      '先当面扫对方手机上的二维码，才能和对方私聊，或者邀请对方进社群。对方的 App 联网以后会补上证明，也可以过一会儿再来看。';

  @override
  String get messagesContactUnprovenVerified => '你当面核对过，所以可以照常聊天。';

  @override
  String get messagesContactUpdateNeeded => '看不懂对方的身份证明';

  @override
  String get messagesContactUpdateNeededText =>
      '可能对方的 App 比你的新，也可能有人改动过这份证明。请先把 U社 更新到最新版本。';

  @override
  String get messagesContactAfterUpdate => '更新以后再来看。在那之前，什么都不会发给对方。';

  @override
  String get messagesContactKeyLeaked => '对方的密钥泄露过';

  @override
  String get messagesContactKeyLeakedText =>
      '对方以前的一把密钥换成了两把不同的，说明别人也拿到过它。你的手机以前认识的那个身份，也不一定是对方的。';

  @override
  String get messagesContactNotRight => '对方的身份没有通过核对';

  @override
  String get messagesContactNotRightText =>
      '服务器给出的身份证明不对：可能没有了，可能签名对不上，也可能是一份旧的。有人可能在冒充对方。对方删除了账号，也会这样。';

  @override
  String get messagesContactScanOnline =>
      '请当面扫对方手机上的二维码核对，扫的时候让对方的手机连着网。核对之前，什么都不会发给对方。';

  @override
  String get messagesContactScan => '请当面扫对方手机上的二维码核对。核对之前，什么都不会发给对方。';

  @override
  String get messagesContactLink => '链接和服务器说的不一样';

  @override
  String get messagesContactLinkText =>
      '链接里的身份，和服务器给出的不是同一个。可能链接是旧的，也可能链接或者服务器是假的。请向对方要一个新的链接，或者当面扫对方手机上的二维码。';

  @override
  String messagesContactDetail(String detail) {
    return '反馈问题时请写上：$detail';
  }

  @override
  String get messagesContactConfirm => '确认是对方';

  @override
  String get messagesContactConfirmTitle => '确认这就是对方？';

  @override
  String get messagesContactConfirmText =>
      '确认以后，消息会发给现在的这个身份。还没有当面或者打电话问过，就先不要确认。';

  @override
  String get messagesContactConfirmed => '已确认';

  @override
  String get messagesContactChangedAgain => '你看的时候，对方的身份又变了。下面是现在的情况，请重新看一遍。';

  @override
  String get messagesContactNotConfirmable => '这个身份不能直接确认，要当面扫码核对。';

  @override
  String get messagesContactGone => '查不到这个账号，或者这台手机还没有核对过对方。';

  @override
  String messagesContactUnknown(String reason) {
    return '现在查不到对方的身份。这不说明对方有什么问题。$reason';
  }

  @override
  String get messagesContactCheck => '查看并确认';

  @override
  String get messagesContactWhy => '查看原因';

  @override
  String get messagesContactScanned => '二维码和服务器说的不一样';

  @override
  String get messagesContactScannedText =>
      '你当面扫到的身份，和服务器给出的不是同一个。可能有人在冒充对方。也可能对方刚换过手机或者密钥，或者你扫到的是一个旧的二维码。';

  @override
  String get messagesContactScannedAsk =>
      '请对方让手机连上网，重新打开二维码，你再扫一次。见不到面就打电话问清楚，不要在聊天里问。确认之前，什么都不会发给对方。';

  @override
  String get messagesVerify => '当面扫码核对';

  @override
  String get messagesVerifyRow => '见面时扫对方手机上的二维码，确定这个账号就是对方的';

  @override
  String get messagesVerifyTitle => '当面核对';

  @override
  String messagesVerifyWho(String name) {
    return '核对 $name';
  }

  @override
  String get messagesVerifyHint =>
      '请对方在自己的手机上打开 U社，点“我的”里的“我的二维码”，当着你的面打开给你扫。照片、截图和别人发来的图都不算。';

  @override
  String get messagesVerifyNoCamera =>
      '当面核对只能用相机扫对方手机上的二维码，图片不算。请换一部有相机的手机登录，再来核对。';

  @override
  String get messagesVerifyChecking => '正在核对';

  @override
  String messagesVerifyDone(String name) {
    return '已当面核对 $name';
  }

  @override
  String get messagesVerifyDoneNameless => '已当面核对这个账号';

  @override
  String get messagesVerifyMutual => '让对方也扫一下你的二维码，对方的手机才能确定你是谁。';

  @override
  String get messagesVerifyAgain => '再扫一次';

  @override
  String get messagesVerifyAnother => '这是另一个账号的二维码';

  @override
  String messagesVerifyAnotherText(String name) {
    return '你刚才打开的是“$name”，对方手机上是另一个账号，所以谁也没有核对。请现在就问对方：“$name”是不是你的账号？';
  }

  @override
  String get messagesVerifyAnotherNameless =>
      '对方手机上的账号，不是你刚才打开的那一个，所以谁也没有核对。请现在就问对方：那个账号是不是你的？';

  @override
  String get messagesVerifyScanned => '扫到的账号';

  @override
  String get messagesVerifyOpened => '刚才打开的账号';

  @override
  String get messagesVerifyYes => '对方说是';

  @override
  String get messagesVerifyYesText =>
      '一个人可以有两个账号，也可能换过服务器。请对方登录你刚才打开的那个账号，再打开二维码给你扫。';

  @override
  String get messagesVerifyNo => '对方说不是';

  @override
  String get messagesVerifyNoText => '你刚才打开的那个账号在冒充对方。不要再和它聊，可以把它拉黑。';

  @override
  String get messagesVerifyMismatch => '对不上，先不要相信这个账号';

  @override
  String get messagesVerifyMismatchText =>
      '二维码里的身份，和服务器给出的不是同一个。可能有人在冒充对方，也可能对方刚换过手机或者密钥，服务器给出的还是旧的。';

  @override
  String get messagesVerifyMismatchAsk =>
      '请对方让手机连上网，关掉二维码再打开，你再扫一次。还是对不上，重要的事就当面说。手机会记住这次没有对上：你确认之前，什么都不会发给这个账号。';

  @override
  String get messagesVerifyUpdateText => '所以这次谁也没有核对。更新以后，请再扫一次。';

  @override
  String get messagesVerifyFailed => '还没有核对成';

  @override
  String get messagesVerifyGone => '你刚才打开的私聊或者成员已经不在了，所以谁也没有核对。';

  @override
  String get messagesVerifyOwn => '这是你自己的二维码';

  @override
  String get messagesVerifyOwnText => '请扫对方手机上的那一个。';

  @override
  String get messagesVerifyOther => '这不是账号的二维码';

  @override
  String get messagesVerifyOtherText => '请对方打开“我的”里的“我的二维码”。';

  @override
  String get messagesVerifyBrokenText => '请对方关掉二维码，再打开一次。';

  @override
  String get messagesChooseVerified => '你核对的账号不在这段私聊里';

  @override
  String messagesChooseVerifiedText(String account) {
    return '$account\n\n原来在这里和你聊的，可能是对方的另一个账号，也可能是别人。请现在就问对方。';
  }

  @override
  String get messagesChoose => '选择对方';

  @override
  String get messagesChooseText =>
      '这段私聊是从服务器恢复的，手机分不出你原来在和哪个账号聊。名字是账号自己起的，谁都可以叫一样的名字，请看清账号 ID。最好先当面扫对方手机上的二维码。';

  @override
  String get messagesChooseTitle => '确认这个账号是对方？';

  @override
  String messagesChooseConfirmText(String account) {
    return '$account\n\n选定以后，这段私聊只和这个账号继续，不能再改。选错了，消息就会发给别人。';
  }

  @override
  String get messagesChooseConfirm => '是对方';

  @override
  String get messagesChosen => '已选定，可以继续聊了';

  @override
  String get messagesChooseGone => '这个账号已经不在这段私聊里了。';

  @override
  String get messagesChooseSettled => '对方已经选定了';

  @override
  String get messagesPerson => '账号';

  @override
  String get messagesPersonServer => '服务器';

  @override
  String get messagesPersonAsk => '对方在别的服务器上';

  @override
  String messagesPersonAskText(String server) {
    return '要核对对方的身份，得去问 $server。那台服务器会知道有人打开了这个链接，还有这个人用的是哪台服务器。链接要是专门发给你的，它就知道是你。';
  }

  @override
  String get messagesPersonGoOn => '继续';

  @override
  String get messagesPersonChat => '发起私聊';

  @override
  String get messagesPersonOpen => '打开私聊';

  @override
  String get messagesPersonAnyway => '仍然发起私聊';

  @override
  String get messagesPersonAnywayTitle => '链接对不上，仍然发起私聊？';

  @override
  String get messagesPersonAnywayText => '收到你消息的，可能不是给你链接的那个人。';

  @override
  String get messagesForwardFind => '按名字或账号 ID 找';

  @override
  String get messagesForwardChats => '私聊';

  @override
  String messagesForwardAllChats(int count) {
    return '全部 $count 个私聊';
  }

  @override
  String get messagesForwardNotFound => '没有找到这样的私聊或社群';

  @override
  String get messagesForwardNowhere => '还没有可以转发的地方';

  @override
  String get messagesForwardNowhereText => '先发起一段私聊，或者加入一个社群。';

  @override
  String get messagesForwardTo => '转发给';

  @override
  String messagesForwardChannel(String name) {
    return '频道“$name”';
  }

  @override
  String get messagesForwardNote => '只发内容，不带原来是谁写的、从哪里来的。';

  @override
  String get messagesForwardDownload => '它还不在这台手机上，会先下载，再转发。';

  @override
  String get messagesForwardVoiceWaits => '现在连不上对方的手机，语音等连上以后再发。';

  @override
  String get messagesForwardWaiting => '下载完就转发。离开这一页，就不转发了。';

  @override
  String get messagesForwarded => '已转发';

  @override
  String get messagesForwardGone => '这条消息已经不在了';

  @override
  String get messagesForwardGoneText => '它被撤回或者删除了，不能再转发。';

  @override
  String get messagesBlockedTitle => '拉黑名单';

  @override
  String get messagesBlockedEmpty => '没有拉黑任何人';

  @override
  String get messagesBlockedAfter => '取消拉黑以后，私聊里漏掉的消息，服务器还留着的会补上；社群里漏掉的不会。';

  @override
  String get messagesBlockedNoneText =>
      '拉黑一个人以后，对方的消息和请求都不再送到你这里，在社群里也看不到对方说的话。在私聊信息和成员资料里可以拉黑。';

  @override
  String get messagesBlockedFromMembers => '来自社群的成员列表';
}
