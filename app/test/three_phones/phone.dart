// SPDX-License-Identifier: AGPL-3.0-only

// A phone without pages, for tests/e2e/wp8/three_phones.sh. It opens the core
// library as the app does, and does what the lines on its standard input say:
// one JSON object each, such as {"id": 7, "do": "send", "place": "chat|…", …}.
// It works on several at a time and answers each with a line of its own,
// {"id": 7, "ok": …} or {"id": 7, "error": "USIR_…", "message": "…"}, first of
// all for having opened the app, whose number is 0. What goes wrong inside of
// the library is on its standard error output.
//
//   phone <directory of the app's data> <core library>
//
// A program of its own, so that it can be killed as a system kills the app. It
// uses no Flutter: `dart compile exe` makes it. A place is a private chat,
// `chat|<its ID>`, or a channel, `channel|<ID of the community>|<key>`.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated_io.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/communities.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/generated/frb_generated.dart';
import 'package:usir_app/core_api/list_changes.dart';

typedef Json = Map<String, Object?>;

Future<void> main(List<String> arguments) async {
  final [data, library] = arguments;
  await RustLib.init(externalLibrary: ExternalLibrary.open(library));
  void answer(Json line) => stdout.writeln(jsonEncode(line));
  Json failure(Object? id, Object error, StackTrace stack) => {
    'id': id,
    'error': error is UsirError ? error.code : '$error\n$stack',
    if (error is UsirError) 'message': error.message,
  };
  final _Phone phone;
  try {
    phone = _Phone(await _open(data));
  } on UsirError catch (error, stack) {
    answer(failure(0, error, stack));
    await stdout.flush();
    exit(1);
  }
  answer({'id': 0, 'ok': null});
  final lines = stdin.transform(utf8.decoder).transform(const LineSplitter());
  await for (final line in lines) {
    final command = jsonDecode(line) as Json;
    final id = command['id'];
    if (command['do'] == 'quit') {
      phone.close();
      answer({'id': id, 'ok': null});
      await stdout.flush();
      exit(0);
    }
    unawaited(
      phone
          .run(command)
          .then(
            (result) => answer({'id': id, 'ok': result}),
            onError: (Object error, StackTrace stack) =>
                answer(failure(id, error, stack)),
          ),
    );
  }
}

/// Opens the app. One that was killed may hold the archive for a moment.
Future<UsirApp> _open(String data) async {
  for (var tries = 1; ; tries++) {
    try {
      return await UsirApp.open(
        config: const AppConfig(appVersion: '0.0.0', locale: 'zh'),
        host: HostServices(
          dataDir: data,
          cacheDir: data,
          foreground: true,
          network: NetworkKind.wifi,
        ),
      );
    } on UsirError catch (error) {
      if (error.code != 'USIR_ARCHIVE_BUSY' || tries == 50) rethrow;
      await _pause(100);
    }
  }
}

Future<void> _pause(int ms) => Future<void>.delayed(Duration(milliseconds: ms));

/// What the page of a conversation shows.
class _Pane {
  _Pane(this.conversation, this.window) {
    _items = window.items().listen((changes) {
      for (final change in changes) {
        applyTimelineChange(items, change);
      }
      _hasItems = true;
    });
    _edges = window.edges().listen((value) => edges = value);
  }

  static Future<_Pane> open(Conversation conversation, String? at) async {
    final window = await conversation.openWindow(
      start: switch (at) {
        null || 'latest' => const WindowStart.latest(),
        'unread' => const WindowStart.firstUnread(),
        'mention' => const WindowStart.firstMention(),
        final id => WindowStart.message(messageId: id),
      },
    );
    final pane = _Pane(conversation, window);
    while (!pane._hasItems || pane.edges == null) {
      await _pause(5);
    }
    return pane;
  }

  final Conversation conversation;
  final MessageWindow window;
  final items = <TimelineItem>[];
  WindowEdges? edges;
  bool _hasItems = false;
  late final StreamSubscription<void> _items;
  late final StreamSubscription<void> _edges;

  /// Such a stream may only end with its next value, so nobody waits for it.
  void close() {
    unawaited(_items.cancel());
    unawaited(_edges.cancel());
    window.dispose();
  }

