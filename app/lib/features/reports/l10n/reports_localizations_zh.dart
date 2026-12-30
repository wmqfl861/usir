// SPDX-License-Identifier: AGPL-3.0-only

// ignore: unused_import
import 'package:intl/intl.dart' as intl;

import 'reports_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class ReportsLocalizationsZh extends ReportsLocalizations {
  ReportsLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get reportsReport => '举报';

  @override
  String reportsMember(String name) {
    return '举报“$name”';
  }

  @override
  String get reportsMessage => '举报这条消息';

  @override
  String get reportsFile => '举报这个文件';

  @override
  String get reportsChoose => '选一个最接近的原因。';

  @override
  String get reportsSpam => '垃圾广告、刷屏';

  @override
  String get reportsScam => '诈骗';

  @override
  String get reportsHarassment => '骚扰、辱骂';

  @override
  String get reportsHate => '仇恨、歧视';

  @override
  String get reportsViolence => '暴力、威胁';

  @override
  String get reportsSexual => '色情内容';

  @override
  String get reportsMinors => '伤害未成年人';

  @override
  String get reportsIllegal => '其他违法内容';

  @override
  String get reportsImpersonation => '冒充别人';

  @override
  String get reportsOther => '其他';

  @override
  String get reportsToAdmins => '交给群主和管理员';

  @override
  String get reportsToAdminsText => '他们看得到是你举报的。被举报的人不会收到。';

  @override
  String get reportsNamesMessage => '举报里只写明是哪条消息，不带消息的内容。他们自己到频道里看。';

  @override
  String get reportsReason => '原因';

  @override
  String get reportsComment => '说明（可以不写）';

  @override
  String get reportsWhat => '说明';

  @override
  String get reportsRecipients => '会交给';

  @override
  String get reportsComma => '、';

  @override
  String get reportsSend => '提交举报';

  @override
  String get reportsNobody => '没有人能收到这份举报';

  @override
  String get reportsNobodyText => '除了你和被举报的人，这个社群没有别的群主和管理员。你可以拉黑对方，或者退出这个社群。';

  @override
  String get reportsNobodyOwner => '你是群主，这个社群没有别的管理员。你可以自己处理：在成员资料里能禁言、移出和拉黑。';

  @override
  String get reportsTooMany => '你一天里在这个社群举报了太多次。过一天再试。';

  @override
  String get reportsNotFound => '找不到被举报的人或消息了，可能刚刚离开或者撤回。';

  @override
  String reportsCommunity(String name) {
    return '举报社群“$name”';
  }

  @override
  String get reportsCommunityRow => '举报这个社群';

  @override
  String get reportsCommunityRowText => '交给服务器的运营者';

  @override
  String get reportsWhole => '这里举报的是整个社群。只想举报某个人或者某条消息，就打开那个人的资料，或者长按那条消息。';

  @override
  String get reportsInstead => '你也可以改向服务器的运营者举报这个社群。';

  @override
  String get reportsToOperators => '交给服务器的运营者';

  @override
  String get reportsMessages => '附上的消息（可以不选）';

  @override
  String get reportsChooseMessages => '选消息';

  @override
  String get reportsNoneChosen => '没有选';

  @override
  String reportsChosen(int count) {
    return '$count 条';
  }

  @override
  String get reportsReadChosen =>
      '运营者会看到你选的这几条，和其中的图片、语音、文件。别的消息他们看不到，前后紧挨着的也看不到。';

  @override
  String get reportsReadChat =>
      '运营者会看到你选的这几条，和其中的图片、语音、文件。服务器上没有的，比如两台手机直连的、已经到期的，图片、语音和文件只看得到文件名。别的消息他们看不到，前后紧挨着的也看不到。';

  @override
  String get reportsReadOpen => '这个社群的内容不加密，服务器的运营者本来就看得到。选出几条，他们就知道你说的是哪些。';

  @override
  String get reportsNote => '附上对方的附言';

  @override
  String reportsNoteText(String note) {
    return '对方写的是：“$note”';
  }

  @override
  String get reportsReadNote => '运营者会看到这段附言。服务器上没有留着它，所以没有人能证明是对方写的，运营者也知道这一点。';

  @override
  String get reportsOwnOperator => '你的服务器的运营者';

  @override
  String reportsOwnOperatorText(String server) {
    return '$server。知道是你举报的。';
  }

  @override
  String get reportsCommunityOperator => '社群所在服务器的运营者';

  @override
  String get reportsPeerOperator => '对方服务器的运营者';

  @override
  String reportsPeerOperatorText(String server) {
    return '$server。看得出是你举报的，因为这段私聊里只有你们两个人。';
  }

  @override
  String get reportsProject => 'U社 的项目方';

  @override
  String reportsSeesServer(String server, String own) {
    return '$server。只看得到举报来自 $own。那里没有几个人的话，猜得出是你。';
  }

  @override
  String reportsProjectText(String own) {
    return '这个社群上架在公开目录里，项目方能把它下架。只看得到举报来自 $own。那里没有几个人的话，猜得出是你。';
  }

  @override
  String get reportsForwardCommunity => '也交给社群所在的服务器';

  @override
  String get reportsForwardCommunityText => '那里的运营者往往就是群主本人。不想让他们看到，就关掉。';

  @override
  String get reportsForwardListed => '关掉以后，项目方照样会收到。';

  @override
  String get reportsForwardPeer => '也交给对方的服务器';

  @override
  String get reportsForwardPeerText => '只有那里的运营者能暂停对方的账号。不想让他们看到，就关掉。';

  @override
  String get reportsAdvice => '运营者会看到原文。别写名字、号码和邮箱。';

  @override
  String get reportsTargetInvalid => '你的服务器不接受这份举报：它找不到你要举报的社群或者私聊。';

  @override
  String get reportsMessageDiffers =>
      '有一条消息和服务器上的对不上，或者这台手机没有它的密钥，所以举报没有提交。去掉那一条再试。';

  @override
  String get reportsWhichOne => '看是哪一条';

  @override
  String get reportsTakeOut => '去掉它';

  @override
  String get reportsRequestGone => '找不到这个请求或者里面的附言了，可能刚刚撤回。可以不附上附言再试一次。';

  @override
  String get reportsMessageGone => '你选的消息有一条已经找不到了。换几条再试。';

  @override
  String get reportsTooManyMessages => '一份举报最多附 20 条消息。去掉几条再试。';

  @override
  String get reportsTooManyToday => '你今天举报了太多次。明天再试。';

  @override
  String get reportsSuspended => '你的账号被服务器的运营者暂停了，现在不能举报。';

  @override
  String get reportsNobodyKnows => '服务器没有回答，不知道举报交上去了没有。再提交一次也没有关系。';

  @override
  String get reportsChooseHint => '点一条消息就选上，最多 20 条。自己发的不能选。';

  @override
  String reportsChosenOf(int count) {
    return '选了 $count 条，最多 20 条';
  }

  @override
  String get reportsChosenMost => '最多选 20 条';

  @override
  String get reportsNothingToChoose => '这台手机上没有这个社群的消息';

  @override
  String get reportsSubmitted => '举报已经提交';

  @override
  String reportsSubmittedText(String page) {
    return '处理了没有、有没有采取措施，以后在“我的”的“$page”里看。';
  }

  @override
  String get reportsNumber => '举报编号';

  @override
  String get reportsNumberText => '要问运营者的话，告诉他们这个编号。';

  @override
  String get reportsWentTo => '已经交给';

  @override
  String get reportsIncluded => '附上的消息';

  @override
  String reportsVerified(int count) {
    return '$count 条核对过了';
  }

  @override
  String get reportsVerifiedText => '和服务器上的一样，运营者看得到内容。';

  @override
  String reportsUnverified(int count) {
    return '$count 条没有办法核对';
  }

  @override
  String get reportsUnverifiedText =>
      '只有你的手机上有。运营者看得到文字，图片、语音和文件只看得到文件名，也知道没有人能证明。';

  @override
  String reportsFailed(int count) {
    return '$count 条没有通过核对';
  }

  @override
  String get reportsFailedText => '可能已经撤回了。运营者只知道你指的是哪条，看不到内容。';

  @override
  String reportsNotHeld(int count) {
    return '$count 条在服务器上已经没有了';
  }

  @override
  String get reportsNotHeldText => '运营者只知道你指的是哪条，看不到内容。';

  @override
  String get reportsStillThere => '举报不会让对方停下来';

  @override
  String get reportsStillThereText => '不想再收到对方的消息，就拉黑对方。';

  @override
  String get reportsOperators => '交给运营者的举报';

  @override
  String get reportsOperatorsNoneText => '你向运营者举报以后，会列在这里，处理了没有也写在这里。';

  @override
  String get reportsOperatorsForgets => '处理完再过一段时间，服务器就不再记得是谁举报的，这里也不再列出来。';

  @override
  String get reportsOperatorsTooOld => '你的服务器还说不出处理的结果';

  @override
  String get reportsOperatorsTooOldText => '它的版本太旧。想知道结果，就把举报编号告诉它的运营者。';

  @override
  String reportsChatWith(String name) {
    return '和“$name”的私聊';
  }

  @override
  String get reportsChatUnknown => '一段私聊';

  @override
  String reportsCommunityNamed(String name) {
    return '社群“$name”';
  }

  @override
  String reportsCommunityOn(String server) {
    return '$server 上的社群';
  }

  @override
  String get reportsNotHere => '这台手机上已经没有了';

  @override
  String get reportsUndecided => '还没有处理';

  @override
  String reportsUndecidedText(String server) {
    return '$server 的运营者还没有处理这份举报。处理了以后，这里会写明。';
  }

  @override
  String get reportsActed => '采取了措施';

  @override
  String reportsActedText(String server, String time) {
    return '$server 的运营者在 $time 处理了这份举报。具体做了什么涉及别人，所以这里不写。';
  }

  @override
  String get reportsNothingWrong => '没有发现问题';

  @override
  String reportsNothingWrongText(String server, String time) {
    return '$server 的运营者在 $time 看过这份举报，没有发现违反规则的地方。';
  }

  @override
  String get reportsLookedAt => '处理过了';

  @override
  String reportsLookedAtText(String server, String time) {
    return '$server 的运营者在 $time 处理了这份举报。这个版本的 App 认不出结果，更新以后再看。';
  }

  @override
  String get reportsDisagree => '不满意这个结果？';

  @override
  String reportsDisagreeOwn(String server) {
    return '把举报编号告诉 $server 的运营者，请他们再看一次。那台服务器不是我们运营的。';
  }

  @override
  String get reportsDisagreeOfficial => '写信告诉我们，附上举报编号，我们再看一次。地址在官网上。';

  @override
  String get reportsDisagreeHow => '看申诉的办法';

  @override
  String get reportsOthersDecide => '上面写的只是你的服务器怎样处理。别的运营者各自处理，结果不会告诉你。';

  @override
  String get reportsMine => '我的举报';

  @override
  String get reportsMineText => '你在这里举报过谁，送到了没有';

  @override
  String get reportsMineNone => '没有举报';

  @override
  String get reportsMineNoneText => '你在这个社群举报的人和消息会列在这里，留 30 天。';

  @override
  String reportsMessageOf(String name) {
    return '“$name”的消息';
  }

  @override
  String get reportsMessageUnknown => '不知道是谁发的消息';

  @override
  String get reportsOut => '已经发出';

  @override
  String get reportsOutText => '还没有人的手机确认收到。这台手机会接着送，最多一个星期。';

  @override
  String get reportsNotOut => '还没有送出去';

  @override
  String get reportsNotOutText => '连上网以后，这台手机会自己送，最多一个星期。';

  @override
  String get reportsNotOutHeld => '现在还不能交给任何人，原因在下面。';

  @override
  String get reportsArrived => '已经送到';

  @override
  String get reportsArrivedText => '至少有一个人的手机收到了。对方看过没有，App 不知道。';

  @override
  String get reportsUnanswered => '一个星期没有人确认收到';

  @override
  String get reportsUnansweredText => '这台手机不再送了。群主和管理员可能很久没有打开 U社。';

  @override
  String get reportsMinorsOperators => '也可以告诉运营者';

  @override
  String get reportsMinorsOperatorsText =>
      '这份举报只交给群主和管理员。伤害未成年人的事，服务器的运营者也该知道：他们能关闭社群，也能暂停账号。';

  @override
  String get reportsAsks => '有人没有收到，要你看一下';

  @override
  String get reportsGoesTo => '交给谁';

  @override
  String get reportsSent => '已送出，还没有确认收到';

  @override
  String get reportsHasIt => '手机收到了';

  @override
  String get reportsHeldBack => '没有交给对方';

  @override
  String reportsHeldBackFrom(String name) {
    return '没有交给“$name”';
  }

  @override
  String get reportsIdentityChanged =>
      '对方的加密身份和这台手机记着的不一样。可能是换了手机，或者重新设置了加密，也可能有人在冒充。先想办法问清楚，你确认以后才会交给对方。';

  @override
  String get reportsIdentityLost =>
      '你和对方私聊过，可是这台手机不记得对方当时的身份，比如聊天是从服务器恢复的。先想办法问清楚，你确认以后才会交给对方。';

  @override
  String get reportsIdentityNotSetUp => '对方还没有设置好加密，收不了举报。对方设好以后，这台手机会自己送过去。';

  @override
  String get reportsIdentityUpdating => '对方正在更换密钥，一般几秒钟就好。之后这台手机会自己送过去。';

  @override
  String get reportsIdentityUnproven =>
      '对方还拿不出身份证明，可能是对方的 App 还没有联网补上。补上以后，这台手机会自己送过去。当面扫对方手机上的二维码核对也可以。';

  @override
  String get reportsIdentityWarning =>
      '服务器给出的身份证明不对，有人可能在冒充对方。当面扫对方手机上的二维码，核对通过以后才会交给对方。';

  @override
  String get reportsConfirmText => '确认以后，这份举报会交给现在的这个身份。还没有问过，就先不要确认。';

  @override
  String get reportsChangedAgain => '刚才对方的身份又变了，举报还没有交给对方。问清楚以后再确认一次。';

  @override
  String get reportsConfirmLater => '现在还不能确认，过一会儿再试。';

  @override
  String get reportsForget => '删除这份举报';

  @override
  String get reportsForgetSure => '删除这份举报？';

  @override
  String get reportsForgetText => '只从这台手机上删除，已经收到的人那里还有。';

  @override
  String get reportsForgetPending => '这台手机不再送它。已经收到的人那里还有。';

  @override
  String get reportsForgotten => '已删除';

  @override
  String get reportsReceived => '收到的举报';

  @override
  String get reportsReceivedText => '成员举报的人和消息';

  @override
  String reportsToDo(int count) {
    return '$count 份举报没有处理';
  }

  @override
  String get reportsOpen => '没有处理';

  @override
  String get reportsDone => '处理完了';

  @override
  String get reportsReceivedNone => '没有举报';

  @override
  String get reportsReceivedNoneText => '成员举报别人或者消息以后，会列在这里，留 30 天。';

  @override
  String reportsBy(String name) {
    return '“$name”举报的';
  }

  @override
  String reportsReasonWith(String reason, String comment) {
    return '$reason：$comment';
  }

  @override
  String get reportsReported => '被举报的';

  @override
  String get reportsReporter => '举报人';

  @override
  String get reportsDealHere => '点名字打开成员资料，在那里可以禁言、移出或者拉黑。';

  @override
  String get reportsLeft => '已离开';

  @override
  String get reportsWhen => '举报时间';

  @override
  String get reportsSeeMessage => '看这条消息';

  @override
  String get reportsSeeFile => '看这个文件';

  @override
  String reportsInChannel(String name) {
    return '在频道“$name”里';
  }

  @override
  String get reportsChannelGone => '消息所在的频道已经删除了';

  @override
  String get reportsReportedFile => '被举报的文件';

  @override
  String get reportsFileGone => '找不到这个文件了';

  @override
  String get reportsFileGoneText => '可能已经删除，或者还没有传到这台手机上。';

  @override
  String get reportsUnconfirmed => '只有举报人这么说';

  @override
  String get reportsUnconfirmedText =>
      '这台手机和服务器上都找不到这条消息，可能已经撤回。有没有这条消息，是谁发的，都只有举报人这么说。';

  @override
  String get reportsMarkDone => '标为处理完';

  @override
  String get reportsMarkedDone => '已标为处理完';

  @override
  String get reportsMarkOpen => '改回没有处理';

  @override
  String get reportsMarkText => '群主和每个管理员都各自收到一份。这个标记只在这台手机上，别人看不到。';

  @override
  String get reportsGone => '这份举报已经不在这里了';

  @override
  String get reportsGoneText => '举报留 30 天，之后从这台手机上删除。';

  @override
  String get reportsWhyAsking => '正在问服务器为什么';

  @override
  String get reportsWhyReason => '理由';

  @override
  String get reportsWhyNone => '运营者没有写明，可以去问。';
}
