// SPDX-License-Identifier: AGPL-3.0-only

import '../../generated/usir_error_codes.g.dart';
import '../generated/api/chats.dart';
import '../generated/api/community.dart';
import '../generated/api/conversation.dart';
import '../generated/api/error.dart';
import '../generated/api/reports.dart';
import 'mock_chats.dart';
import 'mock_communities.dart';
import 'mock_community.dart';
import 'mock_directory.dart';
import 'mock_support.dart';

/// The errors of reports that the mocks throw besides those of every module
/// ([MockErrors]) and [MockCommunityErrors].
abstract final class MockReportErrors {
  /// The account's server takes no report of this.
  static const targetInvalid = UsirError(
    kind: ErrorKind.invalidInput,
    code: UsirErrorCodes.governanceTargetInvalid,
    message: 'the server takes no report of this (mock core)',
  );

  /// The account sent as many reports today as its server takes.
  static const tooManyToOperators = UsirError(
    kind: ErrorKind.rateLimited,
    code: 'M_LIMIT_EXCEEDED',
    message: 'too many reports to the operators today (mock core)',
  );

  /// Neither the owner nor an admin is left who could get the report.
  static const noRecipient = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_COMMUNITY_REPORT_NO_RECIPIENT',
    message: 'nobody is left who could get the report (mock core)',
  );

  /// The user sent as many reports in the community today as there can be.
  static const tooMany = UsirError(
    kind: ErrorKind.rateLimited,
    code: 'USIR_COMMUNITY_TOO_MANY_REPORTS',
    message: 'too many reports in this community today (mock core)',
  );

  /// The server has something else in the place of the message [messageId]
  /// than the phone shows, or the phone does not have its key.
  static UsirError messageDiffers(String messageId) => UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_REPORT_MESSAGE_DIFFERS',
    message: 'the server has another message there (mock core)',
    params: ErrorParams(messageId: messageId),
  );
}

/// The reports in a [MockCommunity]: those that the user sent to the owner
/// and the admins, and those that came in while the user is one of them.
///
/// Tests play the phones of the others: [confirm] is one that has got a
/// report of the user's, and [receive] one that sends a report here. While
/// [online] is off, the user's reports wait on this phone;
/// [MockCommunity.identityProblems] holds them back from single people, in
/// an open community as well. Nothing happens here by itself: a report is
/// not sent again, [giveUp] ends the week in which that happens, and none
/// goes off a list for its age.
class MockCommunityReports {
  MockCommunityReports(
    this._community, {
    required this._clock,
    required this._asksAbout,
  });

  /// How many reports in one community the user can send within a day.
  static const perDay = 20;

  /// The longest comment, in characters.
  static const maxCommentLength = 1000;

  static const _day = Duration(days: 1);

  final MockCommunity _community;
  final int Function() _clock;

  /// Told when the app can ask the user about somebody's identity.
  final void Function(String userId, UsirError problem) _asksAbout;

  final _sent = MockValue<List<SentReport>>(const []);
  final _received = MockDiffList<ReceivedReport, ReceivedReportListDiff>(
    const [],
    reset: (items) => ReceivedReportListDiff.reset(items: items),
    insert: (index, item) =>
        ReceivedReportListDiff.insert(index: index, item: item),
    update: (index, item) =>
        ReceivedReportListDiff.update(index: index, item: item),
    remove: (index) => ReceivedReportListDiff.remove(index: index),
  );
  bool _online = true;
  int _lastId = 0;

  /// The reports that the user sent, the latest first.
  List<SentReport> get sent => _sent.value;

  /// The reports that came in, the latest first.
  List<ReceivedReport> get received => _received.items;

  /// What [Community.sentReports] streams.
  Stream<List<SentReport>> sentStream() => _sent.stream();

  /// What [Community.receivedReports] streams.
  Stream<List<ReceivedReportListDiff>> receivedStream() => _received.stream();

  /// Whether reports go out. Those that waited do once this is on again.
  bool get online => _online;
  set online(bool online) {
    _online = online;
    if (online) {
      _deliver((_, delivery) => delivery is ReportDelivery_Waiting);
    }
  }

