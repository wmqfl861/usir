// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import '../../generated/usir_constants.g.dart';
import '../../generated/usir_error_codes.g.dart';
import '../generated/api/community.dart';
import '../generated/api/conversation.dart';
import '../generated/api/error.dart';
import '../generated/api/reports.dart';
import '../generated/api/task.dart';
import 'mock_conversation.dart';
import 'mock_reports.dart';
import 'mock_support.dart';
import 'mock_task.dart';

/// The errors of communities that the mocks throw besides those of every
/// module ([MockErrors]): Matrix's and the server's codes, and those of the
/// core's community engine (`core/usir-community/src/codes.rs`).
abstract final class MockCommunityErrors {
  /// The account may not do this in the community.
  static const forbidden = UsirError(
    kind: ErrorKind.forbidden,
    code: 'M_FORBIDDEN',
    message: 'the account may not do this in the community (mock core)',
  );

  /// No such community, or the server does not know it.
  static const notFound = UsirError(
    kind: ErrorKind.notFound,
    code: UsirErrorCodes.communityNotFound,
    message: 'no such community (mock core)',
  );

  /// The community was dissolved.
  static const dissolved = UsirError(
    kind: ErrorKind.notFound,
    code: UsirErrorCodes.communityDissolved,
    message: 'the community was dissolved (mock core)',
  );

  /// The community's server cannot be reached.
  static const remoteUnreachable = UsirError(
    kind: ErrorKind.unavailable,
    code: UsirErrorCodes.communityRemoteUnreachable,
    message: "the community's server cannot be reached (mock core)",
  );

  /// A server does not deal with the community or with the other server.
  static UsirError blocked(CommunityBlock block) => UsirError(
    kind: ErrorKind.forbidden,
    code: switch (block) {
      CommunityBlock.communityHere => UsirErrorCodes.governanceCommunityBlocked,
      CommunityBlock.serverHere ||
      CommunityBlock.serverThere => UsirErrorCodes.governanceServerBlocked,
    },
    message: 'a server does not deal with the other side (mock core)',
  );

  /// Over a limit of the server, which does not say more; [overLimit] does.
  static const limitExceeded = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.communityLimitExceeded,
    message: 'over a limit of the server (mock core)',
  );

  /// Over the server's limit called [limit] ([ErrorParams.limit]), of which
  /// there can be [max].
  static UsirError overLimit(String limit, int max) => UsirError(
    kind: limitExceeded.kind,
    code: limitExceeded.code,
    message: limitExceeded.message,
    params: ErrorParams(limit: limit, max: max),
  );

  /// The server does not take such a change, for example an encrypted
  /// community becoming open.
  static const unsupportedChange = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.communityUnsupportedChange,
    message: 'the server does not take this change (mock core)',
  );

  /// The account's daily budget of system files is spent: the server
  /// refuses the key bundle of an invitation.
  static const budgetSpent = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'M_TOO_LARGE',
    message: 'the daily budget of system files is spent (mock core)',
  );

  /// The file is no picture that the core library knows.
  static const pictureUnsupported = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_COMMUNITY_PICTURE_UNSUPPORTED',
    message: 'the file is no picture (mock core)',
  );

  /// As many announcements are pinned as there can be.
  static const tooManyPinned = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_COMMUNITY_TOO_MANY_PINNED',
    message: 'too many announcements are pinned (mock core)',
  );

  /// A file has no room ([UsirError.params]): [scope] says whose space is
  /// used up, `community`, `member` or `account`.
  static UsirError noFileSpace({
    required String scope,
    required int limitBytes,
    required int usedBytes,
  }) => UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.mediaQuotaExceeded,
    message: 'no space left for files (mock core)',
    params: ErrorParams(
      scope: scope,
      limitBytes: limitBytes,
      usedBytes: usedBytes,
    ),
  );

  /// The account to invite is a member already.
  static const alreadyMember = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_COMMUNITY_ALREADY_MEMBER',
    message: 'already a member (mock core)',
  );

  /// The account to invite is banned from the community.
  static const banned = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_COMMUNITY_BANNED',
    message: 'banned from the community (mock core)',
  );

  /// The account's encryption identity is another one than before; the
  /// user can confirm it ([Community.confirmIdentity]).
  static const identityChanged = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_COMMUNITY_IDENTITY_CHANGED',
    message: "the account's encryption identity changed (mock core)",
  );

  /// The device lost who its private chat with the account was with; the
  /// user can confirm the account's encryption identity
  /// ([Community.confirmIdentity]).
  static const identityNoRecord = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_COMMUNITY_IDENTITY_NO_RECORD',
    message: 'nothing to compare the encryption identity with (mock core)',
  );

  /// The account has no encryption identity yet.
  static const identityNotSetUp = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_COMMUNITY_IDENTITY_NOT_SET_UP',
    message: 'the account has no encryption identity (mock core)',
  );

  /// A key identity that seems to be renewing its encryption identity.
  static const identityUpdating = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_COMMUNITY_IDENTITY_UPDATING',
    message: 'the account renews its encryption identity (mock core)',
  );

  /// A key identity that has not declared its encryption identity.
  static const identityUnproven = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_COMMUNITY_IDENTITY_UNPROVEN',
    message: 'nothing proves the encryption identity (mock core)',
  );

  /// A key identity whose encryption identity fails its check.
  static const identityWarning = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_COMMUNITY_IDENTITY_WARNING',
    message: 'the encryption identity fails its check (mock core)',
  );
}

/// A list that a mock streams as the core does: the whole list first, then
/// batches of changes, with the list's own change type `D` made by
/// [reset], [insert], [update] and [remove].
class MockDiffList<T, D> {
  MockDiffList(
    Iterable<T> items, {
    required this.reset,
    required this.insert,
    required this.update,
    required this.remove,
  }) : _items = [...items];

  /// Makes the change "the whole list".
  final D Function(List<T> items) reset;

  /// Makes the change "`item` goes in at `index`".
  final D Function(int index, T item) insert;

  /// Makes the change "the item at `index` becomes `item`".
  final D Function(int index, T item) update;

  /// Makes the change "the item at `index` goes away".
  final D Function(int index) remove;

  final List<T> _items;
  final _changes = StreamController<List<D>>.broadcast(sync: true);
  bool _hidden = false;

  /// The list as it is now.
  List<T> get items => List.unmodifiable(_items);

  /// Whether the user may not see the list: the streams show an empty one.
  bool get hidden => _hidden;
  set hidden(bool hidden) {
    if (hidden == _hidden) return;
    _hidden = hidden;
    _changes.add([_whole]);
  }

  D get _whole => reset(_hidden ? const [] : items);

  void _tell(List<D> batch) {
    if (!_hidden) _changes.add(batch);
  }

  /// A new stream: the whole list, then the changes.
  Stream<List<D>> stream() => Stream<List<D>>.multi((listener) {
    listener.add([_whole]);
    final changes = _changes.stream.listen(listener.add);
    listener.onCancel = changes.cancel;
  });

  /// Where the first item that [test] accepts is; -1 if none.
  int indexWhere(bool Function(T item) test) => _items.indexWhere(test);

  /// Puts [item] in at [index].
  void insertAt(int index, T item) {
    _items.insert(index, item);
    _tell([insert(index, item)]);
  }

  /// Replaces the item at [index].
  void updateAt(int index, T item) {
    _items[index] = item;
    _tell([update(index, item)]);
  }

  /// Takes the item at [index] out.
  void removeAt(int index) {
    _items.removeAt(index);
    _tell([remove(index)]);
  }

  /// Makes the list [items], with the changes that lead there in one batch.
  /// [key] tells which items are the same one.
  void become(List<T> items, Object Function(T item) key) {
    final batch = <D>[];
    final stay = {for (final item in items) key(item)};
    for (var index = _items.length - 1; index >= 0; index--) {
      if (stay.contains(key(_items[index]))) continue;
      _items.removeAt(index);
      batch.add(remove(index));
    }
    for (final (index, item) in items.indexed) {
      final from = _items.indexWhere((old) => key(old) == key(item), index);
      if (from == index) {
        if (identical(_items[index], item)) continue;
        _items[index] = item;
        batch.add(update(index, item));
        continue;
      }
      if (from >= 0) {
        _items.removeAt(from);
        batch.add(remove(from));
      }
      _items.insert(index, item);
      batch.add(insert(index, item));
    }
    if (batch.isNotEmpty) _tell(batch);
  }

  /// Puts [item], new or replacing the one at [from], where [before] sorts
  /// it: in place as one update, or moved as a removal and an insertion in
  /// one batch.
  void place(T item, {int? from, required bool Function(T a, T b) before}) {
    final batch = <D>[];
    if (from != null) _items.removeAt(from);
    var index = 0;
    while (index < _items.length && !before(item, _items[index])) {
      index++;
    }
    _items.insert(index, item);
    if (from == null) {
      batch.add(insert(index, item));
    } else if (from == index) {
      batch.add(update(index, item));
    } else {
      batch
        ..add(remove(from))
        ..add(insert(index, item));
    }
    _tell(batch);
  }
}

/// The mock of [InviteTask], which [MockCommunity] starts. The invitations
/// go out on their own, or one by one as the test says while
/// [MockCommunity.holdInvites] is set.
class MockInviteTask with MockOpaque implements InviteTask {
  MockInviteTask._({required this._held});

  final _task = MockTaskHandle();
  final _cancelled = Completer<void>();
  List<InviteBatch> _batches = const [];
  bool _held;
  Completer<void>? _next;
  TaskProgress? _told;
  int _done = 0;
  int _total = 0;

  /// Whether the app asked the task to stop.
  bool get cancelRequested => _cancelled.isCompleted;

  /// Whether the task has ended.
  bool get ended => _task.ended;

  /// Lets the next invitation go out.
  void sendNext() {
    final next = _next;
    if (next == null || next.isCompleted) {
      throw StateError('no invitation waits to go out');
    }
    next.complete();
  }

