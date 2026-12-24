// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/communities.dart';
import '../generated/api/community.dart';
import '../generated/api/error.dart';
import 'mock_community.dart';
import 'mock_support.dart';

/// The mock of [CommunitiesApi], on fake data in memory. WP6 adds a fake
/// here for every function it gives the Rust object.
///
/// The account's communities are [MockCommunity]s; the communities it can
/// find, by a link or in the directory, are [previews]. [previewErrors]
/// make the server answer with an error for a community, for example
/// [MockCommunityErrors.remoteUnreachable].
class MockCommunitiesApi with MockOpaque implements CommunitiesApi {
  MockCommunitiesApi({
    this.userId = '@me:usir.test',
    this.serverName = 'usir.test',
    List<MockCommunity> communities = const [],
    Map<String, CommunityPreview>? previews,
    Map<String, UsirError>? previewErrors,
    this.ownedLimit = 10,
    int Function()? clock,
  }) : previews = previews ?? {},
       previewErrors = previewErrors ?? {},
       _clock = clock ?? _wallClock,
       _list = MockDiffList(
         const [],
         reset: (items) => CommunityListDiff.reset(items: items),
         insert: (index, item) =>
             CommunityListDiff.insert(index: index, item: item),
         update: (index, item) =>
             CommunityListDiff.update(index: index, item: item),
         remove: (index) => CommunityListDiff.remove(index: index),
       ) {
    for (final community in communities) {
      _follow(community);
    }
  }

  /// The longest name of a community, in characters.
  static const maxNameLength = MockCommunity.maxNameLength;

  /// The longest description of a community, in characters.
  static const maxDescriptionLength = MockCommunity.maxDescriptionLength;

  /// The retention the server allows, in days, and its default: the
  /// `retention` of the account server's `ServerInfo`, which C1 does not
  /// hand the app yet.
  static const retentionDays = MockCommunity.retentionDays;

  /// The account.
  final String userId;

  /// The account's server, where it creates communities.
  final String serverName;

  /// The communities the account can find and their previews, by ID.
  final Map<String, CommunityPreview> previews;

  /// Errors the server answers with instead of a preview or a join, by ID.
  final Map<String, UsirError> previewErrors;

  /// How many communities the account may own.
  int ownedLimit;

  /// How many members a community may have, as the previews of the
  /// account's own communities say.
  int maxMembers = 5000;

  /// The answers sent with applications, by community.
  final Map<String, String?> answers = {};

  final int Function() _clock;
  final MockDiffList<CommunityView, CommunityListDiff> _list;
  final Map<String, MockCommunity> _communities = {};

  /// What the servers have of the communities that the user deleted from the
  /// phone, and how the account stands with them.
  final Map<String, MockCommunity> _deleted = {};
  int _lastId = 0;

  static int _wallClock() => DateTime.now().millisecondsSinceEpoch;

  /// The list as the app sees it now, in order.
  List<CommunityView> get communities => _list.items;

  @override
  Stream<List<CommunityListDiff>> communityList() => _list.stream();

  @override
  Future<CommunityPreview> previewCommunity({
    required String communityId,
  }) async {
    final error = previewErrors[communityId];
    if (error != null) throw error;
    final community = _there(communityId);
    // The community's server shows it to anybody, also to somebody from a
    // server that it does not deal with.
    if (community?.current.state case CommunityState_Blocked(:final block)
        when block != CommunityBlock.serverThere) {
      throw MockCommunityErrors.blocked(block);
    }
    final preview = previews[communityId];
    if (preview != null) return preview;
    if (community == null) throw MockCommunityErrors.notFound;
    final view = community.current;
    if (view.state is CommunityState_Dissolved) {
      throw MockCommunityErrors.dissolved;
    }
    return CommunityPreview(
      communityId: view.communityId,
      serverName: view.serverName,
      name: view.name,
      avatar: view.avatar,
      memberCount: community.memberList.where((m) => !m.invited).length,
      maxMembers: maxMembers,
      joinMode: view.joinMode ?? JoinMode.open,
      joinQuestion: view.joinMode == JoinMode.approval
          ? view.settings?.joinQuestion
          : null,
      dissolvesAtMs: community.dissolvesAtMs,
    );
  }