  // What tests do.

  /// The app of [userId] confirms that it has the report [reportId].
  void confirm(String reportId, String userId) {
    final handle = _community.handleOf(userId);
    _changeSent(reportId, (report) {
      if (!report.recipients.any((r) => r.person.handle == handle)) {
        throw StateError('$reportId does not go to $userId');
      }
      return _copySent(
        report,
        state: SentReportState.arrived,
        recipients: [
          for (final recipient in report.recipients)
            recipient.person.handle == handle
                ? ReportRecipient(
                    person: recipient.person,
                    delivery: const ReportDelivery.arrived(),
                  )
                : recipient,
        ],
      );
    });
  }

  /// A week is over in which no app confirmed the report [reportId].
  void giveUp(String reportId) => _changeSent(reportId, (report) {
    if (report.state != SentReportState.pending) {
      throw StateError('$reportId does not wait for an answer');
    }
    return _copySent(report, state: SentReportState.unanswered);
  });

  /// A report of the member [reporter] comes in, sent at [sentAtMs] or just
  /// now. The people in it are named by their handles, as everywhere. With
  /// [claimedSender] the message in it is not here: only the reporter says
  /// that it was, and that this member sent it. Gives its ID.
  String receive({
    required String reporter,
    required ReportTarget target,
    ReportReason reason = ReportReason.spam,
    String? comment,
    int? sentAtMs,
    String? claimedSender,
  }) {
    if (!_getsReports) {
      throw StateError('only the owner and the admins get reports');
    }
    final now = _clock();
    final id = _nextId();
    _received.insertAt(
      0,
      ReceivedReport(
        reportId: id,
        reporter: _person(reporter),
        reported: claimedSender == null
            ? _reportedBy(target)
            : _person(claimedSender),
        message: _messageOf(target),
        unconfirmed: claimedSender != null,
        reason: reason,
        comment: comment,
        sentAtMs: sentAtMs ?? now,
        receivedAtMs: now,
        done: false,
      ),
    );
    return id;
  }

  // What [MockCommunity] does.

  /// The people or the user's role changed: every report names its people as
  /// they are now, and is no longer for somebody who is not the owner or an
  /// admin any more, unless they have it. Whoever is neither has none.
  void refresh() {
    if (_sent.value.isNotEmpty) {
      final now = [
        for (final report in _sent.value)
          _copySent(
            report,
            reported: (_again(report.reported),),
            recipients: [
              for (final ReportRecipient(:person, :delivery)
                  in report.recipients)
                if (delivery is ReportDelivery_Sent ||
                    delivery is ReportDelivery_Arrived ||
                    _runsIt.any((member) => member.handle == person.handle))
                  ReportRecipient(person: _again(person)!, delivery: delivery),
            ],
          ),
      ];
      if (!_same(now, _sent.value)) _sent.value = now;
    }
    _received.become([
      if (_getsReports)
        for (final report in _received.items) _withPeople(report),
    ], (report) => report.reportId);
  }

  /// See [Community.reportRecipients].
  List<ReportPerson> recipientsOf(ReportTarget target) {
    if (!_community.current.actions.contains(CommunityAction.report)) {
      throw MockCommunityErrors.forbidden;
    }
    _check(target);
    final reported = _reportedBy(target)?.handle;
    return [
      for (final member in _runsIt)
        if (member.userId != _community.userId && member.handle != reported)
          _person(member.handle),
    ];
  }

  /// See [Community.report].
  SentReport send(ReportTarget target, ReportReason reason, String? comment) {
    final recipients = recipientsOf(target);
    final text = comment?.trim() ?? '';
    if (text.runes.length > maxCommentLength) throw MockErrors.invalidInput;
    if (recipients.isEmpty) throw MockReportErrors.noRecipient;
    final now = _clock();
    final today = _sent.value.where(
      (report) => now - report.sentAtMs < _day.inMilliseconds,
    );
    if (today.length >= perDay) throw MockReportErrors.tooMany;
    final report = SentReport(
      reportId: _nextId(),
      reported: _reportedBy(target),
      message: _messageOf(target),
      reason: reason,
      comment: text.isEmpty ? null : text,
      sentAtMs: now,
      state: SentReportState.pending,
      recipients: [
        for (final person in recipients)
          ReportRecipient(person: person, delivery: _deliveryTo(person)),
      ],
    );
    _sent.value = [report, ..._sent.value];
    return report;
  }