  /// Lets every other invitation go out without waiting.
  void sendAll() {
    _held = false;
    final next = _next;
    if (next != null && !next.isCompleted) next.complete();
  }

  /// The server asks to wait before the invitation that waits to go out.
  void rateLimit() => _tell('rate_limited');

  @override
  Stream<TaskProgress> progress() => _task.progress();

  @override
  Future<void> cancel() async {
    if (!ended && !cancelRequested) _cancelled.complete();
  }

  @override
  Future<List<InviteBatch>> wait() async {
    await _task.wait();
    return _batches;
  }

  /// Runs [invitations] once [turn] comes, unless the task is cancelled
  /// before.
  Future<void> _run(
    Future<void> turn,
    Future<List<InviteBatch>> Function() invitations,
  ) async {
    try {
      await Future.any([turn, _cancelled.future]);
      _throwIfCancelled();
      _batches = await invitations();
      _task.finish();
    } on UsirError catch (error) {
      _task.finish(error);
    }
  }

  void _throwIfCancelled() {
    if (cancelRequested) throw MockErrors.cancelled;
  }

  /// Tells the listeners how far the task is, when that changed.
  void _tell(String stage) {
    final progress = TaskProgress(
      done: BigInt.from(_done),
      total: BigInt.from(_total),
      stage: stage,
    );
    if (progress == _told) return;
    _told = progress;
    _task.report(progress);
  }

  /// Waits until the next invitation may go out.
  Future<void> _ready(String stage) async {
    _throwIfCancelled();
    _tell(stage);
    if (!_held) return;
    final next = _next = Completer<void>();
    await Future.any([next.future, _cancelled.future]);
    _throwIfCancelled();
    // After a rate limit it goes on.
    _tell(stage);
  }

  /// The invitation went out.
  void _sent(String stage) {
    _done++;
    _tell(stage);
  }
}

/// The mock of [Community], on fake data in memory. WP6 adds a fake here
/// for every function it gives the Rust object.
///
/// Tests set the view with [current] and seed the member list, the
/// applications and the waiting list, with the account IDs of every
/// member; [stopInvitesAt] makes batches of channel invitations stop at a
/// channel, [approvalError] fails approvals and invitations before that,
/// [identityProblems] says for whom the check of who they are does not
/// pass, and [holdInvites] lets the test send the invitations one by one
/// through [inviteTasks]. Tests play the server with [memberInvited],
/// [memberJoined], [updateMember], [memberLeft], [receiveApplication],
/// [withdrawApplication] and [addWaiting]. Approved applicants accept at
/// once unless [approvedAccept] is off; other invited accounts join when the
/// test says so. Nothing here completes invitations on its own.
///
/// Changes of the community take effect at once, by the bounds that C1
/// gives. [changeError] makes the server refuse them; while
/// [confirmsChanges] is off it says nothing, and they wait until the test
/// calls [applyUnconfirmed] or [rejectUnconfirmed].
///
/// The group files and the pinned announcements are messages of the
/// conversations in [channels]: tests put the conversation of a channel
/// there before the app opens it, or open it and let messages come in.
/// [olderFiles], [fileSpaceLimit] and [setOtherFiles] say the rest about the
/// files, and [pinned] is what the owner and admins pinned.
///
/// The reports to the owner and admins are in [reports], with what tests do
/// with them.
class MockCommunity with MockOpaque implements Community {
  MockCommunity(
    CommunityView view, {
    this.userId = '@me:usir.test',
    List<MemberEntry> members = const [],
    List<JoinApplication> applications = const [],
    List<WaitingMember> waiting = const [],
    List<BannedAccount> banned = const [],
    int Function()? clock,
  }) : _view = MockValue(_byState(view)),
       _dissolvesAtMs = view.dissolvesAtMs,
       _clock = clock ?? _wallClock,
       _applications = MockDiffList(
         applications,
         reset: (items) => ApplicationListDiff.reset(items: items),
         insert: (index, item) =>
             ApplicationListDiff.insert(index: index, item: item),
         update: (index, item) =>
             ApplicationListDiff.update(index: index, item: item),
         remove: (index) => ApplicationListDiff.remove(index: index),
       ),
       _waitingAll = [...waiting],
       _waiting = MockDiffList(
         // The user's own entry is not shown to the user.
         waiting.where((w) => w.userId != userId),
         reset: (items) => WaitingListDiff.reset(items: items),
         insert: (index, item) =>
             WaitingListDiff.insert(index: index, item: item),
         update: (index, item) =>
             WaitingListDiff.update(index: index, item: item),
         remove: (index) => WaitingListDiff.remove(index: index),
       ),
       _banned = MockDiffList(
         banned,
         reset: (items) => BannedListDiff.reset(items: items),
         insert: (index, item) =>
             BannedListDiff.insert(index: index, item: item),
         update: (index, item) =>
             BannedListDiff.update(index: index, item: item),
         remove: (index) => BannedListDiff.remove(index: index),
       ) {
    // The list shows account IDs only to the owner and admins.
    _members = MockDiffList(
      members,
      reset: (items) =>
          MemberListDiff.reset(items: [for (final item in items) _seen(item)]),
      insert: (index, item) =>
          MemberListDiff.insert(index: index, item: _seen(item)),
      update: (index, item) =>
          MemberListDiff.update(index: index, item: _seen(item)),
      remove: (index) => MemberListDiff.remove(index: index),
    );
    _showLists();
    // The view counts the members waiting from the start.
    _countChanged();
  }

  /// The longest name of a community or channel, in characters.
  static const maxNameLength = 64;

  /// The longest description of a community, in characters.
  static const maxDescriptionLength = 1000;

  /// The longest join question, and the longest reason of a removal or a
  /// ban, in characters.
  static const maxTextLength = 500;

  /// The channels the server allows a community, a `limit` of its
  /// `ServerInfo`.
  static const maxChannels = 30;

  /// The retention the server allows, in days, and its default: the
  /// `retention` of the server's `ServerInfo`, which C1 does not hand the
  /// app yet.
  static const retentionDays = (min: 7, max: 365, byDefault: 90);

  /// The account that looks at the community.
  final String userId;

  /// The batches of channel invitations stop at this channel, by key, with
  /// this error; `null` lets them finish.
  (String, UsirError)? stopInvitesAt;

  /// Approving an application, or inviting an account, fails with this at
  /// the invitation into the community, which leaves an application waiting:
  /// for example [MockCommunityErrors.limitExceeded] once the community is
  /// full.
  UsirError? approvalError;

  /// What the check of who an account is ends with, by account, before it is
  /// invited into an encrypted community and before a report goes to it; for
  /// those not in here it passes. [MockCommunityErrors.identityChanged] and
  /// [MockCommunityErrors.identityNoRecord] go once the app confirms the
  /// identity, any other one when the test takes it out.
  final Map<String, UsirError> identityProblems = {};

  /// What confirming an identity fails with, for example
  /// [MockCommunityErrors.identityChanged] when it changed once more since;
  /// `null` confirms it.
  UsirError? confirmError;

  /// Whether approved applicants accept at once. Otherwise they stay
  /// invited until the test calls [memberJoined].
  bool approvedAccept = true;

  /// The invitations of the tasks started from now on wait for the test,
  /// which sends them with [MockInviteTask.sendNext].
  bool holdInvites = false;

  /// The tasks started so far, the latest last.
  final List<MockInviteTask> inviteTasks = [];

  /// What a server refuses the next changes, removals, bans, nicknames and
  /// pictures with, for example [MockCommunityErrors.limitExceeded]; `null`
  /// takes them.
  UsirError? changeError;

  /// The files that are no pictures for [setAvatar] and for a
  /// [CommunityChange_Picture].
  final Set<String> unsupportedPictures = {};

  /// Whether the community's server confirms changes. While it does not,
  /// they give [ChangeEffect.unconfirmed] and wait in [unconfirmed].
  bool confirmsChanges = true;

  /// The changes the community's server has not confirmed, the oldest
  /// first.
  final List<CommunityChange> unconfirmed = [];

  /// What the directory makes of the listing, as [listingStatus] says;
  /// `null` for a directory that takes whatever is listed at once.
  ListingStatus? directoryAnswer;

  /// What [listingStatus] fails with, for example
  /// [MockDirectoryApi.unavailable] on a server without a directory; `null`
  /// answers.
  UsirError? listingStatusError;

  /// What [closing] fails with; `null` answers.
  UsirError? closingError;

  /// Whether the community's server is new enough to tell the owner why its
  /// operator closes the community: [closing] says `null` otherwise.
  bool tellsWhyItCloses = true;

  /// The reports to the owner and admins: those that the user sent, and
  /// those that the user got.
  late final reports = MockCommunityReports(
    this,
    clock: _clock,
    asksAbout: _ask,
  );

  /// Ends once the tasks started so far have.
  Future<void> _lastTask = Future.value();

  /// The accounts whose identity the app was asked to confirm, and those it
  /// confirmed.
  final Set<String> _asked = {};
  final Set<String> _confirmed = {};

  /// What an account that was invited and has not joined yet still waits
  /// for: the reconciler lists it once it joins.
  final Map<String, WaitingMember> _unsent = {};

  /// The conversations of the channels opened so far, by key.
  final Map<String, MockConversation> channels = {};

  /// Called after every change of the view, by [MockCommunitiesApi] to
  /// keep its list current.
  void Function(MockCommunity community)? onViewChanged;

  final MockValue<CommunityView> _view;
  int? _dissolvesAtMs;
  CommunityClosing? _closing;

  /// When the listing last changed; `null` if it has not since the start.
  int? _listingChangedAtMs;
  final int Function() _clock;
  late final MockDiffList<MemberEntry, MemberListDiff> _members;
  final MockDiffList<JoinApplication, ApplicationListDiff> _applications;

  /// The reconciler's waiting list, the user's own entry included, and
  /// what [waiting] streams: the same without it.
  final List<WaitingMember> _waitingAll;
  final MockDiffList<WaitingMember, WaitingListDiff> _waiting;
  final MockDiffList<BannedAccount, BannedListDiff> _banned;
  int _lastHandle = 0;
  int _lastChannel = 0;

