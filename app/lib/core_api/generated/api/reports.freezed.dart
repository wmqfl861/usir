// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'reports.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$HandedInSubject {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HandedInSubject);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'HandedInSubject()';
}


}

/// @nodoc
class $HandedInSubjectCopyWith<$Res>  {
$HandedInSubjectCopyWith(HandedInSubject _, $Res Function(HandedInSubject) __);
}


/// Adds pattern-matching-related methods to [HandedInSubject].
extension HandedInSubjectPatterns on HandedInSubject {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( HandedInSubject_Community value)?  community,TResult Function( HandedInSubject_Chat value)?  chat,required TResult orElse(),}){
final _that = this;
switch (_that) {
case HandedInSubject_Community() when community != null:
return community(_that);case HandedInSubject_Chat() when chat != null:
return chat(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( HandedInSubject_Community value)  community,required TResult Function( HandedInSubject_Chat value)  chat,}){
final _that = this;
switch (_that) {
case HandedInSubject_Community():
return community(_that);case HandedInSubject_Chat():
return chat(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( HandedInSubject_Community value)?  community,TResult? Function( HandedInSubject_Chat value)?  chat,}){
final _that = this;
switch (_that) {
case HandedInSubject_Community() when community != null:
return community(_that);case HandedInSubject_Chat() when chat != null:
return chat(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String communityId,  String serverName)?  community,TResult Function( String? chatId)?  chat,required TResult orElse(),}) {final _that = this;
switch (_that) {
case HandedInSubject_Community() when community != null:
return community(_that.communityId,_that.serverName);case HandedInSubject_Chat() when chat != null:
return chat(_that.chatId);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String communityId,  String serverName)  community,required TResult Function( String? chatId)  chat,}) {final _that = this;
switch (_that) {
case HandedInSubject_Community():
return community(_that.communityId,_that.serverName);case HandedInSubject_Chat():
return chat(_that.chatId);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String communityId,  String serverName)?  community,TResult? Function( String? chatId)?  chat,}) {final _that = this;
switch (_that) {
case HandedInSubject_Community() when community != null:
return community(_that.communityId,_that.serverName);case HandedInSubject_Chat() when chat != null:
return chat(_that.chatId);case _:
  return null;

}
}

}

/// @nodoc


class HandedInSubject_Community extends HandedInSubject {
  const HandedInSubject_Community({required this.communityId, required this.serverName}): super._();
  

/// The community. This phone may know nothing of it: the user never
/// was in it, or has deleted it from the phone.
 final  String communityId;
/// The name of the server that it is on, to show.
 final  String serverName;

/// Create a copy of HandedInSubject
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$HandedInSubject_CommunityCopyWith<HandedInSubject_Community> get copyWith => _$HandedInSubject_CommunityCopyWithImpl<HandedInSubject_Community>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HandedInSubject_Community&&(identical(other.communityId, communityId) || other.communityId == communityId)&&(identical(other.serverName, serverName) || other.serverName == serverName));
}


@override
int get hashCode {
    return Object.hash(runtimeType,communityId,serverName);
}

@override
String toString() {
    return 'HandedInSubject.community(communityId: $communityId, serverName: $serverName)';
}


}

