// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import '../../generated/usir_error_codes.g.dart';
import '../generated/api/community.dart';
import '../generated/api/conversation.dart';
import '../generated/api/error.dart';
import 'mock_conversation.dart';
import 'mock_support.dart';

/// The errors of communities that the mocks throw besides those of every
/// module ([MockErrors]): Matrix's and the server's codes.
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

  /// The community was dissolved. Its kind is open
  /// (`core/usir-ffi/src/api/communities.rs`): the app goes by the code.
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

  /// Over a limit of the server, such as the communities one account may
  /// own.
  static const limitExceeded = UsirError(
    kind: ErrorKind.forbidden,
    code: UsirErrorCodes.communityLimitExceeded,
    message: 'over a limit of the server (mock core)',
  );

  /// The account's daily budget of system files is spent: the server
  /// refuses the key bundle of an invitation.
  static const budgetSpent = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'M_TOO_LARGE',
    message: 'the daily budget of system files is spent (mock core)',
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

  /// The list as it is now.
  List<T> get items => List.unmodifiable(_items);

  /// A new stream: the whole list, then the changes.
  Stream<List<D>> stream() => Stream<List<D>>.multi((listener) {
    listener.add([reset(items)]);
    final changes = _changes.stream.listen(listener.add);
    listener.onCancel = changes.cancel;
  });

  /// Where the first item that [test] accepts is; -1 if none.
  int indexWhere(bool Function(T item) test) => _items.indexWhere(test);

  /// Puts [item] in at [index].
  void insertAt(int index, T item) {
    _items.insert(index, item);
    _changes.add([insert(index, item)]);
  }

  /// Replaces the item at [index].
  void updateAt(int index, T item) {
    _items[index] = item;
    _changes.add([update(index, item)]);
  }

  /// Takes the item at [index] out.
  void removeAt(int index) {
    _items.removeAt(index);
    _changes.add([remove(index)]);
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
    _changes.add(batch);
  }
}