  @override
  Future<String> createCommunity({required NewCommunity community}) async {
    final name = community.name.runes.length;
    final description = community.description?.runes.length ?? 0;
    if (name < 1 ||
        name > maxNameLength ||
        description > maxDescriptionLength) {
      throw MockErrors.invalidInput;
    }
    final days = community.retentionDays ?? retentionDays.byDefault;
    if (days < retentionDays.min || days > retentionDays.max) {
      throw MockCommunityErrors.overLimit('retention_days', retentionDays.max);
    }
    final owned = _list.items.where(
      (v) =>
          v.role == CommunityRole.owner && v.state is! CommunityState_Dissolved,
    );
    if (owned.length >= ownedLimit) {
      throw MockCommunityErrors.overLimit('owned_communities', ownedLimit);
    }

    final id = 'mock-community-${++_lastId}';
    final view = CommunityView(
      communityId: id,
      serverName: serverName,
      name: community.name,
      description: community.description,
      state: const CommunityState.member(),
      role: CommunityRole.owner,
      joinMode: community.joinMode,
      settings: MockCommunity.copySettings(
        MockCommunity.defaultSettings,
        retentionDays: days,
      ),
      channels: _defaultChannels(id, joined: true),
      unread: 0,
      actions: MockCommunity.actionsFor(
        CommunityRole.owner,
        community.joinMode,
      ),
      applications: 0,
      hints: _hints(community.joinMode, days),
    );
    _follow(
      MockCommunity(
        view,
        userId: userId,
        members: [
          MemberEntry(
            handle: 'mock-owner-$id',
            userId: userId,
            isMe: true,
            invited: false,
            role: CommunityRole.owner,
            actions: const [],
          ),
        ],
        clock: _clock,
      ),
    );
    return id;
  }

  @override
  Future<void> joinCommunity({required String communityId}) async {
    final error = previewErrors[communityId];
    if (error != null) throw error;
    final community = _there(communityId);
    if (community == null) {
      final preview = previews[communityId];
      if (preview == null) throw MockCommunityErrors.notFound;
      if (preview.joinMode != JoinMode.open || preview.dissolvesAtMs != null) {
        throw MockCommunityErrors.forbidden;
      }
      _follow(_found(preview, const CommunityState.member()));
      return;
    }
    final view = community.current;
    final dissolvesAtMs = _dissolvesAtMs(community);
    switch (view.state) {
      case CommunityState_Member():
        return;
      case CommunityState_Dissolved():
        throw MockCommunityErrors.dissolved;
      case CommunityState_Blocked(:final block):
        throw MockCommunityErrors.blocked(block);
      case CommunityState_Invited():
        break;
      case CommunityState_Left() ||
          CommunityState_JoinUndone() ||
          CommunityState_Rejected() ||
          CommunityState_Removed():
        if (view.joinMode != JoinMode.open || dissolvesAtMs != null) {
          throw MockCommunityErrors.forbidden;
        }
      case CommunityState_Applied() || CommunityState_Banned():
        throw MockCommunityErrors.forbidden;
    }
    community.current = MockCommunity.copyView(
      view,
      avatar: () => view.avatar ?? previews[communityId]?.avatar,
      state: const CommunityState.member(),
      sinceMs: () => null,
      reason: () => null,
      dissolvesAtMs: () => dissolvesAtMs,
      channels: view.channels.isEmpty
          ? _defaultChannels(communityId, joined: true)
          : [
              for (final c in view.channels)
                MockCommunity.copyChannel(
                  c,
                  access: const ChannelAccess.joined(
                    history: HistoryAccess.full(),
                  ),
                ),
            ],
      actions: MockCommunity.actionsFor(
        view.role,
        view.joinMode ?? JoinMode.open,
        uploaders: view.settings?.fileUploaders ?? FileUploaders.members,
        muted: view.hints.contains(const CommunityHint.mutedAll()),
        closing: dissolvesAtMs != null,
      ),
    );
    _isBack(community);
  }

  /// The community [id] as the account has it, or its server if the user has
  /// deleted it from the phone.
  MockCommunity? _there(String id) => _communities[id] ?? _deleted[id];

  /// The account has [community] again, if the user had deleted it.
  void _isBack(MockCommunity community) {
    if (_deleted.remove(community.id) != null) _follow(community);
  }

  /// When [community] will be dissolved, while an operator is closing it.
  int? _dissolvesAtMs(MockCommunity community) =>
      community.dissolvesAtMs ?? previews[community.id]?.dissolvesAtMs;