/// @nodoc
abstract mixin class $HandedInSubject_CommunityCopyWith<$Res> implements $HandedInSubjectCopyWith<$Res> {
  factory $HandedInSubject_CommunityCopyWith(HandedInSubject_Community value, $Res Function(HandedInSubject_Community) _then) = _$HandedInSubject_CommunityCopyWithImpl;
@useResult
$Res call({
 String communityId, String serverName
});




}
/// @nodoc
class _$HandedInSubject_CommunityCopyWithImpl<$Res>
    implements $HandedInSubject_CommunityCopyWith<$Res> {
  _$HandedInSubject_CommunityCopyWithImpl(this._self, this._then);

  final HandedInSubject_Community _self;
  final $Res Function(HandedInSubject_Community) _then;

/// Create a copy of HandedInSubject
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? communityId = null,Object? serverName = null,}) {
  return _then(HandedInSubject_Community(
communityId: null == communityId ? _self.communityId : communityId // ignore: cast_nullable_to_non_nullable
as String,serverName: null == serverName ? _self.serverName : serverName // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class HandedInSubject_Chat extends HandedInSubject {
  const HandedInSubject_Chat({this.chatId}): super._();
  

/// The chat; `None` when this phone does not have it any more. The
/// app then says no more than that it was a private chat: it must
/// not show the account of somebody whom the user only knew from the
/// member list of a community (`ChatSummary::peer_user_id`).
 final  String? chatId;

/// Create a copy of HandedInSubject
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$HandedInSubject_ChatCopyWith<HandedInSubject_Chat> get copyWith => _$HandedInSubject_ChatCopyWithImpl<HandedInSubject_Chat>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HandedInSubject_Chat&&(identical(other.chatId, chatId) || other.chatId == chatId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,chatId);
}

@override
String toString() {
    return 'HandedInSubject.chat(chatId: $chatId)';
}


}

/// @nodoc
abstract mixin class $HandedInSubject_ChatCopyWith<$Res> implements $HandedInSubjectCopyWith<$Res> {
  factory $HandedInSubject_ChatCopyWith(HandedInSubject_Chat value, $Res Function(HandedInSubject_Chat) _then) = _$HandedInSubject_ChatCopyWithImpl;
@useResult
$Res call({
 String? chatId
});




}
/// @nodoc
class _$HandedInSubject_ChatCopyWithImpl<$Res>
    implements $HandedInSubject_ChatCopyWith<$Res> {
  _$HandedInSubject_ChatCopyWithImpl(this._self, this._then);

  final HandedInSubject_Chat _self;
  final $Res Function(HandedInSubject_Chat) _then;

/// Create a copy of HandedInSubject
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? chatId = freezed,}) {
  return _then(HandedInSubject_Chat(
chatId: freezed == chatId ? _self.chatId : chatId // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc
mixin _$OperatorReportTarget {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is OperatorReportTarget);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'OperatorReportTarget()';
}


}

/// @nodoc
class $OperatorReportTargetCopyWith<$Res>  {
$OperatorReportTargetCopyWith(OperatorReportTarget _, $Res Function(OperatorReportTarget) __);
}


/// Adds pattern-matching-related methods to [OperatorReportTarget].
extension OperatorReportTargetPatterns on OperatorReportTarget {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( OperatorReportTarget_Community value)?  community,TResult Function( OperatorReportTarget_Chat value)?  chat,required TResult orElse(),}){
final _that = this;
switch (_that) {
case OperatorReportTarget_Community() when community != null:
return community(_that);case OperatorReportTarget_Chat() when chat != null:
return chat(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( OperatorReportTarget_Community value)  community,required TResult Function( OperatorReportTarget_Chat value)  chat,}){
final _that = this;
switch (_that) {
case OperatorReportTarget_Community():
return community(_that);case OperatorReportTarget_Chat():
return chat(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( OperatorReportTarget_Community value)?  community,TResult? Function( OperatorReportTarget_Chat value)?  chat,}){
final _that = this;
switch (_that) {
case OperatorReportTarget_Community() when community != null:
return community(_that);case OperatorReportTarget_Chat() when chat != null:
return chat(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String communityId,  List<ChannelMessage> messages)?  community,TResult Function( String chatId,  List<String> messageIds,  bool note)?  chat,required TResult orElse(),}) {final _that = this;
switch (_that) {
case OperatorReportTarget_Community() when community != null:
return community(_that.communityId,_that.messages);case OperatorReportTarget_Chat() when chat != null:
return chat(_that.chatId,_that.messageIds,_that.note);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String communityId,  List<ChannelMessage> messages)  community,required TResult Function( String chatId,  List<String> messageIds,  bool note)  chat,}) {final _that = this;
switch (_that) {
case OperatorReportTarget_Community():
return community(_that.communityId,_that.messages);case OperatorReportTarget_Chat():
return chat(_that.chatId,_that.messageIds,_that.note);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String communityId,  List<ChannelMessage> messages)?  community,TResult? Function( String chatId,  List<String> messageIds,  bool note)?  chat,}) {final _that = this;
switch (_that) {
case OperatorReportTarget_Community() when community != null:
return community(_that.communityId,_that.messages);case OperatorReportTarget_Chat() when chat != null:
return chat(_that.chatId,_that.messageIds,_that.note);case _:
  return null;

}
}

}

/// @nodoc