  /// The kinds of channels that the app asked for a list of.
  final Set<ChannelKind> _listed = {};
  final _files = MockDiffList<MessageView, GroupFileListDiff>(
    const [],
    reset: (items) => GroupFileListDiff.reset(items: items),
    insert: (index, item) => GroupFileListDiff.insert(index: index, item: item),
    update: (index, item) => GroupFileListDiff.update(index: index, item: item),
    remove: (index) => GroupFileListDiff.remove(index: index),
  );
  late final _filesState = MockValue(_filesStateNow);
  OlderFiles _olderFiles = const OlderFiles.complete();
  int? _fileSpaceLimit = 2 * 1024 * 1024 * 1024;
  final Map<String, int> _otherFiles = {};
  final _pinned = MockValue<List<MessageView>>(const []);
  List<String> _pinnedIds = const [];

  /// Those who left, by handle: their files stay.
  final Map<String, MemberEntry> _gone = {};

  /// What the member list calls the user without a nickname: the name of
  /// the global profile.
  String? _globalName;

  /// The picture of the global profile, which the member list has while the
  /// user has none in the community.
  String? _globalAvatar;
  int _lastPicture = 0;

  static int _wallClock() => DateTime.now().millisecondsSinceEpoch;

  /// The community.
  String get id => _view.value.communityId;

  /// The view as the app sees it now. Setting it tells every listener, and
  /// shows or hides the lists that only the owner and admins see.
  CommunityView get current => _view.value;
  set current(CommunityView view) {
    if (view.state is CommunityState_Member) {
      _dissolvesAtMs = view.dissolvesAtMs;
    }
    _view.value = _byState(view);
    _showLists();
    if (current.mute case final mute?) {
      for (final channel in channels.values) {
        if (channel.current.mute != mute) channel.showMute(mute);
      }
    }
    // The server may have created the channel only now.
    if (_listed.isNotEmpty) _showMessages();
    reports.refresh();
    onViewChanged?.call(this);
  }

  void _showLists() {
    _applications.hidden = !_may(CommunityAction.reviewApplications);
    _waiting.hidden = !_may(CommunityAction.completeInvites) || !_encrypted;
    _banned.hidden = !_may(CommunityAction.manageBans);
  }

  /// The member list as the mock holds it, with every account ID; the
  /// stream of [members] leaves them out unless the user is the owner or
  /// an admin.
  List<MemberEntry> get memberList => _members.items;

  /// The applications as they are now.
  List<JoinApplication> get applicationList => _applications.items;

  /// The reconciler's waiting list as it is now, the user's own entry
  /// included; the stream of [waiting] leaves that out.
  List<WaitingMember> get waitingList => List.unmodifiable(_waitingAll);

  /// The banned accounts as they are now, the latest ban first.
  List<BannedAccount> get bannedList => _banned.items;

  bool _may(CommunityAction action) => current.actions.contains(action);

  /// [entry] as the user sees it: their own entry marked, and account IDs
  /// only for the owner and admins.
  MemberEntry _seen(MemberEntry entry) => MemberEntry(
    handle: entry.handle,
    userId: current.role != CommunityRole.member ? entry.userId : null,
    isMe: entry.userId == null ? entry.isMe : entry.userId == userId,
    invited: entry.invited,
    displayName: entry.displayName,
    avatar: entry.avatar,
    role: entry.role,
    mutedUntilMs: entry.mutedUntilMs,
    actions: entry.actions,
  );

  bool get _encrypted =>
      current.joinMode != null && current.joinMode != JoinMode.open;

  @override
  Stream<CommunityView> view() => _view.stream();

  @override
  Stream<List<MemberListDiff>> members() => _members.stream();

  @override
  Stream<List<ApplicationListDiff>> applications() => _applications.stream();

  @override
  Stream<List<WaitingListDiff>> waiting() => _waiting.stream();

  /// Starts a task; one runs at a time, in the order they started.
  MockInviteTask _start(
    Future<List<InviteBatch>> Function(MockInviteTask task) invitations,
  ) {
    final task = MockInviteTask._(held: holdInvites);
    inviteTasks.add(task);
    final turn = _lastTask;
    _lastTask = Future.wait([turn, task._run(turn, () => invitations(task))]);
    return task;
  }

  @override
  Future<InviteTask> approveApplication({required String userId}) async =>
      _start((task) => _approve(task, userId));

  Future<List<InviteBatch>> _approve(MockInviteTask task, String user) async {
    if (!_may(CommunityAction.reviewApplications)) {
      throw MockCommunityErrors.forbidden;
    }
    if (!_applied(user)) throw MockErrors.notFound;
    _checkIdentity(user);
    final order = _approvalOrder();
    task._total = 1 + order.length;
    await task._ready('space');
    // Withdrawn while the test held the invitation back.
    if (!_applied(user)) throw MockErrors.notFound;
    return _letIn(task, user, order);
  }

  @override
  Future<InviteTask> invite({required String userId}) async =>
      _start((task) => _invite(task, userId));

  Future<List<InviteBatch>> _invite(MockInviteTask task, String user) async {
    if (!_may(CommunityAction.invite)) throw MockCommunityErrors.forbidden;
    final entry = _entry(user);
    if (entry != null && !entry.invited) {
      throw MockCommunityErrors.alreadyMember;
    }
    if (_banned.items.any((b) => b.userId == user)) {
      throw MockCommunityErrors.banned;
    }
    _checkIdentity(user);
    final order = _encrypted ? _approvalOrder() : const <String>[];
    task._total = 1 + order.length;
    if (entry != null) {
      // Invited already: only what is missing goes out.
      final missing = _unsent[user]?.channels ?? const <String>[];
      task._done = order.length - missing.length;
      task._sent('space');
      return _sendRest(task, user, missing);
    }
    await task._ready('space');
    return _letIn(task, user, order);
  }

  /// Whether an application of [user] waits.
  bool _applied(String user) =>
      _applications.items.any((a) => a.userId == user);

  /// Invites [user] into the community, then into the channels [order]. An
  /// applicant accepts at once unless [approvedAccept] is off.
  Future<List<InviteBatch>> _letIn(
    MockInviteTask task,
    String user,
    List<String> order,
  ) async {
    if (approvalError case final error?) throw error;
    final index = _applications.indexWhere((a) => a.userId == user);
    final applied = index >= 0;
    final name = applied ? _applications.items[index].displayName : null;
    if (applied) _applications.removeAt(index);
    _enter(user, name, invited: !applied || !approvedAccept);
    if (applied) _countChanged(applications: current.applications - 1);
    task._sent('space');
    return _sendRest(task, user, order);
  }

  /// Invites [user] into the channels [keys]. What does not go out waits on
  /// the reconciler's list once the account has joined; this device goes on
  /// with it on its own, unless the app cancelled the task or the account's
  /// identity changed.
  Future<List<InviteBatch>> _sendRest(
    MockInviteTask task,
    String user,
    List<String> keys,
  ) async {
    final (batch, rest) = await _sendInvites(task, user, keys);
    _unsent.remove(user);
    final entry = _entry(user);
    if (rest.isNotEmpty && entry != null) {
      final left = _left(batch, rest, entry.displayName, _clock());
      if (entry.invited) {
        _unsent[user] = left;
      } else {
        addWaiting(left);
      }
    }
    if (_cancelledIn(batch)) throw MockErrors.cancelled;
    return [batch];
  }

  /// The entry on the waiting list for the channels [rest] that [batch]
  /// left open.
  static WaitingMember _left(
    InviteBatch batch,
    List<String> rest,
    String? name,
    int sinceMs,
  ) => WaitingMember(
    userId: batch.userId,
    displayName: name,
    sinceMs: sinceMs,
    channels: rest,
    continuedHere: !_cancelledIn(batch) && !_identityChangedIn(batch),
    identityChanged: _identityChangedIn(batch),
  );

  /// Fails as the core does when the check of who [user] is does not pass.
  void _checkIdentity(String user) {
    if (!_encrypted) return;
    final stopped = [..._waitingAll, ..._unsent.values].any(
      (w) =>
          w.userId == user && w.identityChanged && !_confirmed.contains(user),
    );
    final problem =
        identityProblems[user] ??
        (stopped ? MockCommunityErrors.identityChanged : null);
    if (problem == null) return;
    _ask(user, problem);
    throw problem;
  }

  /// The app asks about [problem], if the user can answer it.
  void _ask(String user, UsirError problem) {
    if (problem == MockCommunityErrors.identityChanged ||
        problem == MockCommunityErrors.identityNoRecord) {
      _asked.add(user);
    }
  }

  @override
  Future<void> confirmIdentity({required String userId}) async {
    if (!_asked.contains(userId)) throw MockErrors.notFound;
    final error = confirmError;
    // Another identity again has to be asked about first; after any other
    // error the user can confirm once more.
    if (error == null || error == MockCommunityErrors.identityChanged) {
      _asked.remove(userId);
    }
    if (error != null) throw error;
    identityProblems.remove(userId);
    _confirmed.add(userId);
    reports.sendHeldBack(userId);
  }

  @override
  Future<void> rejectApplication({
    required String userId,
    String? reason,
  }) async {
    if (!_may(CommunityAction.reviewApplications)) {
      throw MockCommunityErrors.forbidden;
    }
    final index = _applications.indexWhere((a) => a.userId == userId);
    if (index < 0) throw MockErrors.notFound;
    _applications.removeAt(index);
    _countChanged(applications: current.applications - 1);
  }

  @override
  Future<InviteTask> completeInvites({required List<String> userIds}) async =>
      _start((task) => _complete(task, userIds));