/// The mock of [Community], on fake data in memory. WP6 adds a fake here
/// for every function it gives the Rust object.
///
/// Tests set the view with [current] and seed the member list, the
/// applications and the waiting list, with the account IDs of every
/// member; [stopInvitesAt] makes batches of channel invitations stop at a
/// channel. Tests play the server with [memberJoined], [updateMember],
/// [memberLeft], [receiveApplication], [withdrawApplication] and
/// [addWaiting]. Approved applicants accept at once in the mock. Nothing
/// here completes invitations on its own.
class MockCommunity with MockOpaque implements Community {
  MockCommunity(
    CommunityView view, {
    this.userId = '@me:usir.test',
    List<MemberEntry> members = const [],
    List<JoinApplication> applications = const [],
    List<WaitingMember> waiting = const [],
    int Function()? clock,
  }) : _view = MockValue(view),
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
    // The view counts the members waiting from the start.
    _countChanged();
  }

  /// The account that looks at the community.
  final String userId;

  /// The batches of channel invitations stop at this channel, by key, with
  /// this error; `null` lets them finish.
  (String, UsirError)? stopInvitesAt;

  /// The conversations of the channels opened so far, by key.
  final Map<String, MockConversation> channels = {};

  /// Called after every change of the view, by [MockCommunitiesApi] to
  /// keep its list current.
  void Function(MockCommunity community)? onViewChanged;

  final MockValue<CommunityView> _view;
  final int Function() _clock;
  late final MockDiffList<MemberEntry, MemberListDiff> _members;
  final MockDiffList<JoinApplication, ApplicationListDiff> _applications;

  /// The reconciler's waiting list, the user's own entry included, and
  /// what [waiting] streams: the same without it.
  final List<WaitingMember> _waitingAll;
  final MockDiffList<WaitingMember, WaitingListDiff> _waiting;
  int _lastHandle = 0;

  static int _wallClock() => DateTime.now().millisecondsSinceEpoch;

  /// The community.
  String get id => _view.value.communityId;

  /// The view as the app sees it now. Setting it tells every listener.
  CommunityView get current => _view.value;
  set current(CommunityView view) {
    _view.value = view;
    onViewChanged?.call(this);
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

  bool _may(CommunityAction action) => current.actions.contains(action);

  /// [entry] as the user sees it: their own entry marked, and account IDs
  /// only for the owner and admins.
  MemberEntry _seen(MemberEntry entry) => MemberEntry(
    handle: entry.handle,
    userId: current.role != CommunityRole.member ? entry.userId : null,
    isMe: entry.userId == null ? entry.isMe : entry.userId == userId,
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
  Stream<List<ApplicationListDiff>> applications() =>
      _may(CommunityAction.reviewApplications)
      ? _applications.stream()
      : _nothing(ApplicationListDiff.reset(items: const []));

  @override
  Stream<List<WaitingListDiff>> waiting() =>
      _may(CommunityAction.completeInvites) && _encrypted
      ? _waiting.stream()
      : _nothing(WaitingListDiff.reset(items: const []));

  @override
  Future<InviteBatch> approveApplication({required String userId}) async {
    if (!_may(CommunityAction.reviewApplications)) {
      throw MockCommunityErrors.forbidden;
    }
    final index = _applications.indexWhere((a) => a.userId == userId);
    if (index < 0) throw MockErrors.notFound;
    final application = _applications.items[index];
    _applications.removeAt(index);
    _admit(userId, application.displayName);
    final order = _approvalOrder();
    final batch = _sendInvites(userId, order);
    if (batch.stopped case InviteStop(:final channel)) {
      // The rest wait on the reconciler's list; this device goes on with
      // them on its own.
      _addWaiting(
        WaitingMember(
          userId: userId,
          displayName: application.displayName,
          sinceMs: _clock(),
          channels: order.sublist(order.indexOf(channel)),
          continuedHere: true,
        ),
      );
    }
    _countChanged(applications: current.applications - 1);
    return batch;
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
  Future<List<InviteBatch>> completeInvites({
    required List<String> userIds,
  }) async {
    if (!_may(CommunityAction.completeInvites)) {
      throw MockCommunityErrors.forbidden;
    }
    final out = <InviteBatch>[];
    for (final entry in [..._waitingAll]) {
      if (entry.userId == userId ||
          !userIds.contains(entry.userId) ||
          entry.channels.isEmpty) {
        continue;
      }
      final batch = _sendInvites(entry.userId, entry.channels);
      out.add(batch);
      final stopped = batch.stopped;
      if (stopped == null) {
        _replaceWaiting(entry.userId, null);
        continue;
      }
      // This device goes on with the rest on its own from now on.
      _replaceWaiting(
        entry.userId,
        WaitingMember(
          userId: entry.userId,
          displayName: entry.displayName,
          sinceMs: entry.sinceMs,
          channels: entry.channels.sublist(
            entry.channels.indexOf(stopped.channel),
          ),
          continuedHere: true,
        ),
      );
      if (_stopsEveryone(stopped.error)) break;
    }
    _countChanged();
    return out;
  }

  @override
  Future<Conversation> openChannel({required String key}) async {
    final created = current.channels.any(
      (c) => c.key == key && c.roomId != null,
    );
    if (!created) throw MockErrors.notFound;
    final room = current.channels.firstWhere((c) => c.key == key).roomId!;
    return channels.putIfAbsent(key, () => MockConversation(room));
  }

  /// An account joins: its entry goes into the member list by role and
  /// nickname, with what the user may do to it. Gives the entry's handle.
  String memberJoined(
    String user, {
    String? name,
    CommunityRole role = CommunityRole.member,
  }) {
    final entry = MemberEntry(
      handle: 'mock-member-${++_lastHandle}',
      userId: user,
      isMe: user == userId,
      displayName: name,
      role: role,
      actions: user == userId
          ? const []
          : memberActions(
              current.role,
              role,
              sameServer: user.endsWith(':${current.serverName}'),
            ),
    );
    _members.place(entry, before: _memberBefore);
    return entry.handle;
  }

  /// The member with [entry]'s handle changes, for example its nickname or
  /// role; the list moves it where it now sorts.
  void updateMember(MemberEntry entry) {
    final index = _members.indexWhere((m) => m.handle == entry.handle);
    if (index < 0) throw MockErrors.notFound;
    _members.place(entry, from: index, before: _memberBefore);
  }

  /// The member with [handle] leaves the community.
  void memberLeft(String handle) {
    final index = _members.indexWhere((m) => m.handle == handle);
    if (index < 0) throw MockErrors.notFound;
    _members.removeAt(index);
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

  /// Invites [user] into [keys] in order, up to [stopInvitesAt]; none in an
  /// open community, whose members join the channels by themselves.
  InviteBatch _sendInvites(String user, List<String> keys) {
    if (!_encrypted) {
      return InviteBatch(userId: user, invited: const []);
    }
    final stop = stopInvitesAt;
    final at = stop == null ? -1 : keys.indexOf(stop.$1);
    if (stop == null || at < 0) {
      return InviteBatch(userId: user, invited: keys);
    }
    return InviteBatch(
      userId: user,
      invited: keys.sublist(0, at),
      stopped: InviteStop(channel: stop.$1, error: stop.$2),
    );
  }

  /// The approved applicant in the member list, after the others of the
  /// same role with a nickname not after theirs.
  void _admit(String user, String? name) {
    final viewer = current.role;
    final entry = MemberEntry(
      handle: 'mock-member-${++_lastHandle}',
      userId: user,
      isMe: false,
      displayName: name,
      role: CommunityRole.member,
      actions: memberActions(
        viewer,
        CommunityRole.member,
        sameServer: user.endsWith(':${current.serverName}'),
      ),
    );
    _members.place(entry, before: _memberBefore);
  }

  static bool _memberBefore(MemberEntry a, MemberEntry b) {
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

  static Stream<List<D>> _nothing<D>(D reset) =>
      Stream<List<D>>.multi((listener) => listener.add([reset]));

  /// What a member of [role] may do in a community of [mode] that is
  /// neither muted nor dissolved and lets members upload group files (its
  /// default), by the table of `usir-community`
  /// (`core/usir-community/src/roles.rs`). Written out by hand here; the
  /// tests compare it with expectations, not with the Rust table.
  static List<CommunityAction> actionsFor(CommunityRole role, JoinMode mode) {
    final owner = role == CommunityRole.owner;
    final admin = role != CommunityRole.member;
    return [
      for (final action in CommunityAction.values)
        if (switch (action) {
          CommunityAction.manageAdmins ||
          CommunityAction.manageChannels ||
          CommunityAction.changeJoinMode ||
          CommunityAction.changeRetention ||
          CommunityAction.changeHistoryVisibility ||
          CommunityAction.editProfile ||
          CommunityAction.editJoinQuestion ||
          CommunityAction.transfer ||
          CommunityAction.dissolve => owner,
          CommunityAction.editListing => owner && mode != JoinMode.invite,
          CommunityAction.reviewApplications =>
            admin && mode == JoinMode.approval,
          CommunityAction.invite ||
          CommunityAction.completeInvites ||
          CommunityAction.muteAll ||
          CommunityAction.postAnnouncement ||
          CommunityAction.manageFiles => admin,
          CommunityAction.uploadFile ||
          CommunityAction.postInChat ||
          CommunityAction.setCommunityProfile ||
          CommunityAction.report => true,
          CommunityAction.leave => !owner,
        })
          action,
    ];
  }

  /// What a [viewer] may do to a member of [target] role, by the same
  /// table.
  static List<MemberAction> memberActions(
    CommunityRole viewer,
    CommunityRole target, {
    required bool sameServer,
  }) {
    final owner = viewer == CommunityRole.owner;
    return [
      for (final action in MemberAction.values)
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

  /// [view] with the fields given changed.
  static CommunityView copyView(
    CommunityView view, {
    CommunityState? state,
    String? Function()? reason,
    CommunityRole? role,
    List<ChannelView>? channels,
    int? unread,
    List<CommunityAction>? actions,
    int? applications,
    List<CommunityHint>? hints,
  }) => CommunityView(
    communityId: view.communityId,
    serverName: view.serverName,
    name: view.name,
    avatar: view.avatar,
    description: view.description,
    state: state ?? view.state,
    reason: reason == null ? view.reason : reason(),
    role: role ?? view.role,
    joinMode: view.joinMode,
    channels: channels ?? view.channels,
    unread: unread ?? view.unread,
    actions: actions ?? view.actions,
    applications: applications ?? view.applications,
    hints: hints ?? view.hints,
  );
}