class OperatorReportTarget_Community extends OperatorReportTarget {
  const OperatorReportTarget_Community({required this.communityId, required  List<ChannelMessage> messages}): _messages = messages,super._();
  

/// The community.
 final  String communityId;
/// The messages that go with the report.
 final  List<ChannelMessage> _messages;
/// The messages that go with the report.
 List<ChannelMessage> get messages {
  if (_messages is EqualUnmodifiableListView) return _messages;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_messages);
}


/// Create a copy of OperatorReportTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$OperatorReportTarget_CommunityCopyWith<OperatorReportTarget_Community> get copyWith => _$OperatorReportTarget_CommunityCopyWithImpl<OperatorReportTarget_Community>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is OperatorReportTarget_Community&&(identical(other.communityId, communityId) || other.communityId == communityId)&&const DeepCollectionEquality().equals(other.messages, _messages));
}


@override
int get hashCode {
    return Object.hash(runtimeType,communityId,const DeepCollectionEquality().hash(_messages));
}

@override
String toString() {
    return 'OperatorReportTarget.community(communityId: $communityId, messages: $messages)';
}


}

/// @nodoc
abstract mixin class $OperatorReportTarget_CommunityCopyWith<$Res> implements $OperatorReportTargetCopyWith<$Res> {
  factory $OperatorReportTarget_CommunityCopyWith(OperatorReportTarget_Community value, $Res Function(OperatorReportTarget_Community) _then) = _$OperatorReportTarget_CommunityCopyWithImpl;
@useResult
$Res call({
 String communityId, List<ChannelMessage> messages
});




}
/// @nodoc
class _$OperatorReportTarget_CommunityCopyWithImpl<$Res>
    implements $OperatorReportTarget_CommunityCopyWith<$Res> {
  _$OperatorReportTarget_CommunityCopyWithImpl(this._self, this._then);

  final OperatorReportTarget_Community _self;
  final $Res Function(OperatorReportTarget_Community) _then;

/// Create a copy of OperatorReportTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? communityId = null,Object? messages = null,}) {
  return _then(OperatorReportTarget_Community(
communityId: null == communityId ? _self.communityId : communityId // ignore: cast_nullable_to_non_nullable
as String,messages: null == messages ? _self._messages : messages // ignore: cast_nullable_to_non_nullable
as List<ChannelMessage>,
  ));
}


}

/// @nodoc


class OperatorReportTarget_Chat extends OperatorReportTarget {
  const OperatorReportTarget_Chat({required this.chatId, required  List<String> messageIds, required this.note}): _messageIds = messageIds,super._();
  

/// The chat (`ChatSummary::chat_id`).
 final  String chatId;
/// The messages that go with the report, by their IDs in the
/// conversation.
 final  List<String> _messageIds;
/// The messages that go with the report, by their IDs in the
/// conversation.
 List<String> get messageIds {
  if (_messageIds is EqualUnmodifiableListView) return _messageIds;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_messageIds);
}

/// Whether the note goes with it that came with the request
/// (`ChatRequest::note`), as long as this account has not accepted
/// the request; from then on the note is a message of the
/// conversation. It counts as one of the messages. No server has
/// it, so the operators read what the user's phone says and are told
/// that nobody else can confirm it; the receipt does not list it.
 final  bool note;

/// Create a copy of OperatorReportTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$OperatorReportTarget_ChatCopyWith<OperatorReportTarget_Chat> get copyWith => _$OperatorReportTarget_ChatCopyWithImpl<OperatorReportTarget_Chat>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is OperatorReportTarget_Chat&&(identical(other.chatId, chatId) || other.chatId == chatId)&&const DeepCollectionEquality().equals(other.messageIds, _messageIds)&&(identical(other.note, note) || other.note == note));
}


@override
int get hashCode {
    return Object.hash(runtimeType,chatId,const DeepCollectionEquality().hash(_messageIds),note);
}

@override
String toString() {
    return 'OperatorReportTarget.chat(chatId: $chatId, messageIds: $messageIds, note: $note)';
}


}