  Future<List<InviteBatch>> _complete(
    MockInviteTask task,
    List<String> users,
  ) async {
    if (!_may(CommunityAction.completeInvites)) {
      throw MockCommunityErrors.forbidden;
    }
    final chosen = [
      if (_encrypted)
        for (final entry in _waitingAll)
          if (entry.userId != userId &&
              users.contains(entry.userId) &&
              entry.channels.isNotEmpty)
            entry,
    ];
    task._total = chosen.fold(0, (sum, entry) => sum + entry.channels.length);
    final out = <InviteBatch>[];
    for (final entry in chosen) {
      task._throwIfCancelled();
      try {
        _checkIdentity(entry.userId);
      } on UsirError catch (error) {
        // Nothing for this one, and on to the next.
        final at = InviteStop(channel: entry.channels.first, error: error);
        out.add(
          InviteBatch(userId: entry.userId, invited: const [], stopped: at),
        );
        task._done += entry.channels.length;
        task._tell('channels');
        continue;
      }
      final (batch, rest) = await _sendInvites(
        task,
        entry.userId,
        entry.channels,
      );
      out.add(batch);
      // This device goes on with the rest on its own from now on.
      _replaceWaiting(
        entry.userId,
        rest.isEmpty
            ? null
            : _left(batch, rest, entry.displayName, entry.sinceMs),
      );
      _countChanged();
      if (_cancelledIn(batch)) throw MockErrors.cancelled;
      final stopped = batch.stopped;
      if (stopped != null && _stopsEveryone(stopped.error)) break;
    }
    return out;
  }

  /// Whether the app cancelled the task in the middle of [batch].
  static bool _cancelledIn(InviteBatch batch) =>
      batch.stopped?.error.kind == ErrorKind.cancelled;

  /// Whether [batch] stopped because the account's identity changed.
  static bool _identityChangedIn(InviteBatch batch) =>
      batch.stopped?.error == MockCommunityErrors.identityChanged;

  @override
  Future<ChangeEffect> change({required CommunityChange change}) async {
    _check(change);
    final part = _partOf(change);
    final builds = unconfirmed.any((earlier) => _partOf(earlier) == part);
    if (!builds && _inEffect(change)) return ChangeEffect.applied;
    if (changeError case final error?) throw error;
    _settle(part);
    if (!unconfirmed.contains(change)) unconfirmed.add(change);
    if (!confirmsChanges) return ChangeEffect.unconfirmed;
    applyUnconfirmed();
    return ChangeEffect.applied;
  }

  @override
  Future<ListingStatus> listingStatus() async {
    if (current.role != CommunityRole.owner) {
      throw MockCommunityErrors.forbidden;
    }
    if (listingStatusError case final error?) throw error;
    if (directoryAnswer case final answer?) return answer;
    final isThere =
        current.state is CommunityState_Member && _dissolvesAtMs == null;
    final listed = isThere && (_settings.listing?.listed ?? false);
    return ListingStatus(
      state: listed
          ? const ListingState.taken()
          : const ListingState.notListed(),
      sinceMs: listed ? _listingChangedAtMs : null,
      answeredAtMs: _listingChangedAtMs,
    );
  }

  @override
  Future<CommunityClosing?> closing() async {
    if (closingError case final error?) throw error;
    return tellsWhyItCloses && current.role == CommunityRole.owner
        ? _closing
        : null;
  }

  /// The community's server applies the changes that wait for it, in order,
  /// but for those that an earlier one ruled out.
  void applyUnconfirmed() {
    final changes = [...unconfirmed];
    unconfirmed.clear();
    for (final change in changes) {
      try {
        _check(change);
      } on UsirError {
        continue;
      }
      _apply(change);
    }
  }

  /// The community's server rejects the changes that wait for it: the view
  /// says so.
  void rejectUnconfirmed(RejectReason reason) {
    final parts = {for (final change in unconfirmed) ?_partOf(change)};
    unconfirmed.clear();
    parts.forEach(_settle);
    current = copyView(
      current,
      hints: [
        ...current.hints,
        for (final part in parts)
          CommunityHint.changeRejected(about: part, reason: reason),
      ],
    );
  }

  @override
  Future<void> setNickname({String? nickname}) async {
    final name = nickname?.trim();
    if (name != null && !_fits(name, 1, maxNameLength)) {
      throw MockErrors.invalidInput;
    }
    _need(CommunityAction.setCommunityProfile);
    if (changeError case final error?) throw error;
    final entry = _entry(userId);
    if (current.nickname == null) _globalName = entry?.displayName;
    current = copyView(current, nickname: () => name);
    if (entry == null) return;
    updateMember(copyMember(entry, displayName: () => name ?? _globalName));
  }

  @override
  Future<void> setAvatar({String? path}) async {
    _need(CommunityAction.setCommunityProfile);
    final picture = _picture(path);
    if (changeError case final error?) throw error;
    final entry = _entry(userId);
    if (current.ownAvatar == null) _globalAvatar = entry?.avatar;
    current = copyView(current, ownAvatar: () => picture);
    if (entry == null) return;
    updateMember(copyMember(entry, avatar: () => picture ?? _globalAvatar));
  }

  /// The address of the picture in the file [path] once it is uploaded.
  String? _picture(String? path) {
    if (path == null) return null;
    if (unsupportedPictures.contains(path)) {
      throw MockCommunityErrors.pictureUnsupported;
    }
    return 'mxc://${current.serverName}/mock-picture-${++_lastPicture}';
  }

  // Reports to the owner and admins.

  @override
  Future<List<ReportPerson>> reportRecipients({
    required ReportTarget target,
  }) async => reports.recipientsOf(target);

  @override
  Future<SentReport> report({
    required ReportTarget target,
    required ReportReason reason,
    String? comment,
  }) async => reports.send(target, reason, comment);

  @override
  Stream<List<SentReport>> sentReports() => reports.sentStream();

  @override
  Future<void> dismissReport({required String reportId}) async =>
      reports.dismiss(reportId);

  @override
  Future<void> confirmRecipient({required String handle}) async {
    final user = memberOrGone(handle)?.userId;
    if (user == null) throw MockErrors.notFound;
    await confirmIdentity(userId: user);
  }

  @override
  Stream<List<ReceivedReportListDiff>> receivedReports() =>
      reports.receivedStream();

  @override
  Future<void> setReportDone({
    required String reportId,
    required bool done,
  }) async => reports.setDone(reportId, done: done);

  @override
  Future<void> removeMember({required String userId, String? reason}) async {
    _needOn(MemberAction.remove, userId);
    _checkReason(reason);
    if (changeError case final error?) throw error;
    _takeOut(userId);
  }

  @override
  Future<void> ban({required String userId, String? reason}) async {
    _needOn(MemberAction.ban, userId);
    _checkReason(reason);
    if (changeError case final error?) throw error;
    final applied = _applications.items.where((a) => a.userId == userId);
    final name =
        _entry(userId)?.displayName ?? applied.firstOrNull?.displayName;
    _takeOut(userId);
    final given = reason?.trim() ?? '';
    _banned.insertAt(
      0,
      BannedAccount(
        userId: userId,
        displayName: name,
        bannedAtMs: _clock(),
        reason: given.isEmpty ? null : given,
        bannedBy: this.userId,
      ),
    );
  }

  @override
  Future<void> unban({required String userId}) async {
    _need(CommunityAction.manageBans);
    final index = _banned.indexWhere((b) => b.userId == userId);
    if (index < 0) throw MockErrors.notFound;
    if (changeError case final error?) throw error;
    _banned.removeAt(index);
  }

  @override
  Stream<List<BannedListDiff>> banned() => _banned.stream();

  /// Fails as the core does for a change that the user may not make, that
  /// is out of bounds or that no server takes.
  void _check(CommunityChange change) {
    switch (change) {
      case CommunityChange_Name() ||
          CommunityChange_Description() ||
          CommunityChange_Picture():
        _need(CommunityAction.editProfile);
      case CommunityChange_JoinMode():
        _need(CommunityAction.changeJoinMode);
      case CommunityChange_Retention():
        _need(CommunityAction.changeRetention);
      case CommunityChange_HistoryVisible():
        _need(CommunityAction.changeHistoryVisibility);
      case CommunityChange_FileUploaders():
        _need(CommunityAction.changeFileUploaders);
      case CommunityChange_AddChannel() ||
          CommunityChange_RenameChannel() ||
          CommunityChange_MoveChannel() ||
          CommunityChange_RemoveChannel():
        _need(CommunityAction.manageChannels);
      case CommunityChange_MakeAdmin(:final userId):
        _needOn(MemberAction.makeAdmin, userId);
      case CommunityChange_RevokeAdmin(:final userId):
        _needOn(MemberAction.revokeAdmin, userId);
      case CommunityChange_TransferTo(:final userId):
        _needOn(MemberAction.transferTo, userId);
      case CommunityChange_Mute(:final userId):
        _needOn(MemberAction.mute, userId);
      case CommunityChange_Unmute(:final userId):
        _needOn(MemberAction.unmute, userId);
      case CommunityChange_MuteAll():
        _need(CommunityAction.muteAll);
      case CommunityChange_List() || CommunityChange_Unlist():
        _need(CommunityAction.editListing);
      case CommunityChange_JoinQuestion():
        _need(CommunityAction.editJoinQuestion);
      case CommunityChange_Dissolve():
        _need(CommunityAction.dissolve);
    }
    final fits = switch (change) {
      CommunityChange_Name(:final name) ||
      CommunityChange_AddChannel(:final name) ||
      CommunityChange_RenameChannel(
        :final name,
      ) => _fits(name, 1, maxNameLength),
      CommunityChange_Description(:final description) => _fits(
        description ?? '',
        0,
        maxDescriptionLength,
      ),
      CommunityChange_JoinQuestion(question: final question?) => _fits(
        question,
        1,
        maxTextLength,
      ),
      CommunityChange_Mute(:final untilMs) => untilMs > _clock(),
      CommunityChange_List(:final category, :final tags, :final lang) =>
        RegExp(r'^[a-z][a-z0-9_]{0,31}$').hasMatch(category) &&
            tags.isNotEmpty &&
            tags.length <= 5 &&
            tags.every((tag) => _fits(tag, 1, 32)) &&
            {for (final tag in tags) tag.trim()}.length == tags.length &&
            RegExp(r'^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$').hasMatch(lang) &&
            lang.length <= 35,
      _ => true,
    };
    if (!fits) throw MockErrors.invalidInput;
    switch (change) {
      case CommunityChange_Picture(:final path)
          when unsupportedPictures.contains(path):
        throw MockCommunityErrors.pictureUnsupported;
      case CommunityChange_JoinMode(:final joinMode):
        if (_encrypted && joinMode == JoinMode.open) {
          throw MockCommunityErrors.unsupportedChange;
        }
      case CommunityChange_Retention(:final days):
        if (days < retentionDays.min || days > retentionDays.max) {
          throw MockCommunityErrors.overLimit(
            'retention_days',
            retentionDays.max,
          );
        }
      case CommunityChange_AddChannel():
        if (current.channels.length >= maxChannels) {
          throw MockCommunityErrors.overLimit('channels', maxChannels);
        }
      case CommunityChange_RenameChannel(:final key) ||
          CommunityChange_MoveChannel(:final key):
        _channel(key);
      case CommunityChange_RemoveChannel(:final key):
        if (_channel(key).kind != ChannelKind.chat) {
          throw MockCommunityErrors.unsupportedChange;
        }
      default:
    }
  }