  /// See [Community.dismissReport].
  void dismiss(String reportId) {
    if (!_sent.value.any((report) => report.reportId == reportId)) return;
    _sent.value = [
      for (final report in _sent.value)
        if (report.reportId != reportId) report,
    ];
  }

  /// What was held back from [userId], if anything was, goes out: the user is
  /// sure of them now.
  void sendHeldBack(String userId) {
    final handle = _community.handleOf(userId);
    _deliver(
      (person, delivery) =>
          person.handle == handle && delivery is ReportDelivery_HeldBack,
    );
  }

  /// See [Community.setReportDone].
  void setDone(String reportId, {required bool done}) {
    final index = _received.indexWhere((r) => r.reportId == reportId);
    if (index < 0) throw MockErrors.notFound;
    final report = _received.items[index];
    if (report.done == done) return;
    _received.updateAt(index, _copyReceived(report, done: done));
  }

  /// The owner, then the admins. Somebody invited is none of them yet,
  /// whatever the role says.
  Iterable<MemberEntry> get _runsIt => [
    for (final role in const [CommunityRole.owner, CommunityRole.admin])
      for (final member in _community.memberList)
        if (member.role == role && !member.invited) member,
  ];

  bool get _getsReports =>
      _community.current.state is CommunityState_Member &&
      _community.current.role != CommunityRole.member;

  /// Fails unless [target] is there and not the user's own.
  void _check(ReportTarget target) {
    switch (target) {
      case ReportTarget_Member(:final handle):
        final member = _community.memberOrGone(handle);
        if (member == null) throw MockErrors.notFound;
        if (member.userId == _community.userId) throw MockErrors.invalidInput;
      case ReportTarget_Message(:final message):
        final shown = _community.messageIn(message);
        if (shown == null) throw MockErrors.notFound;
        if (shown.outgoing) throw MockErrors.invalidInput;
    }
  }

  /// Who is reported with [target]; `null` when nobody vouches for who sent
  /// the message.
  ReportPerson? _reportedBy(ReportTarget target) {
    switch (target) {
      case ReportTarget_Member(:final handle):
        return _person(handle);
      case ReportTarget_Message(:final message):
        final sender = _community.messageIn(message)?.sender;
        if (sender == null) return null;
        final known = _community.memberOrGone(sender.memberId);
        if (known != null) return _person(known.handle);
        return ReportPerson(
          handle: sender.memberId,
          displayName: sender.name,
          avatar: sender.avatar,
        );
    }
  }

  static ChannelMessage? _messageOf(ReportTarget target) => switch (target) {
    ReportTarget_Member() => null,
    ReportTarget_Message(:final message) => message,
  };

  /// The member with [handle] as a report names them, also of those who
  /// left.
  ReportPerson _person(String handle) {
    final member = _community.memberOrGone(handle);
    if (member == null) throw MockErrors.notFound;
    final here = _community.memberList.any(
      (other) => other.handle == handle && !other.invited,
    );
    return ReportPerson(
      handle: handle,
      userId: _community.current.role == CommunityRole.member
          ? null
          : member.userId,
      displayName: member.displayName,
      avatar: member.avatar,
      role: here ? member.role : null,
    );
  }

  /// [person] as they are now; somebody that the mock knows only from a
  /// message stays as they are.
  ReportPerson? _again(ReportPerson? person) =>
      person == null || _community.memberOrGone(person.handle) == null
      ? person
      : _person(person.handle);