/// @nodoc
abstract mixin class $OperatorReportTarget_ChatCopyWith<$Res> implements $OperatorReportTargetCopyWith<$Res> {
  factory $OperatorReportTarget_ChatCopyWith(OperatorReportTarget_Chat value, $Res Function(OperatorReportTarget_Chat) _then) = _$OperatorReportTarget_ChatCopyWithImpl;
@useResult
$Res call({
 String chatId, List<String> messageIds, bool note
});




}
/// @nodoc
class _$OperatorReportTarget_ChatCopyWithImpl<$Res>
    implements $OperatorReportTarget_ChatCopyWith<$Res> {
  _$OperatorReportTarget_ChatCopyWithImpl(this._self, this._then);

  final OperatorReportTarget_Chat _self;
  final $Res Function(OperatorReportTarget_Chat) _then;

/// Create a copy of OperatorReportTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? chatId = null,Object? messageIds = null,Object? note = null,}) {
  return _then(OperatorReportTarget_Chat(
chatId: null == chatId ? _self.chatId : chatId // ignore: cast_nullable_to_non_nullable
as String,messageIds: null == messageIds ? _self._messageIds : messageIds // ignore: cast_nullable_to_non_nullable
as List<String>,note: null == note ? _self.note : note // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc
mixin _$ReceivedReportListDiff {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReceivedReportListDiff);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ReceivedReportListDiff()';
}


}

/// @nodoc
class $ReceivedReportListDiffCopyWith<$Res>  {
$ReceivedReportListDiffCopyWith(ReceivedReportListDiff _, $Res Function(ReceivedReportListDiff) __);
}


/// Adds pattern-matching-related methods to [ReceivedReportListDiff].
extension ReceivedReportListDiffPatterns on ReceivedReportListDiff {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ReceivedReportListDiff_Reset value)?  reset,TResult Function( ReceivedReportListDiff_Insert value)?  insert,TResult Function( ReceivedReportListDiff_Update value)?  update,TResult Function( ReceivedReportListDiff_Remove value)?  remove,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ReceivedReportListDiff_Reset() when reset != null:
return reset(_that);case ReceivedReportListDiff_Insert() when insert != null:
return insert(_that);case ReceivedReportListDiff_Update() when update != null:
return update(_that);case ReceivedReportListDiff_Remove() when remove != null:
return remove(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ReceivedReportListDiff_Reset value)  reset,required TResult Function( ReceivedReportListDiff_Insert value)  insert,required TResult Function( ReceivedReportListDiff_Update value)  update,required TResult Function( ReceivedReportListDiff_Remove value)  remove,}){
final _that = this;
switch (_that) {
case ReceivedReportListDiff_Reset():
return reset(_that);case ReceivedReportListDiff_Insert():
return insert(_that);case ReceivedReportListDiff_Update():
return update(_that);case ReceivedReportListDiff_Remove():
return remove(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ReceivedReportListDiff_Reset value)?  reset,TResult? Function( ReceivedReportListDiff_Insert value)?  insert,TResult? Function( ReceivedReportListDiff_Update value)?  update,TResult? Function( ReceivedReportListDiff_Remove value)?  remove,}){
final _that = this;
switch (_that) {
case ReceivedReportListDiff_Reset() when reset != null:
return reset(_that);case ReceivedReportListDiff_Insert() when insert != null:
return insert(_that);case ReceivedReportListDiff_Update() when update != null:
return update(_that);case ReceivedReportListDiff_Remove() when remove != null:
return remove(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<ReceivedReport> items)?  reset,TResult Function( int index,  ReceivedReport item)?  insert,TResult Function( int index,  ReceivedReport item)?  update,TResult Function( int index)?  remove,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ReceivedReportListDiff_Reset() when reset != null:
return reset(_that.items);case ReceivedReportListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case ReceivedReportListDiff_Update() when update != null:
return update(_that.index,_that.item);case ReceivedReportListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<ReceivedReport> items)  reset,required TResult Function( int index,  ReceivedReport item)  insert,required TResult Function( int index,  ReceivedReport item)  update,required TResult Function( int index)  remove,}) {final _that = this;
switch (_that) {
case ReceivedReportListDiff_Reset():
return reset(_that.items);case ReceivedReportListDiff_Insert():
return insert(_that.index,_that.item);case ReceivedReportListDiff_Update():
return update(_that.index,_that.item);case ReceivedReportListDiff_Remove():
return remove(_that.index);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<ReceivedReport> items)?  reset,TResult? Function( int index,  ReceivedReport item)?  insert,TResult? Function( int index,  ReceivedReport item)?  update,TResult? Function( int index)?  remove,}) {final _that = this;
switch (_that) {
case ReceivedReportListDiff_Reset() when reset != null:
return reset(_that.items);case ReceivedReportListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case ReceivedReportListDiff_Update() when update != null:
return update(_that.index,_that.item);case ReceivedReportListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return null;

}
}

}