  void _need(CommunityAction action) {
    if (!_may(action)) throw MockCommunityErrors.forbidden;
  }

  /// Fails unless the user may do [action] to the account [user] now. An
  /// account that is not in the community can only be banned.
  void _needOn(MemberAction action, String user) {
    final entry = _entry(user);
    final offered = _actionsOn(
      user,
      entry?.role ?? CommunityRole.member,
      invited: entry?.invited ?? false,
    ).contains(action);
    if (entry == null) {
      final banned = _banned.items.any((b) => b.userId == user);
      if (offered && action == MemberAction.ban && !banned) return;
      throw MockErrors.notFound;
    }
    if (!offered) throw MockCommunityErrors.forbidden;
  }

  static bool _fits(String text, int min, int max) {
    final length = text.trim().runes.length;
    return length >= min && length <= max;
  }

  static void _checkReason(String? reason) {
    if (!_fits(reason ?? '', 0, maxTextLength)) throw MockErrors.invalidInput;
  }

  MemberEntry? _entry(String user) {
    final index = _members.indexWhere((m) => m.userId == user);
    return index < 0 ? null : _members.items[index];
  }

  bool _sameServer(String user) => user.endsWith(':${current.serverName}');

  ChannelView _channel(String key) => current.channels.firstWhere(
    (c) => c.key == key,
    orElse: () => throw MockErrors.notFound,
  );

  CommunitySettings get _settings => current.settings ?? defaultSettings;

  bool get _mutedAll => current.hints.contains(const CommunityHint.mutedAll());

  /// Whether the community is that way already.
  bool _inEffect(CommunityChange change) => switch (change) {
    CommunityChange_Name(:final name) => current.name == name.trim(),
    CommunityChange_Description(:final description) =>
      (current.description ?? '') == (description ?? '').trim(),
    CommunityChange_Picture(:final path) =>
      path == null && current.avatar == null,
    CommunityChange_JoinMode(:final joinMode) => current.joinMode == joinMode,
    CommunityChange_Retention(:final days) => _settings.retentionDays == days,
    CommunityChange_HistoryVisible(:final visible) =>
      _settings.historyVisible == visible,
    CommunityChange_FileUploaders(:final uploaders) =>
      _settings.fileUploaders == uploaders,
    CommunityChange_RenameChannel(:final key, :final name) =>
      _channel(key).name == name.trim(),
    CommunityChange_MoveChannel(:final key, :final position) =>
      current.channels.indexOf(_channel(key)) ==
          position.clamp(0, current.channels.length - 1),
    CommunityChange_Unmute(:final userId) =>
      _entry(userId)?.mutedUntilMs == null,
    CommunityChange_MuteAll(:final muted) => _mutedAll == muted,
    CommunityChange_List(:final category, :final tags, :final lang) =>
      switch (_settings.listing) {
        final now? =>
          now.listed &&
              now.category == category &&
              now.lang == lang &&
              now.tags.join('\n') ==
                  [for (final t in tags) t.trim()].join('\n'),
        null => false,
      },
    CommunityChange_Unlist() => !(_settings.listing?.listed ?? false),
    CommunityChange_JoinQuestion(:final question) =>
      _settings.joinQuestion == question?.trim(),
    CommunityChange_AddChannel() ||
    CommunityChange_RemoveChannel() ||
    CommunityChange_MakeAdmin() ||
    CommunityChange_RevokeAdmin() ||
    CommunityChange_TransferTo() ||
    CommunityChange_Mute() ||
    CommunityChange_Dissolve() => false,
  };

  /// What the community's server may reject; `null` for the name, the
  /// description and the picture, which are in effect with the account's own
  /// server.
  static CommunityPart? _partOf(CommunityChange change) => switch (change) {
    CommunityChange_Name() ||
    CommunityChange_Description() ||
    CommunityChange_Picture() => null,
    CommunityChange_JoinMode() ||
    CommunityChange_Retention() ||
    CommunityChange_HistoryVisible() ||
    CommunityChange_FileUploaders() ||
    CommunityChange_TransferTo() => CommunityPart.settings,
    CommunityChange_AddChannel() ||
    CommunityChange_RenameChannel() ||
    CommunityChange_MoveChannel() ||
    CommunityChange_RemoveChannel() => CommunityPart.channels,
    CommunityChange_MakeAdmin() ||
    CommunityChange_RevokeAdmin() => CommunityPart.admins,
    CommunityChange_Mute() || CommunityChange_Unmute() => CommunityPart.mute,
    CommunityChange_MuteAll() => CommunityPart.muteAll,
    CommunityChange_List() || CommunityChange_Unlist() => CommunityPart.listing,
    CommunityChange_JoinQuestion() => CommunityPart.joinQuestion,
    CommunityChange_Dissolve() => CommunityPart.dissolution,
  };

  /// A new change of [part] ends the hint about the one before.
  void _settle(CommunityPart? part) {
    bool over(CommunityHint hint) =>
        hint is CommunityHint_ChangeRejected && hint.about == part;
    if (!current.hints.any(over)) return;
    current = copyView(
      current,
      hints: [
        for (final hint in current.hints)
          if (!over(hint)) hint,
      ],
    );
  }

  /// [change] is in effect from now on.
  void _apply(CommunityChange change) {
    final view = current;
    final settings = _settings;
    switch (change) {
      case CommunityChange_Name(:final name):
        current = copyView(view, name: name.trim());
      case CommunityChange_Description(:final description):
        final text = description?.trim() ?? '';
        current = copyView(view, description: () => text.isEmpty ? null : text);
      case CommunityChange_Picture(:final path):
        final picture = _picture(path);
        current = copyView(view, avatar: () => picture);
      case CommunityChange_JoinMode(:final joinMode):
        final listing = settings.listing;
        _update(
          joinMode: joinMode,
          settings: joinMode != JoinMode.invite || listing == null
              ? settings
              : copySettings(settings, listing: () => _unlisted(listing)),
        );
      case CommunityChange_Retention(:final days):
        _update(settings: copySettings(settings, retentionDays: days));
      case CommunityChange_HistoryVisible(:final visible):
        _update(settings: copySettings(settings, historyVisible: visible));
      case CommunityChange_FileUploaders(:final uploaders):
        _update(settings: copySettings(settings, fileUploaders: uploaders));
      case CommunityChange_AddChannel(:final name):
        final key = 'mock-channel-${++_lastChannel}';
        _setChannels([
          ...view.channels,
          ChannelView(
            key: key,
            name: name.trim(),
            kind: ChannelKind.chat,
            order: 0,
            roomId: '!$key',
            access: const ChannelAccess.joined(history: HistoryAccess.full()),
            unread: 0,
          ),
        ]);
      case CommunityChange_RenameChannel(:final key, :final name):
        _setChannels([
          for (final c in view.channels)
            c.key == key ? copyChannel(c, name: name.trim()) : c,
        ]);
      case CommunityChange_MoveChannel(:final key, :final position):
        final channel = _channel(key);
        final channels = [...view.channels]..remove(channel);
        channels.insert(position.clamp(0, channels.length), channel);
        _setChannels(channels);
      case CommunityChange_RemoveChannel(:final key):
        _setChannels([
          for (final c in view.channels)
            if (c.key != key) c,
        ]);
      case CommunityChange_MakeAdmin(:final userId):
        _setRole(userId, CommunityRole.admin);
      case CommunityChange_RevokeAdmin(:final userId):
        _setRole(userId, CommunityRole.member);
      case CommunityChange_TransferTo(:final userId):
        _setRole(userId, CommunityRole.owner);
        _setRole(this.userId, CommunityRole.member);
        current = copyView(current, role: CommunityRole.member);
        _update();
        _refreshMembers();
        _countChanged();
      case CommunityChange_Mute(:final userId, :final untilMs):
        updateMember(copyMember(_entry(userId)!, mutedUntilMs: () => untilMs));
      case CommunityChange_Unmute(:final userId):
        updateMember(copyMember(_entry(userId)!, mutedUntilMs: () => null));
      case CommunityChange_MuteAll(:final muted):
        _update(mutedAll: muted);
      case CommunityChange_List(:final category, :final tags, :final lang):
        final listing = DirectoryListing(
          listed: true,
          category: category,
          tags: [for (final tag in tags) tag.trim()],
          lang: lang,
        );
        _listingChangedAtMs = _clock();
        _update(settings: copySettings(settings, listing: () => listing));
      case CommunityChange_Unlist():
        final listing = _unlisted(settings.listing!);
        _listingChangedAtMs = _clock();
        _update(settings: copySettings(settings, listing: () => listing));
      case CommunityChange_JoinQuestion(:final question):
        _update(
          settings: copySettings(
            settings,
            joinQuestion: () => question?.trim(),
          ),
        );
      case CommunityChange_Dissolve():
        out(CommunityState.dissolved(atMs: _clock()));
    }
  }

