// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'chats.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$ChatListDiff {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChatListDiff);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ChatListDiff()';
}


}

/// @nodoc
class $ChatListDiffCopyWith<$Res>  {
$ChatListDiffCopyWith(ChatListDiff _, $Res Function(ChatListDiff) __);
}


/// Adds pattern-matching-related methods to [ChatListDiff].
extension ChatListDiffPatterns on ChatListDiff {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ChatListDiff_Reset value)?  reset,TResult Function( ChatListDiff_Insert value)?  insert,TResult Function( ChatListDiff_Update value)?  update,TResult Function( ChatListDiff_Remove value)?  remove,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ChatListDiff_Reset() when reset != null:
return reset(_that);case ChatListDiff_Insert() when insert != null:
return insert(_that);case ChatListDiff_Update() when update != null:
return update(_that);case ChatListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ChatListDiff_Reset value)  reset,required TResult Function( ChatListDiff_Insert value)  insert,required TResult Function( ChatListDiff_Update value)  update,required TResult Function( ChatListDiff_Remove value)  remove,}){
final _that = this;
switch (_that) {
case ChatListDiff_Reset():
return reset(_that);case ChatListDiff_Insert():
return insert(_that);case ChatListDiff_Update():
return update(_that);case ChatListDiff_Remove():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ChatListDiff_Reset value)?  reset,TResult? Function( ChatListDiff_Insert value)?  insert,TResult? Function( ChatListDiff_Update value)?  update,TResult? Function( ChatListDiff_Remove value)?  remove,}){
final _that = this;
switch (_that) {
case ChatListDiff_Reset() when reset != null:
return reset(_that);case ChatListDiff_Insert() when insert != null:
return insert(_that);case ChatListDiff_Update() when update != null:
return update(_that);case ChatListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<ChatSummary> items)?  reset,TResult Function( int index,  ChatSummary item)?  insert,TResult Function( int index,  ChatSummary item)?  update,TResult Function( int index)?  remove,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ChatListDiff_Reset() when reset != null:
return reset(_that.items);case ChatListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case ChatListDiff_Update() when update != null:
return update(_that.index,_that.item);case ChatListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<ChatSummary> items)  reset,required TResult Function( int index,  ChatSummary item)  insert,required TResult Function( int index,  ChatSummary item)  update,required TResult Function( int index)  remove,}) {final _that = this;
switch (_that) {
case ChatListDiff_Reset():
return reset(_that.items);case ChatListDiff_Insert():
return insert(_that.index,_that.item);case ChatListDiff_Update():
return update(_that.index,_that.item);case ChatListDiff_Remove():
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<ChatSummary> items)?  reset,TResult? Function( int index,  ChatSummary item)?  insert,TResult? Function( int index,  ChatSummary item)?  update,TResult? Function( int index)?  remove,}) {final _that = this;
switch (_that) {
case ChatListDiff_Reset() when reset != null:
return reset(_that.items);case ChatListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case ChatListDiff_Update() when update != null:
return update(_that.index,_that.item);case ChatListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return null;

}
}

}

/// @nodoc


class ChatListDiff_Reset extends ChatListDiff {
  const ChatListDiff_Reset({required  List<ChatSummary> items}): _items = items,super._();
  

/// Every chat, in order.
 final  List<ChatSummary> _items;
/// Every chat, in order.
 List<ChatSummary> get items {
  if (_items is EqualUnmodifiableListView) return _items;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_items);
}


/// Create a copy of ChatListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ChatListDiff_ResetCopyWith<ChatListDiff_Reset> get copyWith => _$ChatListDiff_ResetCopyWithImpl<ChatListDiff_Reset>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChatListDiff_Reset&&const DeepCollectionEquality().equals(other.items, _items));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_items));
}

@override
String toString() {
    return 'ChatListDiff.reset(items: $items)';
}


}

/// @nodoc
abstract mixin class $ChatListDiff_ResetCopyWith<$Res> implements $ChatListDiffCopyWith<$Res> {
  factory $ChatListDiff_ResetCopyWith(ChatListDiff_Reset value, $Res Function(ChatListDiff_Reset) _then) = _$ChatListDiff_ResetCopyWithImpl;
@useResult
$Res call({
 List<ChatSummary> items
});




}
/// @nodoc
class _$ChatListDiff_ResetCopyWithImpl<$Res>
    implements $ChatListDiff_ResetCopyWith<$Res> {
  _$ChatListDiff_ResetCopyWithImpl(this._self, this._then);

  final ChatListDiff_Reset _self;
  final $Res Function(ChatListDiff_Reset) _then;

/// Create a copy of ChatListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? items = null,}) {
  return _then(ChatListDiff_Reset(
items: null == items ? _self._items : items // ignore: cast_nullable_to_non_nullable
as List<ChatSummary>,
  ));
}


}