/// @nodoc


class ReceivedReportListDiff_Reset extends ReceivedReportListDiff {
  const ReceivedReportListDiff_Reset({required  List<ReceivedReport> items}): _items = items,super._();
  

/// Every report, in order.
 final  List<ReceivedReport> _items;
/// Every report, in order.
 List<ReceivedReport> get items {
  if (_items is EqualUnmodifiableListView) return _items;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_items);
}


/// Create a copy of ReceivedReportListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ReceivedReportListDiff_ResetCopyWith<ReceivedReportListDiff_Reset> get copyWith => _$ReceivedReportListDiff_ResetCopyWithImpl<ReceivedReportListDiff_Reset>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReceivedReportListDiff_Reset&&const DeepCollectionEquality().equals(other.items, _items));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_items));
}

@override
String toString() {
    return 'ReceivedReportListDiff.reset(items: $items)';
}


}

/// @nodoc
abstract mixin class $ReceivedReportListDiff_ResetCopyWith<$Res> implements $ReceivedReportListDiffCopyWith<$Res> {
  factory $ReceivedReportListDiff_ResetCopyWith(ReceivedReportListDiff_Reset value, $Res Function(ReceivedReportListDiff_Reset) _then) = _$ReceivedReportListDiff_ResetCopyWithImpl;
@useResult
$Res call({
 List<ReceivedReport> items
});




}
/// @nodoc
class _$ReceivedReportListDiff_ResetCopyWithImpl<$Res>
    implements $ReceivedReportListDiff_ResetCopyWith<$Res> {
  _$ReceivedReportListDiff_ResetCopyWithImpl(this._self, this._then);

  final ReceivedReportListDiff_Reset _self;
  final $Res Function(ReceivedReportListDiff_Reset) _then;

/// Create a copy of ReceivedReportListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? items = null,}) {
  return _then(ReceivedReportListDiff_Reset(
items: null == items ? _self._items : items // ignore: cast_nullable_to_non_nullable
as List<ReceivedReport>,
  ));
}


}

/// @nodoc


class ReceivedReportListDiff_Insert extends ReceivedReportListDiff {
  const ReceivedReportListDiff_Insert({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The new report.
 final  ReceivedReport item;

/// Create a copy of ReceivedReportListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ReceivedReportListDiff_InsertCopyWith<ReceivedReportListDiff_Insert> get copyWith => _$ReceivedReportListDiff_InsertCopyWithImpl<ReceivedReportListDiff_Insert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReceivedReportListDiff_Insert&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'ReceivedReportListDiff.insert(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $ReceivedReportListDiff_InsertCopyWith<$Res> implements $ReceivedReportListDiffCopyWith<$Res> {
  factory $ReceivedReportListDiff_InsertCopyWith(ReceivedReportListDiff_Insert value, $Res Function(ReceivedReportListDiff_Insert) _then) = _$ReceivedReportListDiff_InsertCopyWithImpl;
@useResult
$Res call({
 int index, ReceivedReport item
});




}
/// @nodoc
class _$ReceivedReportListDiff_InsertCopyWithImpl<$Res>
    implements $ReceivedReportListDiff_InsertCopyWith<$Res> {
  _$ReceivedReportListDiff_InsertCopyWithImpl(this._self, this._then);

  final ReceivedReportListDiff_Insert _self;
  final $Res Function(ReceivedReportListDiff_Insert) _then;

/// Create a copy of ReceivedReportListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(ReceivedReportListDiff_Insert(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as ReceivedReport,
  ));
}


}

/// @nodoc