  /// When the community will be dissolved, while the operator of its server
  /// is closing it; the view says so only to a member.
  int? get dissolvesAtMs => _dissolvesAtMs;

  /// The operator of the community's server closes it, for it to be
  /// dissolved at [dissolvesAtMs]; `null` takes that back. They tell the
  /// owner the [reason] and a [message], see [closing]; once more, they
  /// change what they said. For it to end then, use [out] with
  /// [CommunityState.dissolved].
  void close({
    required int? dissolvesAtMs,
    ReportReason? reason,
    String? message,
  }) {
    _dissolvesAtMs = dissolvesAtMs;
    _closing = dissolvesAtMs == null
        ? null
        : CommunityClosing(
            sinceMs: _closing?.sinceMs ?? _clock(),
            reason: reason,
            message: message,
          );
    if (current.state is! CommunityState_Member) return;
    current = copyView(
      current,
      dissolvesAtMs: () => dissolvesAtMs,
      actions: actionsFor(
        current.role,
        current.joinMode ?? JoinMode.open,
        uploaders: _settings.fileUploaders,
        muted: _mutedAll || current.hints.any((h) => h is CommunityHint_Muted),
        closing: dissolvesAtMs != null,
      ),
    );
    _countChanged(
      applications: _may(CommunityAction.reviewApplications)
          ? _applications.items.length
          : 0,
    );
    _refreshMembers();
  }

  /// The user is out of the community from now on, as [state] says.
  void out(CommunityState state) {
    final view = current;
    if (state is CommunityState_Dissolved) {
      _dissolvesAtMs = null;
      _closing = null;
    }
    current = copyView(
      view,
      state: state,
      sinceMs: switch (state) {
        CommunityState_Dissolved(:final atMs) => () => atMs,
        _ => _clock,
      },
      channels: [
        for (final c in view.channels)
          copyChannel(c, access: const ChannelAccess.notJoined(), unread: 0),
      ],
      unread: 0,
      actions: const [],
      applications: 0,
    );
    _countChanged();
    _refreshMembers();
  }

  static DirectoryListing _unlisted(DirectoryListing listing) =>
      DirectoryListing(
        listed: false,
        category: listing.category,
        tags: listing.tags,
        lang: listing.lang,
      );

  /// The settings change, and with them the hints and what the user may do.
  void _update({
    JoinMode? joinMode,
    CommunitySettings? settings,
    bool? mutedAll,
  }) {
    final mode = joinMode ?? current.joinMode ?? JoinMode.open;
    final now = settings ?? _settings;
    final everyone = mutedAll ?? _mutedAll;
    final actions = actionsFor(
      current.role,
      mode,
      uploaders: now.fileUploaders,
      muted: everyone,
    );
    current = copyView(
      current,
      joinMode: mode,
      settings: now,
      hints: [
        CommunityHint.encryption(encrypted: mode != JoinMode.open),
        CommunityHint.retention(days: now.retentionDays),
        if (!now.historyVisible) const CommunityHint.historyOffForNewMembers(),
        if (everyone) const CommunityHint.mutedAll(),
        for (final hint in current.hints)
          if (hint is! CommunityHint_Encryption &&
              hint is! CommunityHint_Retention &&
              hint is! CommunityHint_HistoryOffForNewMembers &&
              hint is! CommunityHint_MutedAll)
            hint,
      ],
      actions: actions,
      applications: actions.contains(CommunityAction.reviewApplications)
          ? _applications.items.length
          : 0,
    );
  }

  /// The channels are [channels], in this order.
  void _setChannels(List<ChannelView> channels) {
    current = copyView(
      current,
      unread: channels.fold<int>(0, (sum, c) => sum + c.unread),
      channels: [
        for (final (order, c) in channels.indexed) copyChannel(c, order: order),
      ],
    );
  }

  void _setRole(String user, CommunityRole role) {
    final entry = _entry(user);
    if (entry == null) return;
    updateMember(
      copyMember(
        entry,
        role: role,
        // Mutes of admins are void.
        mutedUntilMs: role == CommunityRole.member ? null : () => null,
        actions: _actionsOn(user, role, invited: entry.invited),
      ),
    );
  }

  /// What the user may do to every member changed, and with their role
  /// whether they see the accounts.
  void _refreshMembers() {
    for (final (index, entry) in _members.items.indexed) {
      final user = entry.userId;
      _members.updateAt(
        index,
        copyMember(
          entry,
          actions: user == null
              ? const []
              : _actionsOn(user, entry.role, invited: entry.invited),
        ),
      );
    }
  }

  /// What the user may do to [user] of [role] now: to themselves nothing,
  /// because no role has power over its own, and to nobody while the
  /// community is being closed.
  List<MemberAction> _actionsOn(
    String user,
    CommunityRole role, {
    required bool invited,
  }) => current.state is! CommunityState_Member || current.dissolvesAtMs != null
      ? const []
      : memberActions(
          current.role,
          role,
          sameServer: _sameServer(user),
          invited: invited,
        );

  /// [user] is out of the community, with what waited for them.
  void _takeOut(String user) {
    final member = _members.indexWhere((m) => m.userId == user);
    if (member >= 0) _isGone(member);
    if (_waitingAll.any((w) => w.userId == user)) _replaceWaiting(user, null);
    _unsent.remove(user);
    final application = _applications.indexWhere((a) => a.userId == user);
    if (application >= 0) _applications.removeAt(application);
    _countChanged(
      applications: current.applications - (application >= 0 ? 1 : 0),
    );
  }

  @override
  Future<Conversation> openChannel({required String key}) async {
    final created = current.channels.any(
      (c) => c.key == key && c.roomId != null,
    );
    if (!created) throw MockErrors.notFound;
    final room = current.channels.firstWhere((c) => c.key == key).roomId!;
    return channels.putIfAbsent(key, () => _conversation(room));
  }

  /// The conversation of a channel. Its notifications are those of the
  /// community, wherever the user sets them.
  MockConversation _conversation(String room) {
    final conversation = MockConversation(room);
    if (current.mute case final mute?) conversation.showMute(mute);
    conversation.state().listen((_) {
      final mute = conversation.current.mute;
      if (current.mute == null || current.mute == mute) return;
      current = copyView(current, mute: () => mute);
    });
    return conversation;
  }

  // Group files and pinned announcements.

  /// How many announcements can be pinned.
  static const maxPinned = 10;

  /// How far back the list of group files goes.
  OlderFiles get olderFiles => _olderFiles;
  set olderFiles(OlderFiles older) {
    _olderFiles = older;
    _filesState.value = _filesStateNow;
  }

  /// The file space of the community on the server of the user's account, in
  /// bytes; `null` while that server has not said.
  int? get fileSpaceLimit => _fileSpaceLimit;
  set fileSpaceLimit(int? limit) {
    _fileSpaceLimit = limit;
    _filesState.value = _filesStateNow;
  }

  /// What the member [handle] takes of that space besides the group files:
  /// what they sent in chat channels, in [bytes].
  void setOtherFiles(String handle, int bytes) {
    _otherFiles[handle] = bytes;
    _filesState.value = _filesStateNow;
  }

  /// What [fileUsage] fails with, for example [MockErrors.offline]; `null` to
  /// answer.
  UsirError? fileUsageError;

  /// The IDs of the pinned announcements, the one pinned last first. Setting
  /// them is what another admin did.
  List<String> get pinned => _pinnedIds;
  set pinned(List<String> messageIds) {
    _pinnedIds = List.unmodifiable(messageIds);
    _showMessages();
  }

  @override
  Stream<List<GroupFileListDiff>> groupFiles() {
    _list(ChannelKind.files);
    return _files.stream();
  }

  @override
  Stream<GroupFilesState> groupFilesState() {
    _list(ChannelKind.files);
    return _filesState.stream();
  }

  @override
  Future<List<MemberFileUsage>> fileUsage() async {
    if (!_may(CommunityAction.manageFiles)) throw MockCommunityErrors.forbidden;
    if (fileUsageError case final error?) throw error;
    _list(ChannelKind.files);
    final usage = [
      for (final MapEntry(key: handle, value: bytes) in _fileBytes().entries)
        if (memberOrGone(handle) case final entry? when bytes > 0)
          MemberFileUsage(
            handle: handle,
            userId: entry.userId!,
            displayName: entry.displayName,
            usedBytes: BigInt.from(bytes),
          ),
    ];
    return usage..sort((a, b) => b.usedBytes.compareTo(a.usedBytes));
  }

  @override
  Stream<List<MessageView>> pinnedAnnouncements() {
    _list(ChannelKind.announcement);
    return _pinned.stream();
  }

  @override
  Future<void> pinAnnouncement({required String messageId}) async {
    _checkPinning();
    _list(ChannelKind.announcement);
    final message = _only(ChannelKind.announcement)?.message(messageId);
    if (message == null || !_isThere(message)) throw MockErrors.notFound;
    if (_pinnedIds.contains(messageId)) return;
    if (_pinned.value.length >= maxPinned) {
      throw MockCommunityErrors.tooManyPinned;
    }
    pinned = [messageId, ..._pinnedIds];
  }

  @override
  Future<void> unpinAnnouncement({required String messageId}) async {
    _checkPinning();
    pinned = [..._pinnedIds.where((id) => id != messageId)];
  }

  void _checkPinning() {
    if (!_may(CommunityAction.postAnnouncement)) {
      throw MockCommunityErrors.forbidden;
    }
    if (changeError case final error?) throw error;
  }

  /// The app asks for what the channel of [kind] has.
  void _list(ChannelKind kind) {
    if (_listed.add(kind)) _showMessages();
  }

  /// The conversation of the channel of [kind], of which there is one;
  /// `null` while the server has not created it.
  MockConversation? _only(ChannelKind kind) {
    for (final ChannelView(:key, kind: its, :roomId) in current.channels) {
      if (its != kind || roomId == null) continue;
      return channels.putIfAbsent(key, () => _conversation(roomId))
        ..onChanged = _showMessages;
    }
    return null;
  }