  /// Everything from the text [mark] on, or all there is. For [patience]
  /// milliseconds it loads what is older until the mark is there, then what is
  /// newer, and fills the gaps. A window has room for 300 messages.
  Future<Json> since(String? mark, int patience) async {
    bool isMark(TimelineItem item) => switch (item) {
      TimelineItem_Message(
        message: MessageView(content: MessageContent_Text(:final text)),
      ) =>
        text == mark,
      _ => false,
    };
    // Without a mark it begins where nothing is older.
    int begin() => mark != null
        ? items.lastIndexWhere(isMark)
        : edges!.older is WindowEdge_End
        ? 0
        : -1;
    final watch = Stopwatch()..start();
    while (watch.elapsedMilliseconds < patience) {
      final at = begin();
      if (at < 0) {
        final older = edges!.older;
        if (older is WindowEdge_End) break;
        if (older is! WindowEdge_Loading) await window.loadOlder();
      } else {
        final gaps = items.skip(at).whereType<TimelineItem_Gap>();
        final newer = edges!.newer;
        if (gaps.isEmpty && newer is WindowEdge_End) break;
        if (newer is! WindowEdge_End && newer is! WindowEdge_Loading) {
          await window.loadNewer();
        }
        for (final gap in gaps.toList()) {
          if (gap.state is! GapState_Loading) {
            await window.fillGap(gapId: gap.id);
          }
        }
      }
      await _pause(20);
    }
    final at = begin();
    return {'found': at >= 0, ...shown(at < 0 ? 0 : at)};
  }

  Json shown([int from = 0]) => {
    'older': _edge(edges!.older),
    'newer': _edge(edges!.newer),
    'items': [for (final item in items.skip(from)) _item(item)],
  };
}

class _Phone {
  _Phone(this.app) {
    app.sessionState().listen((state) => _session = state);
    app.connection().listen((state) => _connection = state);
    app.chats().chatList().listen((changes) {
      for (final change in changes) {
        applyChatChange(_chats, change);
      }
    });
    app.communities().communityList().listen((changes) {
      for (final change in changes) {
        applyCommunityChange(_communities, change);
      }
    });
  }

  final UsirApp app;
  SessionState? _session;
  Connection? _connection;
  final _chats = <ChatSummary>[];
  final _communities = <CommunityView>[];

  /// The pages that stay open, by their place.
  final _panes = <String, _Pane>{};

  void close() {
    _panes.keys.toList().forEach(_shut);
    app.dispose();
  }

  void _shut(String place) {
    final pane = _panes.remove(place);
    if (pane == null) return;
    pane.close();
    pane.conversation.close();
    pane.conversation.dispose();
  }

  Future<T> _inCommunity<T>(
    String id,
    Future<T> Function(Community) work,
  ) async {
    final community = await app.communities().openCommunity(communityId: id);
    try {
      return await work(community);
    } finally {
      community.dispose();
    }
  }

  Future<Conversation> _conversation(String place) =>
      switch (place.split('|')) {
        ['chat', final id] => app.chats().openConversation(chatId: id),
        ['channel', final id, final key] => _inCommunity(
          id,
          (community) => community.openChannel(key: key),
        ),
        _ => throw ArgumentError.value(place, 'place'),
      };

  Future<T> _in<T>(String place, Future<T> Function(Conversation) work) async {
    final conversation = await _conversation(place);
    try {
      return await work(conversation);
    } finally {
      conversation.close();
      conversation.dispose();
    }
  }

  /// Looks at the community behind [link], as whoever wants to join it does
  /// first, and gives its ID.
  Future<String> _preview(String link) async {
    final target = await app.openLink(
      link: link,
      entry: const LinkEntry.paste(),
    );
    final id = (target as LinkTarget_Community).communityId;
    await app.communities().previewCommunity(communityId: id);
    return id;
  }