/// @nodoc


class ChatListDiff_Insert extends ChatListDiff {
  const ChatListDiff_Insert({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The new chat.
 final  ChatSummary item;

/// Create a copy of ChatListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ChatListDiff_InsertCopyWith<ChatListDiff_Insert> get copyWith => _$ChatListDiff_InsertCopyWithImpl<ChatListDiff_Insert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChatListDiff_Insert&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'ChatListDiff.insert(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $ChatListDiff_InsertCopyWith<$Res> implements $ChatListDiffCopyWith<$Res> {
  factory $ChatListDiff_InsertCopyWith(ChatListDiff_Insert value, $Res Function(ChatListDiff_Insert) _then) = _$ChatListDiff_InsertCopyWithImpl;
@useResult
$Res call({
 int index, ChatSummary item
});




}
/// @nodoc
class _$ChatListDiff_InsertCopyWithImpl<$Res>
    implements $ChatListDiff_InsertCopyWith<$Res> {
  _$ChatListDiff_InsertCopyWithImpl(this._self, this._then);

  final ChatListDiff_Insert _self;
  final $Res Function(ChatListDiff_Insert) _then;

/// Create a copy of ChatListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(ChatListDiff_Insert(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as ChatSummary,
  ));
}


}

/// @nodoc


class ChatListDiff_Update extends ChatListDiff {
  const ChatListDiff_Update({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The chat as it is now.
 final  ChatSummary item;

/// Create a copy of ChatListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ChatListDiff_UpdateCopyWith<ChatListDiff_Update> get copyWith => _$ChatListDiff_UpdateCopyWithImpl<ChatListDiff_Update>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChatListDiff_Update&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'ChatListDiff.update(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $ChatListDiff_UpdateCopyWith<$Res> implements $ChatListDiffCopyWith<$Res> {
  factory $ChatListDiff_UpdateCopyWith(ChatListDiff_Update value, $Res Function(ChatListDiff_Update) _then) = _$ChatListDiff_UpdateCopyWithImpl;
@useResult
$Res call({
 int index, ChatSummary item
});




}
/// @nodoc
class _$ChatListDiff_UpdateCopyWithImpl<$Res>
    implements $ChatListDiff_UpdateCopyWith<$Res> {
  _$ChatListDiff_UpdateCopyWithImpl(this._self, this._then);

  final ChatListDiff_Update _self;
  final $Res Function(ChatListDiff_Update) _then;

/// Create a copy of ChatListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(ChatListDiff_Update(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as ChatSummary,
  ));
}


}

/// @nodoc


class ChatListDiff_Remove extends ChatListDiff {
  const ChatListDiff_Remove({required this.index}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;

/// Create a copy of ChatListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ChatListDiff_RemoveCopyWith<ChatListDiff_Remove> get copyWith => _$ChatListDiff_RemoveCopyWithImpl<ChatListDiff_Remove>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChatListDiff_Remove&&(identical(other.index, index) || other.index == index));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index);
}

@override
String toString() {
    return 'ChatListDiff.remove(index: $index)';
}


}