  /// The group files and the pinned announcements become what the channels
  /// have now.
  void _showMessages() {
    if (_listed.contains(ChannelKind.files)) {
      final items = _only(ChannelKind.files)?.items ?? const [];
      final files = [
        for (final item in items.reversed)
          if (item case TimelineItem_Message(:final message)
              when _isFile(message))
            _picked(message),
      ];
      _files.become(files, (file) => file.messageId);
      _filesState.value = _filesStateNow;
    }
    if (_listed.contains(ChannelKind.announcement)) {
      final announcements = _only(ChannelKind.announcement);
      _pinned.value = [
        for (final id in _pinnedIds)
          if (announcements?.message(id) case final message?
              when _isThere(message))
            _picked(message),
      ];
    }
  }

  /// Whether the servers have [message]: it left this phone and was not
  /// taken back or deleted.
  static bool _isThere(MessageView message) =>
      message.content is! MessageContent_Recalled &&
      switch (message.sending) {
        SendState_Sending() ||
        SendState_Waiting() ||
        SendState_AsksForServer() ||
        SendState_Failed() => false,
        SendState_Sent() ||
        SendState_Delivered() ||
        SendState_NotReceived() ||
        SendState_NotRecalled() ||
        null => true,
      };

  /// Whether [message] is in the list of files: one that brings a file, one
  /// of which nobody can tell, or what is left of an own one that the operator
  /// deleted.
  static bool _isFile(MessageView message) => switch (message.content) {
    MessageContent_File() ||
    MessageContent_Image() ||
    MessageContent_Voice() ||
    MessageContent_Unreadable() => true,
    MessageContent_Unvouched(:final text) => text == null,
    MessageContent_Recalled(:final by) =>
      message.outgoing && by == RecalledBy.operator_,
    MessageContent_Text() || MessageContent_Unknown() => false,
  };

  /// [message] as the two lists have it, which do not say what it answers.
  static MessageView _picked(MessageView message) => message.quote == null
      ? message
      : MessageView(
          messageId: message.messageId,
          sender: message.sender,
          outgoing: message.outgoing,
          sentAtMs: message.sentAtMs,
          content: message.content,
          mentionsMe: message.mentionsMe,
          unproven: message.unproven,
          deletedByOperator: message.deletedByOperator,
          sending: message.sending,
          path: message.path,
          actions: message.actions,
        );

  GroupFilesState get _filesStateNow => GroupFilesState(
    older: _olderFiles,
    space: switch (_fileSpaceLimit) {
      null => null,
      final limit => FileSpace(
        usedBytes: BigInt.from(_fileBytes().values.fold(0, (a, b) => a + b)),
        limitBytes: BigInt.from(limit),
      ),
    },
  );

  /// What each member takes of the file space, by handle: only those whose
  /// account is on the server of the user's.
  Map<String, int> _fileBytes() {
    final bytes = {..._otherFiles};
    for (final file in _files.items) {
      final size = switch (file.content) {
        MessageContent_File(:final file) ||
        MessageContent_Image(:final file) ||
        MessageContent_Voice(:final file) => file.size?.toInt() ?? 0,
        _ => 0,
      };
      final handle = file.outgoing ? _ownHandle : file.sender?.memberId;
      if (handle == null || file.deletedByOperator || !_isThere(file)) continue;
      bytes.update(handle, (before) => before + size, ifAbsent: () => size);
    }
    final here = userId.substring(userId.indexOf(':'));
    return bytes..removeWhere(
      (handle, _) => !(memberOrGone(handle)?.userId?.endsWith(here) ?? false),
    );
  }

  String? get _ownHandle => _entry(userId)?.handle;

  /// The member with [handle], also of those who left.
  MemberEntry? memberOrGone(String handle) {
    final index = _members.indexWhere((m) => m.handle == handle);
    return index < 0 ? _gone[handle] : _members.items[index];
  }

  /// The handle of the account [user], also of one that left.
  String? handleOf(String user) =>
      (_entry(user) ?? _gone.values.where((m) => m.userId == user).lastOrNull)
          ?.handle;

  /// The message that [message] names, if its channel has it here.
  MessageView? messageIn(ChannelMessage message) =>
      channels[message.channel]?.message(message.messageId);

  @override
  Future<void> setMuted({required bool muted}) async {
    final mentions = _notifications.mentions;
    final mute = MuteState(muted: muted, mentions: mentions);
    current = copyView(current, mute: () => mute);
  }

  @override
  Future<void> setMentionAlerts({required bool enabled}) async {
    final now = _notifications;
    if (now.mentions == null) throw MockErrors.unsupported;
    final mute = MuteState(muted: now.muted, mentions: enabled);
    current = copyView(current, mute: () => mute);
  }

  MuteState get _notifications =>
      current.mute ?? (throw MockCommunityErrors.forbidden);

  /// [view] with what goes with its state: the notifications, the link and
  /// when the community will be dissolved only for a member, and who sent the
  /// invitation only while it stands.
  /// There is a choice about mentions only in an open community, where they
  /// come through until the user turns them off.
  static CommunityView _byState(CommunityView view) {
    final member = view.state is CommunityState_Member;
    final before = view.mute;
    final open = view.joinMode == JoinMode.open;
    final mute = MuteState(
      muted: before?.muted ?? false,
      mentions: open ? before?.mentions ?? true : null,
    );
    return copyView(
      view,
      mute: () => member ? mute : null,
      link: () => member ? view.link ?? linkOf(view) : null,
      dissolvesAtMs: () => member ? view.dissolvesAtMs : null,
      invitedBy: () =>
          view.state is CommunityState_Invited ? view.invitedBy : null,
    );
  }

  /// The link of the community of [view], in the shape of
  /// `contracts/formats/links.md`.
  static String linkOf(CommunityView view) =>
      'https://${UsirConstants.websiteDomain}/c#${view.serverName}/${view.communityId}';

  /// An account joins: its entry goes into the member list by role and
  /// nickname, with what the user may do to it. One who was invited keeps
  /// the handle, and without [name] the nickname; the channel invitations it
  /// did not get wait on the reconciler's list from now on. Gives the
  /// entry's handle.
  String memberJoined(
    String user, {
    String? name,
    CommunityRole role = CommunityRole.member,
  }) {
    final handle = _enter(user, name, role: role, invited: false);
    if (_unsent.remove(user) case final rest?) addWaiting(rest);
    return handle;
  }

  /// An account is invited, by another admin or by the server's operator:
  /// its entry goes after those of the members. Gives the entry's handle.
  String memberInvited(String user, {String? name}) =>
      _enter(user, name, invited: true);

  String _enter(
    String user,
    String? name, {
    CommunityRole role = CommunityRole.member,
    required bool invited,
  }) {
    final index = _members.indexWhere((m) => m.userId == user);
    final known = index < 0 ? null : _members.items[index];
    final entry = MemberEntry(
      handle: known?.handle ?? 'mock-member-${++_lastHandle}',
      userId: user,
      isMe: user == userId,
      invited: invited,
      displayName: name ?? known?.displayName,
      role: role,
      actions: _actionsOn(user, role, invited: invited),
    );
    _members.place(
      entry,
      from: known == null ? null : index,
      before: _memberBefore,
    );
    reports.refresh();
    return entry.handle;
  }

  /// The member with [entry]'s handle changes, for example its nickname or
  /// role; the list moves it where it now sorts.
  void updateMember(MemberEntry entry) {
    final index = _members.indexWhere((m) => m.handle == entry.handle);
    if (index < 0) throw MockErrors.notFound;
    _members.place(entry, from: index, before: _memberBefore);
    reports.refresh();
  }

  /// The member with [handle] leaves the community.
  void memberLeft(String handle) {
    final index = _members.indexWhere((m) => m.handle == handle);
    if (index < 0) throw MockErrors.notFound;
    _isGone(index);
  }

  /// The one at [index] of the member list is no longer in the community.
  void _isGone(int index) {
    final entry = _members.items[index];
    _gone[entry.handle] = entry;
    _members.removeAt(index);
    reports.refresh();
  }

  /// An application arrives, after the older ones.
  void receiveApplication(JoinApplication application) {
    _applications.place(
      application,
      before: (a, b) => (a.appliedAtMs ?? 0) < (b.appliedAtMs ?? 0),
    );
    if (_may(CommunityAction.reviewApplications)) {
      _countChanged(applications: current.applications + 1);
    }
  }

  /// The applicant [user] withdraws the application.
  void withdrawApplication(String user) {
    final index = _applications.indexWhere((a) => a.userId == user);
    if (index < 0) throw MockErrors.notFound;
    _applications.removeAt(index);
    if (_may(CommunityAction.reviewApplications)) {
      _countChanged(applications: current.applications - 1);
    }
  }

  /// The reconciler lists [entry] as waiting, after the others.
  void addWaiting(WaitingMember entry) {
    _addWaiting(entry);
    _countChanged();
  }

  void _addWaiting(WaitingMember entry) {
    _waitingAll.add(entry);
    if (entry.userId != userId) {
      _waiting.insertAt(_waiting.items.length, entry);
    }
  }

  /// Replaces the waiting entry of [user], or with `null` takes it out.
  void _replaceWaiting(String user, WaitingMember? entry) {
    final all = _waitingAll.indexWhere((w) => w.userId == user);
    final shown = _waiting.indexWhere((w) => w.userId == user);
    if (entry == null) {
      _waitingAll.removeAt(all);
      if (shown >= 0) _waiting.removeAt(shown);
    } else {
      _waitingAll[all] = entry;
      if (shown >= 0) _waiting.updateAt(shown, entry);
    }
  }

  /// What stops every later member's batch too, as in the engine: no
  /// network, rate limits not waited out, a spent budget of system files.
  static bool _stopsEveryone(UsirError error) =>
      error.kind == ErrorKind.network ||
      error.kind == ErrorKind.rateLimited ||
      error.code == 'M_TOO_LARGE';