  /// Does one thing. Its answer has only what JSON knows.
  Future<Object?> run(Json command) async {
    String text(String key) => command[key]! as String;
    bool? isOn() => command['on'] as bool?;
    Future<T> here<T>(Future<T> Function(Conversation, String id) work) => _in(
      text('place'),
      (it) => work(it, command['message'] as String? ?? ''),
    );
    switch (command['do']) {
      // The account.
      case 'state':
        return {
          'phase': _session?.phase.name,
          'user': _session?.userId,
          'connection': _connection?.name,
        };
      case 'code':
        await app.auth().sendLoginCode(
          server: text('server'),
          to: CodeAddress.email(address: text('address')),
        );
      case 'log in':
        final outcome = await app.auth().logInWithCode(code: text('code'));
        return outcome.name;
      case 'take the name':
        await app.settings().setName(name: text('name'));
      case 'link':
        // There is none until the account has its keys.
        final own = await app.security().ownLink().firstWhere(
          (it) => it.link != null,
        );
        return own.link;

      // The phone and the app.
      case 'network':
        app.setNetwork(network: NetworkKind.values.byName(text('kind')));
      case 'foreground':
        app.setForeground(foreground: true);
      case 'background':
        app.setForeground(foreground: false);
        await app.restInBackground();

      // Private chats and communities.
      case 'lists':
        return {
          'chats': [for (final chat in _chats) _chat(chat)],
          'communities': [for (final one in _communities) _community(one)],
        };
      case 'ask for a chat':
        return app.chats().startChat(
          chat: NewChat(
            target: ChatTarget.user(userId: text('user')),
            note: text('note'),
            noteViaServerConfirmed: true,
          ),
        );
      case 'accept':
        await app.chats().acceptRequest(chatId: text('chat'), hideIp: false);
      case 'block':
        await app.chats().blockPeer(chatId: text('chat'));
      case 'unblock':
        await app.chats().unblockPeer(chatId: text('chat'));
      case 'never the server':
        await app.chats().setNeverServer(chatId: text('chat'), value: isOn());
      case 'hide the address':
        await app.chats().setHideIp(chatId: text('chat'), value: isOn());
      case 'create':
        return app.communities().createCommunity(
          community: NewCommunity(
            name: text('name'),
            joinMode: JoinMode.values.byName(text('mode')),
          ),
        );
      case 'join':
        await app.communities().joinCommunity(
          communityId: await _preview(text('link')),
        );
      case 'apply':
        await app.communities().applyToCommunity(
          communityId: await _preview(text('link')),
        );
      case 'leave':
        await app.communities().leaveCommunity(communityId: text('community'));
      case 'remove':
        await _inCommunity(
          text('community'),
          (it) => it.removeMember(userId: text('user')),
        );
      case 'ban':
        await _inCommunity(
          text('community'),
          (it) => it.ban(userId: text('user')),
        );
      case 'unban':
        await _inCommunity(
          text('community'),
          (it) => it.unban(userId: text('user')),
        );
      case 'change':
        final effect = await _inCommunity(
          text('community'),
          (it) => it.change(change: _change(command)),
        );
        return effect.name;
      case 'approve':
        await _inCommunity(text('community'), (community) async {
          final user = text('user');
          final task = await community.approveApplication(userId: user);
          await task.wait();
          task.dispose();
        });
      case 'invite to the rest':
        await _inCommunity(text('community'), (community) async {
          final task = await community.completeInvites(userIds: [text('user')]);
          await task.wait();
          task.dispose();
        });
      case 'group files':
        final patience = command['patience']! as int;
        return _inCommunity(
          text('community'),
          (community) => _groupFiles(community, patience),
        );
      case 'pinned':
        return _inCommunity(text('community'), (community) async {
          final pinned = await community.pinnedAnnouncements().first;
          return [for (final message in pinned) _message(message)];
        });
      case 'pin':
        await _inCommunity(
          text('community'),
          (it) => it.pinAnnouncement(messageId: text('message')),
        );
      case 'unpin':
        await _inCommunity(
          text('community'),
          (it) => it.unpinAnnouncement(messageId: text('message')),
        );

      // A conversation.
      case 'since':
        return here((conversation, _) async {
          final at = command['at'] as String?;
          final pane = await _Pane.open(conversation, at);
          final place = pane.window.place();
          final state = await conversation.state().first;
          try {
            // The states of own messages come a moment later.
            await _pause(command['pause'] as int? ?? 0);
            return {
              'unread': state.unread,
              'mentions': state.unreadMentions,
              'firstUnread': place.firstUnread,
              ...await pane.since(
                command['mark'] as String?,
                command['patience']! as int,
              ),
            };
          } finally {
            pane.close();
          }
        });
      case 'may write':
        return here((it, _) async => (await it.state().first).noSend == null);
      case 'open':
        final at = command['at'] as String?;
        final conversation = await _conversation(text('place'));
        final pane = await _Pane.open(conversation, at);
        _shut(text('place'));
        _panes[text('place')] = pane;
      case 'shut':
        _shut(text('place'));
      case 'shown':
        return _panes[text('place')]?.shown();
      case 'older':
        await _panes[text('place')]?.window.loadOlder();
      case 'newer':
        await _panes[text('place')]?.window.loadNewer();
      case 'read':
        await here((it, id) => it.markRead(messageId: id));
      case 'read everything':
        await here((it, _) async {
          final pane = await _Pane.open(it, 'latest');
          final last = pane.items.whereType<TimelineItem_Message>().lastOrNull;
          pane.close();
          if (last case TimelineItem_Message(:final message)) {
            await it.markRead(messageId: message.messageId);
          }
        });
      case 'draft':
        return (await here((it, _) => it.draft()))?.text;
      case 'save the draft':
        final draft = text('text') == ''
            ? null
            : Draft(text: text('text'), mentions: const []);
        await here((it, _) => it.saveDraft(draft: draft));

      // Its messages.
      case 'send':
        return here(
          (it, _) => it.send(
            message: NewMessage(
              content: _content(command),
              replyTo: command['reply'] as String?,
            ),
          ),
        );
      case 'forward':
        final to = switch (text('to').split('|')) {
          ['chat', final id] => ForwardTarget.chat(chatId: id),
          [_, final id, final key] => ForwardTarget.channel(
            communityId: id,
            key: key,
          ),
          _ => throw ArgumentError.value(text('to'), 'to'),
        };
        await here((it, id) => it.forward(messageId: id, to: to));
      case 'send again':
        await here((it, id) => it.sendNow(messageId: id));
      case 'recall':
        await here((it, id) => it.recall(messageId: id));
      case 'delete':
        await here((it, id) => it.delete(messageId: id));
      case 'allow the server':
        await here(
          (it, id) => it.answerServerQuestion(messageId: id, allow: true),
        );

      // Their files.
      case 'download':
        await here((it, id) => it.download(messageId: id));
      case 'cancel':
        await here((it, id) => it.cancelDownload(messageId: id));
      case 'thumbnail':
        return (await here((it, id) => it.thumbnail(messageId: id))).length;
      case 'write':
        await here((it, id) async {
          final bytes = await it.media(messageId: id);
          await File(text('path')).writeAsBytes(bytes);
        });
      case 'export':
        await here(
          (it, id) => it.exportAttachment(messageId: id, path: text('path')),
        );
      case 'clear the files of the channels':
        final stored = (await app.settings().storageUse()).conversations;
        final task = await app.settings().clearFiles(
          conversationIds: [
            for (final one in stored)
              if (one.kind == StoredKind.channel) one.conversationId,
          ],
          pictures: true,
          files: true,
        );
        await task.wait();
        task.dispose();
      case final other:
        throw ArgumentError.value(other, 'do');
    }
    return null;
  }