  /// How far a report gets to [person] now.
  ReportDelivery _deliveryTo(ReportPerson person) {
    final userId = _community.memberOrGone(person.handle)?.userId;
    final problem = _community.identityProblems[userId];
    if (problem != null) {
      _asksAbout(userId!, problem);
      return ReportDelivery.heldBack(error: problem);
    }
    return online
        ? const ReportDelivery.sent()
        : const ReportDelivery.waiting();
  }

  /// Every report goes out to those for whom [which] is true.
  void _deliver(bool Function(ReportPerson, ReportDelivery) which) {
    final now = [
      for (final report in _sent.value)
        _copySent(
          report,
          recipients: [
            for (final recipient in report.recipients)
              which(recipient.person, recipient.delivery)
                  ? ReportRecipient(
                      person: recipient.person,
                      delivery: _deliveryTo(recipient.person),
                    )
                  : recipient,
          ],
        ),
    ];
    if (!_same(now, _sent.value)) _sent.value = now;
  }

  void _changeSent(String reportId, SentReport Function(SentReport) change) {
    if (!_sent.value.any((report) => report.reportId == reportId)) {
      throw MockErrors.notFound;
    }
    _sent.value = [
      for (final report in _sent.value)
        report.reportId == reportId ? change(report) : report,
    ];
  }

  String _nextId() => 'mock-report-${++_lastId}';

  /// [report] with its people as they are now, or the same object when they
  /// did not change.
  ReceivedReport _withPeople(ReceivedReport report) {
    final now = _copyReceived(
      report,
      reporter: _again(report.reporter),
      reported: (_again(report.reported),),
    );
    return now == report ? report : now;
  }

  static bool _same(List<SentReport> a, List<SentReport> b) =>
      a.length == b.length &&
      a.indexed.every((entry) => _sameReport(entry.$2, b[entry.$1]));

  /// The generated classes compare lists by identity.
  static bool _sameReport(SentReport a, SentReport b) =>
      a.state == b.state &&
      a.reported == b.reported &&
      a.recipients.length == b.recipients.length &&
      a.recipients.indexed.every((entry) => entry.$2 == b.recipients[entry.$1]);

  static SentReport _copySent(
    SentReport report, {
    (ReportPerson?,)? reported,
    SentReportState? state,
    List<ReportRecipient>? recipients,
  }) => SentReport(
    reportId: report.reportId,
    reported: reported == null ? report.reported : reported.$1,
    message: report.message,
    reason: report.reason,
    comment: report.comment,
    sentAtMs: report.sentAtMs,
    state: state ?? report.state,
    recipients: recipients ?? report.recipients,
  );

  static ReceivedReport _copyReceived(
    ReceivedReport report, {
    ReportPerson? reporter,
    (ReportPerson?,)? reported,
    bool? done,
  }) => ReceivedReport(
    reportId: report.reportId,
    reporter: reporter ?? report.reporter,
    reported: reported == null ? report.reported : reported.$1,
    message: report.message,
    unconfirmed: report.unconfirmed,
    reason: report.reason,
    comment: report.comment,
    sentAtMs: report.sentAtMs,
    receivedAtMs: report.receivedAtMs,
    done: done ?? report.done,
  );
}

/// The mock of [ReportsApi], on fake data in memory. WP6 adds a fake here
/// for every function it gives the Rust object.
///
/// Its server takes a report of every community that [communities] or
/// [directory] knows, and of every chat of [chats]; [taken] is what it has.
/// The messages have to be in the conversations of the other mocks. The
/// server verifies each of them unless [checks] says something else, or it
/// was taken back. Its operator does nothing until [decide].
class MockReportsApi with MockOpaque implements ReportsApi {
  MockReportsApi({
    MockCommunitiesApi? communities,
    MockDirectoryApi? directory,
    MockChatsApi? chats,
    int Function()? clock,
  }) : communities = communities ?? MockCommunitiesApi(),
       directory = directory ?? MockDirectoryApi(),
       chats = chats ?? MockChatsApi(),
       _clock = clock ?? _wallClock;

  /// How many messages can go with a report.
  static const maxMessages = 20;