class ReceivedReportListDiff_Update extends ReceivedReportListDiff {
  const ReceivedReportListDiff_Update({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The report as it is now.
 final  ReceivedReport item;

/// Create a copy of ReceivedReportListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ReceivedReportListDiff_UpdateCopyWith<ReceivedReportListDiff_Update> get copyWith => _$ReceivedReportListDiff_UpdateCopyWithImpl<ReceivedReportListDiff_Update>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReceivedReportListDiff_Update&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'ReceivedReportListDiff.update(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $ReceivedReportListDiff_UpdateCopyWith<$Res> implements $ReceivedReportListDiffCopyWith<$Res> {
  factory $ReceivedReportListDiff_UpdateCopyWith(ReceivedReportListDiff_Update value, $Res Function(ReceivedReportListDiff_Update) _then) = _$ReceivedReportListDiff_UpdateCopyWithImpl;
@useResult
$Res call({
 int index, ReceivedReport item
});




}
/// @nodoc
class _$ReceivedReportListDiff_UpdateCopyWithImpl<$Res>
    implements $ReceivedReportListDiff_UpdateCopyWith<$Res> {
  _$ReceivedReportListDiff_UpdateCopyWithImpl(this._self, this._then);

  final ReceivedReportListDiff_Update _self;
  final $Res Function(ReceivedReportListDiff_Update) _then;

/// Create a copy of ReceivedReportListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(ReceivedReportListDiff_Update(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as ReceivedReport,
  ));
}


}

/// @nodoc


class ReceivedReportListDiff_Remove extends ReceivedReportListDiff {
  const ReceivedReportListDiff_Remove({required this.index}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;

/// Create a copy of ReceivedReportListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ReceivedReportListDiff_RemoveCopyWith<ReceivedReportListDiff_Remove> get copyWith => _$ReceivedReportListDiff_RemoveCopyWithImpl<ReceivedReportListDiff_Remove>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReceivedReportListDiff_Remove&&(identical(other.index, index) || other.index == index));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index);
}

@override
String toString() {
    return 'ReceivedReportListDiff.remove(index: $index)';
}


}

/// @nodoc
abstract mixin class $ReceivedReportListDiff_RemoveCopyWith<$Res> implements $ReceivedReportListDiffCopyWith<$Res> {
  factory $ReceivedReportListDiff_RemoveCopyWith(ReceivedReportListDiff_Remove value, $Res Function(ReceivedReportListDiff_Remove) _then) = _$ReceivedReportListDiff_RemoveCopyWithImpl;
@useResult
$Res call({
 int index
});




}
/// @nodoc
class _$ReceivedReportListDiff_RemoveCopyWithImpl<$Res>
    implements $ReceivedReportListDiff_RemoveCopyWith<$Res> {
  _$ReceivedReportListDiff_RemoveCopyWithImpl(this._self, this._then);

  final ReceivedReportListDiff_Remove _self;
  final $Res Function(ReceivedReportListDiff_Remove) _then;

/// Create a copy of ReceivedReportListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,}) {
  return _then(ReceivedReportListDiff_Remove(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc
mixin _$ReportDelivery {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReportDelivery);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ReportDelivery()';
}


}

/// @nodoc
class $ReportDeliveryCopyWith<$Res>  {
$ReportDeliveryCopyWith(ReportDelivery _, $Res Function(ReportDelivery) __);
}


/// Adds pattern-matching-related methods to [ReportDelivery].
extension ReportDeliveryPatterns on ReportDelivery {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ReportDelivery_Waiting value)?  waiting,TResult Function( ReportDelivery_Sent value)?  sent,TResult Function( ReportDelivery_Arrived value)?  arrived,TResult Function( ReportDelivery_HeldBack value)?  heldBack,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ReportDelivery_Waiting() when waiting != null:
return waiting(_that);case ReportDelivery_Sent() when sent != null:
return sent(_that);case ReportDelivery_Arrived() when arrived != null:
return arrived(_that);case ReportDelivery_HeldBack() when heldBack != null:
return heldBack(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ReportDelivery_Waiting value)  waiting,required TResult Function( ReportDelivery_Sent value)  sent,required TResult Function( ReportDelivery_Arrived value)  arrived,required TResult Function( ReportDelivery_HeldBack value)  heldBack,}){
final _that = this;
switch (_that) {
case ReportDelivery_Waiting():
return waiting(_that);case ReportDelivery_Sent():
return sent(_that);case ReportDelivery_Arrived():
return arrived(_that);case ReportDelivery_HeldBack():
return heldBack(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ReportDelivery_Waiting value)?  waiting,TResult? Function( ReportDelivery_Sent value)?  sent,TResult? Function( ReportDelivery_Arrived value)?  arrived,TResult? Function( ReportDelivery_HeldBack value)?  heldBack,}){
final _that = this;
switch (_that) {
case ReportDelivery_Waiting() when waiting != null:
return waiting(_that);case ReportDelivery_Sent() when sent != null:
return sent(_that);case ReportDelivery_Arrived() when arrived != null:
return arrived(_that);case ReportDelivery_HeldBack() when heldBack != null:
return heldBack(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  waiting,TResult Function()?  sent,TResult Function()?  arrived,TResult Function( UsirError error)?  heldBack,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ReportDelivery_Waiting() when waiting != null:
return waiting();case ReportDelivery_Sent() when sent != null:
return sent();case ReportDelivery_Arrived() when arrived != null:
return arrived();case ReportDelivery_HeldBack() when heldBack != null:
return heldBack(_that.error);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  waiting,required TResult Function()  sent,required TResult Function()  arrived,required TResult Function( UsirError error)  heldBack,}) {final _that = this;
switch (_that) {
case ReportDelivery_Waiting():
return waiting();case ReportDelivery_Sent():
return sent();case ReportDelivery_Arrived():
return arrived();case ReportDelivery_HeldBack():
return heldBack(_that.error);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  waiting,TResult? Function()?  sent,TResult? Function()?  arrived,TResult? Function( UsirError error)?  heldBack,}) {final _that = this;
switch (_that) {
case ReportDelivery_Waiting() when waiting != null:
return waiting();case ReportDelivery_Sent() when sent != null:
return sent();case ReportDelivery_Arrived() when arrived != null:
return arrived();case ReportDelivery_HeldBack() when heldBack != null:
return heldBack(_that.error);case _:
  return null;

}
}

}