  @override
  Future<void> applyToCommunity({
    required String communityId,
    String? answer,
  }) async {
    final error = previewErrors[communityId];
    if (error != null) throw error;
    final community = _there(communityId);
    if (community == null) {
      final preview = previews[communityId];
      if (preview == null) throw MockCommunityErrors.notFound;
      if (preview.joinMode != JoinMode.approval ||
          preview.dissolvesAtMs != null) {
        throw MockCommunityErrors.forbidden;
      }
      answers[communityId] = answer;
      _follow(_found(preview, const CommunityState.applied()));
      return;
    }
    final view = community.current;
    switch (view.state) {
      case CommunityState_Applied():
        answers[communityId] = answer;
        return;
      case CommunityState_Dissolved():
        throw MockCommunityErrors.dissolved;
      case CommunityState_Blocked(:final block):
        throw MockCommunityErrors.blocked(block);
      // A removed account may knock again; only a ban stops it.
      case CommunityState_Left() ||
          CommunityState_JoinUndone() ||
          CommunityState_Rejected() ||
          CommunityState_Removed():
        if (view.joinMode != JoinMode.approval ||
            _dissolvesAtMs(community) != null) {
          throw MockCommunityErrors.forbidden;
        }
      case CommunityState_Member() ||
          CommunityState_Invited() ||
          CommunityState_Banned():
        throw MockCommunityErrors.forbidden;
    }
    answers[communityId] = answer;
    community.current = MockCommunity.copyView(
      view,
      state: const CommunityState.applied(),
      sinceMs: _clock,
      reason: () => null,
    );
    _isBack(community);
  }

  @override
  Future<void> leaveCommunity({required String communityId}) async {
    final community = _communities[communityId];
    if (community == null) throw MockErrors.notFound;
    final view = community.current;
    switch (view.state) {
      case CommunityState_Member():
        // Refused before any channel is left.
        if (!view.actions.contains(CommunityAction.leave)) {
          throw MockCommunityErrors.forbidden;
        }
      case CommunityState_Applied():
        break;
      case CommunityState_Invited():
        endInvitation(communityId);
        return;
      case CommunityState_Left() ||
          CommunityState_JoinUndone() ||
          CommunityState_Rejected() ||
          CommunityState_Removed() ||
          CommunityState_Banned() ||
          CommunityState_Blocked() ||
          CommunityState_Dissolved():
        return;
    }
    community.out(const CommunityState.left());
  }

  @override
  Future<void> forgetCommunity({required String communityId}) async {
    final community = _communities[communityId];
    if (community == null) throw MockErrors.notFound;
    final view = community.current;
    switch (view.state) {
      case CommunityState_Member() ||
          CommunityState_Invited() ||
          CommunityState_Applied():
        throw MockCommunityErrors.forbidden;
      case CommunityState_Left() ||
          CommunityState_JoinUndone() ||
          CommunityState_Rejected() ||
          CommunityState_Removed() ||
          CommunityState_Banned() ||
          CommunityState_Blocked() ||
          CommunityState_Dissolved():
        break;
    }
    // Its server still has it, for whoever looks for it. The channels, and
    // with them the messages, the phone had only from inside.
    _deleted[communityId] = MockCommunity(
      MockCommunity.copyView(view, channels: const []),
      userId: userId,
      members: community.memberList,
      clock: _clock,
    );
    _drop(community);
  }

  @override
  Future<Community> openCommunity({required String communityId}) async =>
      _communities[communityId] ?? (throw MockErrors.notFound);

  /// The community [id] as the account has it, for changing it in a test.
  MockCommunity? community(String id) => _communities[id];

  /// The server undoes the join of community [id] for [limit], as it does
  /// between two servers after [joinCommunity] succeeded.
  void undoJoin(String id, {JoinLimit? limit, int? max}) {
    final community = _communities[id];
    if (community?.current.state is! CommunityState_Member) {
      throw StateError('not a member of $id');
    }
    community!.out(CommunityState.joinUndone(limit: limit, max: max));
  }

  /// An operator decides that one server no longer deals with community
  /// [id] or with the other server: the account is out of it, and cannot
  /// join again.
  void block(String id, CommunityBlock block) {
    final community = _communities[id];
    if (community?.current.state is! CommunityState_Member) {
      throw StateError('not a member of $id');
    }
    community!.out(CommunityState.blocked(block: block));
  }