  /// The list of group files, which gets [patience] milliseconds to become
  /// whole.
  Future<List<Json>> _groupFiles(Community community, int patience) async {
    final files = <MessageView>[];
    var hasFiles = false;
    GroupFilesState? state;
    final list = community.groupFiles().listen((changes) {
      for (final change in changes) {
        applyGroupFileChange(files, change);
      }
      hasFiles = true;
    });
    final states = community.groupFilesState().listen((it) => state = it);
    try {
      final watch = Stopwatch()..start();
      while (!hasFiles ||
          state?.older is! OlderFiles_Complete &&
              watch.elapsedMilliseconds < patience) {
        await _pause(20);
      }
      return [for (final file in files) _message(file)];
    } finally {
      unawaited(list.cancel());
      unawaited(states.cancel());
    }
  }
}

/// What somebody changes who runs a community.
CommunityChange _change(Json command) {
  String user() => command['user']! as String;
  return switch (command['change']) {
    'mute' => CommunityChange.mute(
      userId: user(),
      untilMs: command['until']! as int,
    ),
    'unmute' => CommunityChange.unmute(userId: user()),
    'mute all' => CommunityChange.muteAll(muted: command['on']! as bool),
    'add a channel' => CommunityChange.addChannel(
      name: command['name']! as String,
    ),
    'remove a channel' => CommunityChange.removeChannel(
      key: command['key']! as String,
    ),
    'appoint' => CommunityChange.makeAdmin(userId: user()),
    'dismiss' => CommunityChange.revokeAdmin(userId: user()),
    final other => throw ArgumentError.value(other, 'change'),
  };
}

NewContent _content(Json command) {
  String text(String key) => command[key]! as String;
  return switch (command['kind']) {
    'text' => NewContent.text(
      text: text('text'),
      mentions: [
        if (command['everyone'] == true)
          const Mention(target: MentionTarget.everyone(), start: 0, end: 4),
      ],
    ),
    'image' => NewContent.image(
      path: text('path'),
      original: command['original'] == true,
    ),
    'voice' => NewContent.voice(
      path: text('path'),
      durationMs: command['ms']! as int,
      waveform: Uint8List.fromList(const [10, 90, 40, 5, 77]),
    ),
    _ => NewContent.file(path: text('path'), name: text('name')),
  };
}