/// @nodoc


class ReportDelivery_Waiting extends ReportDelivery {
  const ReportDelivery_Waiting(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReportDelivery_Waiting);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ReportDelivery.waiting()';
}


}




/// @nodoc


class ReportDelivery_Sent extends ReportDelivery {
  const ReportDelivery_Sent(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReportDelivery_Sent);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ReportDelivery.sent()';
}


}




/// @nodoc


class ReportDelivery_Arrived extends ReportDelivery {
  const ReportDelivery_Arrived(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReportDelivery_Arrived);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ReportDelivery.arrived()';
}


}




/// @nodoc


class ReportDelivery_HeldBack extends ReportDelivery {
  const ReportDelivery_HeldBack({required this.error}): super._();
  

/// Why, with one of the codes under "Who gets the earlier messages"
/// in [`crate::api::community`]. For `USIR_COMMUNITY_IDENTITY_CHANGED`
/// and `USIR_COMMUNITY_IDENTITY_NO_RECORD` the app says that this
/// person did not get the report and why, and calls
/// `Community::confirm_recipient` once the user is sure of them. The
/// other reasons pass by themselves or not at all.
 final  UsirError error;

/// Create a copy of ReportDelivery
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ReportDelivery_HeldBackCopyWith<ReportDelivery_HeldBack> get copyWith => _$ReportDelivery_HeldBackCopyWithImpl<ReportDelivery_HeldBack>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReportDelivery_HeldBack&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode {
    return Object.hash(runtimeType,error);
}

@override
String toString() {
    return 'ReportDelivery.heldBack(error: $error)';
}


}

/// @nodoc
abstract mixin class $ReportDelivery_HeldBackCopyWith<$Res> implements $ReportDeliveryCopyWith<$Res> {
  factory $ReportDelivery_HeldBackCopyWith(ReportDelivery_HeldBack value, $Res Function(ReportDelivery_HeldBack) _then) = _$ReportDelivery_HeldBackCopyWithImpl;
@useResult
$Res call({
 UsirError error
});




}
/// @nodoc
class _$ReportDelivery_HeldBackCopyWithImpl<$Res>
    implements $ReportDelivery_HeldBackCopyWith<$Res> {
  _$ReportDelivery_HeldBackCopyWithImpl(this._self, this._then);

  final ReportDelivery_HeldBack _self;
  final $Res Function(ReportDelivery_HeldBack) _then;

/// Create a copy of ReportDelivery
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(ReportDelivery_HeldBack(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as UsirError,
  ));
}


}

/// @nodoc
mixin _$ReportTarget {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReportTarget);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ReportTarget()';
}


}

/// @nodoc
class $ReportTargetCopyWith<$Res>  {
$ReportTargetCopyWith(ReportTarget _, $Res Function(ReportTarget) __);
}