  /// The longest comment, in characters.
  static const maxCommentLength = MockCommunityReports.maxCommentLength;

  /// The host of the directory.
  static const directoryServer = 'directory.usir.test';

  final int Function() _clock;

  static int _wallClock() => DateTime.now().millisecondsSinceEpoch;

  /// The communities of the account, and those it finds by a link;
  /// `MockUsirApp` puts its own here, and so for the next two.
  MockCommunitiesApi communities;

  /// The directory: whatever it lists is reported to it as well.
  MockDirectoryApi directory;

  /// The private chats.
  MockChatsApi chats;

  /// The servers of the other accounts, by chat, where the list of chats does
  /// not say who it is.
  final Map<String, String> peerServers = {};

  /// The servers that the account's server does not deal with: they get
  /// nothing.
  final Set<String> blockedServers = {};

  /// What the server answers to everything, for example [MockErrors.offline]
  /// or [MockReportErrors.tooManyToOperators]; `null` takes reports.
  UsirError? error;

  /// What becomes of single messages, by ID, where the server does not
  /// verify them.
  final Map<String, EvidenceResult> checks = {};

  /// The messages that the server has in another form than the phone, by ID:
  /// a report with one of them fails.
  final Set<String> differing = {};

  /// The reports that the server took, the latest last.
  final List<OperatorReport> taken = [];

  /// What [handedIn] gives, the newest first: the reports in [taken], and
  /// whatever a test puts here. The server never forgets one by itself.
  final List<HandedInReport> own = [];

  /// Whether the server tells what came of the reports. An old one does not.
  bool tells = true;

  /// The user has got the first page of [handedIn]: `MockUsirApp` takes the
  /// notice about it away.
  void Function() onSeen = () {};

  /// How many of [own] go on a page.
  int pageSize = 50;

  /// The operator of the account's server decides about the report
  /// [reportId], or takes it up once more: then [outcome] is `null`.
  void decide(String reportId, OperatorOutcome? outcome) {
    final index = own.indexWhere((report) => report.reportId == reportId);
    if (index < 0) throw StateError('there is no report $reportId');
    final report = own[index];
    own[index] = HandedInReport(
      reportId: report.reportId,
      subject: report.subject,
      reason: report.reason,
      atMs: report.atMs,
      recipients: report.recipients,
      decision: outcome == null
          ? null
          : OperatorDecision(outcome: outcome, atMs: _clock()),
    );
  }

  @override
  Future<List<OperatorRecipient>> recipients({
    required OperatorReportTarget target,
    required bool forward,
  }) async {
    if (error case final error?) throw error;
    _requirePeer(target);
    return _recipients(target, forward: forward);
  }

  @override
  Future<OperatorReceipt> submit({required OperatorReport report}) async {
    final messages = switch (report.target) {
      OperatorReportTarget_Community(:final communityId, :final messages) => [
        for (final message in messages)
          communities.community(communityId)?.messageIn(message),
      ],
      OperatorReportTarget_Chat(:final chatId, :final messageIds) => [
        for (final id in messageIds) chats.conversations[chatId]?.message(id),
      ],
    };
    final noteOf = switch (report.target) {
      OperatorReportTarget_Chat(:final chatId, note: true) => chatId,
      _ => null,
    };
    if ((report.comment?.trim().runes.length ?? 0) > maxCommentLength ||
        messages.length + (noteOf == null ? 0 : 1) > maxMessages) {
      throw MockErrors.invalidInput;
    }
    _requirePeer(report.target);
    if (noteOf != null) {
      final chat = _chat(noteOf);
      if (chat.request?.note == null) throw MockErrors.notFound;
      if (chat.state != ChatState.incoming) throw MockErrors.invalidInput;
    }
    final evidence = [
      for (final message in messages)
        if (message == null)
          throw MockErrors.notFound
        else if (message.outgoing)
          throw MockErrors.invalidInput
        else if (differing.contains(message.messageId))
          throw MockReportErrors.messageDiffers(message.messageId)
        else
          EvidenceCheck(
            messageId: message.messageId,
            result:
                checks[message.messageId] ??
                (message.content is MessageContent_Recalled
                    ? EvidenceResult.failed
                    : EvidenceResult.verified),
          ),
    ];
    if (error case final error?) throw error;
    final recipients = _recipients(report.target, forward: report.forward);
    taken.add(report);
    final reportId = 'mock-operator-report-${taken.length}';
    own.insert(
      0,
      HandedInReport(
        reportId: reportId,
        subject: switch (report.target) {
          OperatorReportTarget_Community(:final communityId) =>
            HandedInSubject.community(
              communityId: communityId,
              serverName: _community(communityId).$2,
            ),
          OperatorReportTarget_Chat(:final chatId) => HandedInSubject.chat(
            chatId: chatId,
          ),
        },
        reason: report.reason,
        atMs: _clock(),
        recipients: recipients,
      ),
    );
    return OperatorReceipt(
      reportId: reportId,
      recipients: recipients,
      messages: evidence,
    );
  }