Json _chat(ChatSummary chat) => {
  'id': chat.chatId,
  'peer': chat.peerUserId,
  'state': chat.state.name,
  'unread': chat.unreadCount,
  'blocked': chat.blocked,
  'alerts': [for (final alert in chat.alerts) alert.name],
  'last': chat.lastMessage?.text,
};

Json _community(CommunityView community) => {
  'id': community.communityId,
  'name': community.name,
  'link': community.link,
  'state': switch (community.state) {
    CommunityState_Member() => 'member',
    CommunityState_Applied() => 'applied',
    _ => 'outside',
  },
  'role': community.role.name,
  // Those that the user is in.
  'channels': {
    for (final channel in community.channels)
      if (channel.access is ChannelAccess_Joined)
        channel.key: {
          'name': channel.name,
          'room': channel.roomId,
          'unread': channel.unread,
        },
  },
};

/// The kind of an item, `says` for telling it from others, and how it is.
Json _item(TimelineItem item) => switch (item) {
  TimelineItem_Message(:final message) => _message(message),
  TimelineItem_Note(:final id) => {'id': id, 'kind': 'note', 'says': ''},
  TimelineItem_Gap(:final id, :final state) => {
    'id': id,
    'kind': 'gap',
    'says': switch (state) {
      GapState_Open() => 'open',
      GapState_Loading() => 'loading',
      GapState_Failed(:final error) => 'failed ${error.code}',
    },
  },
};

Json _message(MessageView message) => {
  'id': message.messageId,
  ...switch (message.content) {
    MessageContent_Text(:final text) => {'kind': 'text', 'says': text},
    MessageContent_Image(:final file, :final width, :final height) => {
      'kind': 'image',
      'says': '${width}x$height',
      ..._file(file),
    },
    MessageContent_Voice(:final file, :final durationMs) => {
      'kind': 'voice',
      'says': '$durationMs ms',
      ..._file(file),
    },
    MessageContent_File(:final file) => {
      'kind': 'file',
      'says': '${file.name} ${file.size}',
      ..._file(file),
    },
    MessageContent_Recalled(:final by) => {'kind': 'recalled', 'says': by.name},
    MessageContent_Unreadable(:final reason) => {
      'kind': 'unreadable',
      'says': reason.name,
    },
    MessageContent_Unvouched(:final reason) => {
      'kind': 'unvouched',
      'says': reason.name,
    },
    MessageContent_Unknown() => {'kind': 'unknown', 'says': ''},
  },
  'mine': message.outgoing,
  'at': message.sentAtMs,
  if (message.sending case final sending?) 'sending': _sending(sending),
  if (message.path case final path?) 'path': path.name,
  if (message.quote case final quote?)
    'quote': switch (quote.quoted) {
      null => null,
      final quoted => '${quoted.kind.name} ${quoted.text}',
    },
  if (message.unproven case final why?) 'unproven': why.name,
  if (message.mentionsMe) 'mentionsMe': true,
  'actions': [for (final action in message.actions) action.name],
};

Json _file(AttachmentInfo file) => {
  'size': file.size?.toInt(),
  'file': switch (file.state) {
    AttachmentState_Remote() => 'remote',
    AttachmentState_Transferring() => 'transferring',
    AttachmentState_Paused() => 'paused',
    AttachmentState_Local() => 'local',
    AttachmentState_Failed(:final error) => 'failed ${error.code}',
    AttachmentState_Gone() => 'gone',
  },
};

String _sending(SendState state) => switch (state) {
  SendState_Sending() => 'sending',
  SendState_Waiting(:final reason) => 'waiting ${reason.name}',
  SendState_AsksForServer() => 'asks',
  SendState_Sent() => 'sent',
  SendState_Delivered() => 'delivered',
  SendState_NotReceived() => 'notReceived',
  SendState_Failed(:final error) => 'failed ${error.code}',
  SendState_NotRecalled(:final error) => 'notRecalled ${error.code}',
};

String _edge(WindowEdge edge) => switch (edge) {
  WindowEdge_More() => 'more',
  WindowEdge_Loading() => 'loading',
  WindowEdge_Failed(:final error) => 'failed ${error.code}',
  WindowEdge_End() => 'end',
};