/// Adds pattern-matching-related methods to [ReportTarget].
extension ReportTargetPatterns on ReportTarget {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ReportTarget_Member value)?  member,TResult Function( ReportTarget_Message value)?  message,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ReportTarget_Member() when member != null:
return member(_that);case ReportTarget_Message() when message != null:
return message(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ReportTarget_Member value)  member,required TResult Function( ReportTarget_Message value)  message,}){
final _that = this;
switch (_that) {
case ReportTarget_Member():
return member(_that);case ReportTarget_Message():
return message(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ReportTarget_Member value)?  member,TResult? Function( ReportTarget_Message value)?  message,}){
final _that = this;
switch (_that) {
case ReportTarget_Member() when member != null:
return member(_that);case ReportTarget_Message() when message != null:
return message(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String handle)?  member,TResult Function( ChannelMessage message)?  message,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ReportTarget_Member() when member != null:
return member(_that.handle);case ReportTarget_Message() when message != null:
return message(_that.message);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String handle)  member,required TResult Function( ChannelMessage message)  message,}) {final _that = this;
switch (_that) {
case ReportTarget_Member():
return member(_that.handle);case ReportTarget_Message():
return message(_that.message);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String handle)?  member,TResult? Function( ChannelMessage message)?  message,}) {final _that = this;
switch (_that) {
case ReportTarget_Member() when member != null:
return member(_that.handle);case ReportTarget_Message() when message != null:
return message(_that.message);case _:
  return null;

}
}

}

/// @nodoc


class ReportTarget_Member extends ReportTarget {
  const ReportTarget_Member({required this.handle}): super._();
  

/// Their handle (`MemberEntry::handle`, `MessageSender::member_id`);
/// also of somebody who has left since.
 final  String handle;

/// Create a copy of ReportTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ReportTarget_MemberCopyWith<ReportTarget_Member> get copyWith => _$ReportTarget_MemberCopyWithImpl<ReportTarget_Member>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReportTarget_Member&&(identical(other.handle, handle) || other.handle == handle));
}


@override
int get hashCode {
    return Object.hash(runtimeType,handle);
}

@override
String toString() {
    return 'ReportTarget.member(handle: $handle)';
}


}

/// @nodoc
abstract mixin class $ReportTarget_MemberCopyWith<$Res> implements $ReportTargetCopyWith<$Res> {
  factory $ReportTarget_MemberCopyWith(ReportTarget_Member value, $Res Function(ReportTarget_Member) _then) = _$ReportTarget_MemberCopyWithImpl;
@useResult
$Res call({
 String handle
});




}
/// @nodoc
class _$ReportTarget_MemberCopyWithImpl<$Res>
    implements $ReportTarget_MemberCopyWith<$Res> {
  _$ReportTarget_MemberCopyWithImpl(this._self, this._then);

  final ReportTarget_Member _self;
  final $Res Function(ReportTarget_Member) _then;

/// Create a copy of ReportTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? handle = null,}) {
  return _then(ReportTarget_Member(
handle: null == handle ? _self.handle : handle // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class ReportTarget_Message extends ReportTarget {
  const ReportTarget_Message({required this.message}): super._();
  

/// The message.
 final  ChannelMessage message;

/// Create a copy of ReportTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ReportTarget_MessageCopyWith<ReportTarget_Message> get copyWith => _$ReportTarget_MessageCopyWithImpl<ReportTarget_Message>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ReportTarget_Message&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode {
    return Object.hash(runtimeType,message);
}

@override
String toString() {
    return 'ReportTarget.message(message: $message)';
}


}

/// @nodoc
abstract mixin class $ReportTarget_MessageCopyWith<$Res> implements $ReportTargetCopyWith<$Res> {
  factory $ReportTarget_MessageCopyWith(ReportTarget_Message value, $Res Function(ReportTarget_Message) _then) = _$ReportTarget_MessageCopyWithImpl;
@useResult
$Res call({
 ChannelMessage message
});




}
/// @nodoc
class _$ReportTarget_MessageCopyWithImpl<$Res>
    implements $ReportTarget_MessageCopyWith<$Res> {
  _$ReportTarget_MessageCopyWithImpl(this._self, this._then);

  final ReportTarget_Message _self;
  final $Res Function(ReportTarget_Message) _then;

/// Create a copy of ReportTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(ReportTarget_Message(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as ChannelMessage,
  ));
}


}

// dart format on