  @override
  Future<HandedInPage?> handedIn({String? cursor}) async {
    if (error case final error?) throw error;
    if (!tells) return null;
    if (cursor == null) onSeen();
    final start = cursor == null ? 0 : int.parse(cursor);
    final end = start + pageSize;
    return HandedInPage(
      items: [
        for (final report in own.skip(start).take(pageSize)) _asKnown(report),
      ],
      nextCursor: end < own.length ? '$end' : null,
    );
  }

  /// [report] without its chat where the phone does not have that any more.
  HandedInReport _asKnown(HandedInReport report) => switch (report.subject) {
    HandedInSubject_Chat(:final chatId)
        when !chats.chats.any((chat) => chat.chatId == chatId) =>
      HandedInReport(
        reportId: report.reportId,
        subject: const HandedInSubject.chat(),
        reason: report.reason,
        atMs: report.atMs,
        recipients: report.recipients,
        decision: report.decision,
      ),
    _ => report,
  };

  /// Nobody can be reported in a private chat before the user has said which
  /// account it is with.
  void _requirePeer(OperatorReportTarget target) {
    if (target case OperatorReportTarget_Chat(:final chatId)
        when _chat(chatId).alerts.contains(ChatAlert.peerChoiceNeeded)) {
      throw MockChatErrors.identityUnconfirmed;
    }
  }

  List<OperatorRecipient> _recipients(
    OperatorReportTarget target, {
    required bool forward,
  }) {
    final (kind, server, listed) = switch (target) {
      OperatorReportTarget_Community(:final communityId) => _community(
        communityId,
      ),
      OperatorReportTarget_Chat(:final chatId) => (
        OperatorKind.peerServer,
        _peerServer(chatId),
        false,
      ),
    };
    final own = communities.serverName;
    return [
      OperatorRecipient(kind: OperatorKind.ownServer, serverName: own),
      if (forward && server != own && !blockedServers.contains(server))
        OperatorRecipient(kind: kind, serverName: server),
      if (listed)
        const OperatorRecipient(
          kind: OperatorKind.directory,
          serverName: directoryServer,
        ),
    ];
  }

  /// The server of a community, and whether it is in the directory.
  (OperatorKind, String, bool) _community(String id) {
    final view = communities.community(id)?.current;
    final card = directory.cards.where((c) => c.communityId == id).firstOrNull;
    final server =
        view?.serverName ??
        communities.previews[id]?.serverName ??
        card?.serverName;
    if (server == null) throw MockReportErrors.targetInvalid;
    return (
      OperatorKind.communityServer,
      server,
      view?.settings?.listing?.listed ?? card != null,
    );
  }

  ChatSummary _chat(String chatId) => chats.chats.firstWhere(
    (chat) => chat.chatId == chatId,
    orElse: () => throw MockErrors.notFound,
  );

  String _peerServer(String chatId) {
    final peer = _chat(chatId).peerUserId;
    return peerServers[chatId] ??
        (peer == null
            ? communities.serverName
            : peer.substring(peer.indexOf(':') + 1));
  }
}