  /// The keys of the channels with a room, in the order invitations go out:
  /// announcements and group files first, then the chat channels.
  List<String> _approvalOrder() {
    final listed = current.channels.where((c) => c.roomId != null).toList()
      ..sort((a, b) {
        final chat = (a.kind == ChannelKind.chat ? 1 : 0).compareTo(
          b.kind == ChannelKind.chat ? 1 : 0,
        );
        if (chat != 0) return chat;
        final order = a.order.compareTo(b.order);
        return order != 0 ? order : a.key.compareTo(b.key);
      });
    return [for (final c in listed) c.key];
  }

  /// Invites [user] into [keys] in order, up to [stopInvitesAt] or until
  /// the app cancels [task]. Gives how it went and the channels left.
  Future<(InviteBatch, List<String>)> _sendInvites(
    MockInviteTask task,
    String user,
    List<String> keys,
  ) async {
    final invited = <String>[];
    InviteStop? stopped;
    for (final key in keys) {
      try {
        await task._ready('channels');
      } on UsirError catch (error) {
        stopped = InviteStop(channel: key, error: error);
        break;
      }
      if (stopInvitesAt case (final at, final error) when at == key) {
        stopped = InviteStop(channel: key, error: error);
        // Another one than what the user may have confirmed before.
        if (error == MockCommunityErrors.identityChanged) {
          _confirmed.remove(user);
        }
        _ask(user, error);
        break;
      }
      invited.add(key);
      task._sent('channels');
    }
    return (
      InviteBatch(userId: user, invited: invited, stopped: stopped),
      keys.sublist(invited.length),
    );
  }

  /// The members before those invited, each by role, then by nickname.
  static bool _memberBefore(MemberEntry a, MemberEntry b) {
    if (a.invited != b.invited) return b.invited;
    final role = b.role.index.compareTo(a.role.index);
    if (role != 0) return role < 0;
    return (a.displayName ?? '').compareTo(b.displayName ?? '') < 0;
  }

  /// Updates the view's count of applications and its hint of the members
  /// waiting, which the owner and admins of an encrypted community get; the
  /// mock's waiting list names everyone it counts. Tells the listeners
  /// only when either changed.
  void _countChanged({int? applications}) {
    final view = current;
    final count = applications ?? view.applications;
    final waiting = _may(CommunityAction.completeInvites) && _encrypted
        ? _waiting.items.length
        : 0;
    final hints = [
      for (final hint in view.hints)
        if (hint is! CommunityHint_MembersWaiting) hint,
      if (waiting > 0) CommunityHint.membersWaiting(count: waiting),
    ];
    final clamped = count < 0 ? 0 : count;
    if (clamped == view.applications && _sameHints(hints, view.hints)) return;
    current = copyView(view, applications: clamped, hints: hints);
  }

  static bool _sameHints(List<CommunityHint> a, List<CommunityHint> b) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (a[i] != b[i]) return false;
    }
    return true;
  }

  /// All that a member may still do while a community is being closed, if
  /// their role allows it.
  static const whileClosing = {
    CommunityAction.dissolve,
    CommunityAction.report,
    CommunityAction.leave,
  };

  /// What a member of [role] may do in a community of [mode] that is not
  /// dissolved, where [uploaders] may upload group files and the member is
  /// [muted], alone or with everyone else, by the table of
  /// `usir-community` (`core/usir-community/src/roles.rs`). Written out by
  /// hand here; the tests compare it with expectations, not with the Rust
  /// table. [closing]: the operator of its server is closing it.
  static List<CommunityAction> actionsFor(
    CommunityRole role,
    JoinMode mode, {
    FileUploaders uploaders = FileUploaders.members,
    bool muted = false,
    bool closing = false,
  }) {
    final owner = role == CommunityRole.owner;
    final admin = role != CommunityRole.member;
    return [
      for (final action in CommunityAction.values)
        if ((!closing || whileClosing.contains(action)) &&
            switch (action) {
              CommunityAction.manageAdmins ||
              CommunityAction.manageChannels ||
              CommunityAction.changeJoinMode ||
              CommunityAction.changeRetention ||
              CommunityAction.changeHistoryVisibility ||
              CommunityAction.changeFileUploaders ||
              CommunityAction.editProfile ||
              CommunityAction.editJoinQuestion ||
              CommunityAction.transfer ||
              CommunityAction.dissolve => owner,
              CommunityAction.editListing => owner && mode != JoinMode.invite,
              CommunityAction.reviewApplications =>
                admin && mode == JoinMode.approval,
              CommunityAction.invite ||
              CommunityAction.completeInvites ||
              CommunityAction.manageBans ||
              CommunityAction.muteAll ||
              CommunityAction.postAnnouncement ||
              CommunityAction.manageFiles => admin,
              CommunityAction.uploadFile =>
                admin || (uploaders == FileUploaders.members && !muted),
              CommunityAction.postInChat => admin || !muted,
              CommunityAction.setCommunityProfile ||
              CommunityAction.report => true,
              CommunityAction.leave => !owner,
            })
          action,
    ];
  }

  /// What a [viewer] may do to a member of [target] role, by the same
  /// table. To one who is [invited], only take the invitation back or ban.
  static List<MemberAction> memberActions(
    CommunityRole viewer,
    CommunityRole target, {
    required bool sameServer,
    bool invited = false,
  }) {
    final owner = viewer == CommunityRole.owner;
    final actions = invited
        ? const [MemberAction.remove, MemberAction.ban]
        : MemberAction.values;
    return [
      for (final action in actions)
        if (switch (action) {
          MemberAction.remove || MemberAction.ban =>
            owner
                ? target != CommunityRole.owner
                : viewer == CommunityRole.admin &&
                      target == CommunityRole.member,
          MemberAction.mute || MemberAction.unmute =>
            viewer != CommunityRole.member && target == CommunityRole.member,
          MemberAction.makeAdmin => owner && target == CommunityRole.member,
          MemberAction.revokeAdmin => owner && target == CommunityRole.admin,
          MemberAction.transferTo =>
            owner && target != CommunityRole.owner && sameServer,
        })
          action,
    ];
  }

  /// The settings of a new community.
  static final defaultSettings = CommunitySettings(
    retentionDays: retentionDays.byDefault,
    historyVisible: true,
    fileUploaders: FileUploaders.members,
  );

  /// [settings] with the fields given changed.
  static CommunitySettings copySettings(
    CommunitySettings settings, {
    int? retentionDays,
    bool? historyVisible,
    FileUploaders? fileUploaders,
    String? Function()? joinQuestion,
    DirectoryListing? Function()? listing,
  }) => CommunitySettings(
    retentionDays: retentionDays ?? settings.retentionDays,
    historyVisible: historyVisible ?? settings.historyVisible,
    fileUploaders: fileUploaders ?? settings.fileUploaders,
    joinQuestion: joinQuestion == null ? settings.joinQuestion : joinQuestion(),
    listing: listing == null ? settings.listing : listing(),
  );

  /// [channel] with the fields given changed.
  static ChannelView copyChannel(
    ChannelView channel, {
    String? name,
    int? order,
    ChannelAccess? access,
    int? unread,
  }) => ChannelView(
    key: channel.key,
    name: name ?? channel.name,
    kind: channel.kind,
    order: order ?? channel.order,
    roomId: channel.roomId,
    access: access ?? channel.access,
    unread: unread ?? channel.unread,
  );

  /// [member] with the fields given changed.
  static MemberEntry copyMember(
    MemberEntry member, {
    String? Function()? displayName,
    String? Function()? avatar,
    CommunityRole? role,
    int? Function()? mutedUntilMs,
    List<MemberAction>? actions,
  }) => MemberEntry(
    handle: member.handle,
    userId: member.userId,
    isMe: member.isMe,
    invited: member.invited,
    displayName: displayName == null ? member.displayName : displayName(),
    avatar: avatar == null ? member.avatar : avatar(),
    role: role ?? member.role,
    mutedUntilMs: mutedUntilMs == null ? member.mutedUntilMs : mutedUntilMs(),
    actions: actions ?? member.actions,
  );

  /// [view] with the fields given changed.
  static CommunityView copyView(
    CommunityView view, {
    String? name,
    String? Function()? avatar,
    String? Function()? description,
    String? Function()? link,
    CommunityState? state,
    CommunityInviter? Function()? invitedBy,
    int? Function()? sinceMs,
    String? Function()? reason,
    int? Function()? dissolvesAtMs,
    CommunityRole? role,
    String? Function()? nickname,
    String? Function()? ownAvatar,
    JoinMode? joinMode,
    CommunitySettings? settings,
    List<ChannelView>? channels,
    int? unread,
    MuteState? Function()? mute,
    List<CommunityAction>? actions,
    int? applications,
    List<CommunityHint>? hints,
  }) => CommunityView(
    communityId: view.communityId,
    serverName: view.serverName,
    name: name ?? view.name,
    avatar: avatar == null ? view.avatar : avatar(),
    description: description == null ? view.description : description(),
    link: link == null ? view.link : link(),
    state: state ?? view.state,
    invitedBy: invitedBy == null ? view.invitedBy : invitedBy(),
    sinceMs: sinceMs == null ? view.sinceMs : sinceMs(),
    reason: reason == null ? view.reason : reason(),
    dissolvesAtMs: dissolvesAtMs == null ? view.dissolvesAtMs : dissolvesAtMs(),
    role: role ?? view.role,
    nickname: nickname == null ? view.nickname : nickname(),
    ownAvatar: ownAvatar == null ? view.ownAvatar : ownAvatar(),
    joinMode: joinMode ?? view.joinMode,
    settings: settings ?? view.settings,
    channels: channels ?? view.channels,
    unread: unread ?? view.unread,
    mute: mute == null ? view.mute : mute(),
    actions: actions ?? view.actions,
    applications: applications ?? view.applications,
    hints: hints ?? view.hints,
  );
}