  /// Somebody invites the account to community [id], one of [previews] or
  /// one it is out of: [by], where the device knows it.
  void receiveInvitation(String id, {CommunityInviter? by}) {
    final community = _there(id);
    if (community == null) {
      final preview = previews[id];
      if (preview == null) throw StateError('no community $id');
      _follow(_found(preview, const CommunityState.invited(), by: by));
      return;
    }
    final view = community.current;
    if (view.state is CommunityState_Member ||
        view.state is CommunityState_Dissolved) {
      throw StateError('nobody can be invited to $id now');
    }
    community.current = MockCommunity.copyView(
      view,
      avatar: view.channels.isEmpty ? () => null : null,
      state: const CommunityState.invited(),
      invitedBy: () => by,
      sinceMs: () => null,
      reason: () => null,
    );
    _isBack(community);
  }

  /// The invitation to community [id] ends: declined, also on another
  /// device, or taken back. A community that the account was never in, whose
  /// channels it therefore does not know, goes off the list.
  void endInvitation(String id) {
    final community = _communities[id];
    if (community?.current.state is! CommunityState_Invited) {
      throw StateError('not invited to $id');
    }
    if (community!.current.channels.isEmpty) return _drop(community);
    community.out(const CommunityState.left());
  }

  /// Takes [community] off the list. Whoever has it open sees it as left.
  void _drop(MockCommunity community) {
    community.onViewChanged = null;
    _communities.remove(community.id);
    _list.removeAt(_list.indexWhere((v) => v.communityId == community.id));
    community.out(const CommunityState.left());
  }

  /// Follows [community] in the list from now on.
  void _follow(MockCommunity community) {
    _communities[community.id] = community;
    community.onViewChanged = _changed;
    _list.place(community.current, before: _before);
  }

  void _changed(MockCommunity community) {
    final from = _list.indexWhere((v) => v.communityId == community.id);
    _list.place(
      community.current,
      from: from < 0 ? null : from,
      before: _before,
    );
  }

  /// Members' communities first, then the others, each group by name.
  static bool _before(CommunityView a, CommunityView b) {
    final member = (a.state is CommunityState_Member ? 0 : 1).compareTo(
      b.state is CommunityState_Member ? 0 : 1,
    );
    if (member != 0) return member < 0;
    final name = a.name.compareTo(b.name);
    return name != 0 ? name < 0 : a.communityId.compareTo(b.communityId) < 0;
  }

  /// A community from its preview, after joining, applying or being
  /// invited. Joining shows the server's three channels at once, joined with
  /// their history; anyone else knows no channels, as the preview has none,
  /// and nothing says when the invitation went out. A test that wants the
  /// waiting states of an encrypted community sets the view.
  MockCommunity _found(
    CommunityPreview preview,
    CommunityState state, {
    CommunityInviter? by,
  }) {
    final member = state is CommunityState_Member;
    return MockCommunity(
      CommunityView(
        communityId: preview.communityId,
        serverName: preview.serverName,
        name: preview.name,
        // An invitation gives no picture: the server that has it would
        // learn that somebody looks at it.
        avatar: state is CommunityState_Invited ? null : preview.avatar,
        state: state,
        invitedBy: by,
        sinceMs: state is CommunityState_Applied ? _clock() : null,
        role: CommunityRole.member,
        joinMode: preview.joinMode,
        settings: MockCommunity.copySettings(
          MockCommunity.defaultSettings,
          joinQuestion: () => preview.joinQuestion,
        ),
        channels: member
            ? _defaultChannels(preview.communityId, joined: true)
            : const [],
        unread: 0,
        actions: member
            ? MockCommunity.actionsFor(CommunityRole.member, preview.joinMode)
            : const [],
        applications: 0,
        hints: _hints(preview.joinMode, retentionDays.byDefault),
      ),
      userId: userId,
      clock: _clock,
    );
  }

  /// The three channels the server sets up for a new community.
  static List<ChannelView> _defaultChannels(String id, {required bool joined}) {
    final access = joined
        ? const ChannelAccess.joined(history: HistoryAccess.full())
        : const ChannelAccess.notJoined();
    return [
      for (final (key, name, kind, order) in const [
        ('general', '综合聊天', ChannelKind.chat, 0),
        ('announcements', '群公告', ChannelKind.announcement, 1),
        ('files', '群文件', ChannelKind.files, 2),
      ])
        ChannelView(
          key: key,
          name: name,
          kind: kind,
          order: order,
          roomId: '!$key-$id',
          access: access,
          unread: 0,
        ),
    ];
  }

  static List<CommunityHint> _hints(JoinMode mode, int days) => [
    CommunityHint.encryption(encrypted: mode != JoinMode.open),
    CommunityHint.retention(days: days),
  ];
}