/// @nodoc
abstract mixin class $ChatListDiff_RemoveCopyWith<$Res> implements $ChatListDiffCopyWith<$Res> {
  factory $ChatListDiff_RemoveCopyWith(ChatListDiff_Remove value, $Res Function(ChatListDiff_Remove) _then) = _$ChatListDiff_RemoveCopyWithImpl;
@useResult
$Res call({
 int index
});




}
/// @nodoc
class _$ChatListDiff_RemoveCopyWithImpl<$Res>
    implements $ChatListDiff_RemoveCopyWith<$Res> {
  _$ChatListDiff_RemoveCopyWithImpl(this._self, this._then);

  final ChatListDiff_Remove _self;
  final $Res Function(ChatListDiff_Remove) _then;

/// Create a copy of ChatListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,}) {
  return _then(ChatListDiff_Remove(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc
mixin _$ChatTarget {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChatTarget);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ChatTarget()';
}


}

/// @nodoc
class $ChatTargetCopyWith<$Res>  {
$ChatTargetCopyWith(ChatTarget _, $Res Function(ChatTarget) __);
}


/// Adds pattern-matching-related methods to [ChatTarget].
extension ChatTargetPatterns on ChatTarget {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ChatTarget_User value)?  user,TResult Function( ChatTarget_Member value)?  member,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ChatTarget_User() when user != null:
return user(_that);case ChatTarget_Member() when member != null:
return member(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ChatTarget_User value)  user,required TResult Function( ChatTarget_Member value)  member,}){
final _that = this;
switch (_that) {
case ChatTarget_User():
return user(_that);case ChatTarget_Member():
return member(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ChatTarget_User value)?  user,TResult? Function( ChatTarget_Member value)?  member,}){
final _that = this;
switch (_that) {
case ChatTarget_User() when user != null:
return user(_that);case ChatTarget_Member() when member != null:
return member(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String userId)?  user,TResult Function( String communityId,  String memberId)?  member,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ChatTarget_User() when user != null:
return user(_that.userId);case ChatTarget_Member() when member != null:
return member(_that.communityId,_that.memberId);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String userId)  user,required TResult Function( String communityId,  String memberId)  member,}) {final _that = this;
switch (_that) {
case ChatTarget_User():
return user(_that.userId);case ChatTarget_Member():
return member(_that.communityId,_that.memberId);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String userId)?  user,TResult? Function( String communityId,  String memberId)?  member,}) {final _that = this;
switch (_that) {
case ChatTarget_User() when user != null:
return user(_that.userId);case ChatTarget_Member() when member != null:
return member(_that.communityId,_that.memberId);case _:
  return null;

}
}

}

/// @nodoc


class ChatTarget_User extends ChatTarget {
  const ChatTarget_User({required this.userId}): super._();
  

/// The account.
 final  String userId;

/// Create a copy of ChatTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ChatTarget_UserCopyWith<ChatTarget_User> get copyWith => _$ChatTarget_UserCopyWithImpl<ChatTarget_User>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChatTarget_User&&(identical(other.userId, userId) || other.userId == userId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId);
}

@override
String toString() {
    return 'ChatTarget.user(userId: $userId)';
}


}

/// @nodoc
abstract mixin class $ChatTarget_UserCopyWith<$Res> implements $ChatTargetCopyWith<$Res> {
  factory $ChatTarget_UserCopyWith(ChatTarget_User value, $Res Function(ChatTarget_User) _then) = _$ChatTarget_UserCopyWithImpl;
@useResult
$Res call({
 String userId
});




}
/// @nodoc
class _$ChatTarget_UserCopyWithImpl<$Res>
    implements $ChatTarget_UserCopyWith<$Res> {
  _$ChatTarget_UserCopyWithImpl(this._self, this._then);

  final ChatTarget_User _self;
  final $Res Function(ChatTarget_User) _then;

/// Create a copy of ChatTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,}) {
  return _then(ChatTarget_User(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class ChatTarget_Member extends ChatTarget {
  const ChatTarget_Member({required this.communityId, required this.memberId}): super._();
  

/// The community.
 final  String communityId;
/// The member's opaque identifier in the community's member list:
/// the `handle` of its entry in the list that `Community::members`
/// (WP6) gives.
 final  String memberId;

/// Create a copy of ChatTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ChatTarget_MemberCopyWith<ChatTarget_Member> get copyWith => _$ChatTarget_MemberCopyWithImpl<ChatTarget_Member>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChatTarget_Member&&(identical(other.communityId, communityId) || other.communityId == communityId)&&(identical(other.memberId, memberId) || other.memberId == memberId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,communityId,memberId);
}

@override
String toString() {
    return 'ChatTarget.member(communityId: $communityId, memberId: $memberId)';
}


}

/// @nodoc
abstract mixin class $ChatTarget_MemberCopyWith<$Res> implements $ChatTargetCopyWith<$Res> {
  factory $ChatTarget_MemberCopyWith(ChatTarget_Member value, $Res Function(ChatTarget_Member) _then) = _$ChatTarget_MemberCopyWithImpl;
@useResult
$Res call({
 String communityId, String memberId
});




}
/// @nodoc
class _$ChatTarget_MemberCopyWithImpl<$Res>
    implements $ChatTarget_MemberCopyWith<$Res> {
  _$ChatTarget_MemberCopyWithImpl(this._self, this._then);

  final ChatTarget_Member _self;
  final $Res Function(ChatTarget_Member) _then;

/// Create a copy of ChatTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? communityId = null,Object? memberId = null,}) {
  return _then(ChatTarget_Member(
communityId: null == communityId ? _self.communityId : communityId // ignore: cast_nullable_to_non_nullable
as String,memberId: null == memberId ? _self.memberId : memberId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
