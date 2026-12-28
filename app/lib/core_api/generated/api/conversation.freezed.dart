// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'conversation.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$AttachmentState {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is AttachmentState);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'AttachmentState()';
}


}

/// @nodoc
class $AttachmentStateCopyWith<$Res>  {
$AttachmentStateCopyWith(AttachmentState _, $Res Function(AttachmentState) __);
}


/// Adds pattern-matching-related methods to [AttachmentState].
extension AttachmentStatePatterns on AttachmentState {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( AttachmentState_Remote value)?  remote,TResult Function( AttachmentState_Transferring value)?  transferring,TResult Function( AttachmentState_Paused value)?  paused,TResult Function( AttachmentState_Local value)?  local,TResult Function( AttachmentState_Failed value)?  failed,TResult Function( AttachmentState_Gone value)?  gone,required TResult orElse(),}){
final _that = this;
switch (_that) {
case AttachmentState_Remote() when remote != null:
return remote(_that);case AttachmentState_Transferring() when transferring != null:
return transferring(_that);case AttachmentState_Paused() when paused != null:
return paused(_that);case AttachmentState_Local() when local != null:
return local(_that);case AttachmentState_Failed() when failed != null:
return failed(_that);case AttachmentState_Gone() when gone != null:
return gone(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( AttachmentState_Remote value)  remote,required TResult Function( AttachmentState_Transferring value)  transferring,required TResult Function( AttachmentState_Paused value)  paused,required TResult Function( AttachmentState_Local value)  local,required TResult Function( AttachmentState_Failed value)  failed,required TResult Function( AttachmentState_Gone value)  gone,}){
final _that = this;
switch (_that) {
case AttachmentState_Remote():
return remote(_that);case AttachmentState_Transferring():
return transferring(_that);case AttachmentState_Paused():
return paused(_that);case AttachmentState_Local():
return local(_that);case AttachmentState_Failed():
return failed(_that);case AttachmentState_Gone():
return gone(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( AttachmentState_Remote value)?  remote,TResult? Function( AttachmentState_Transferring value)?  transferring,TResult? Function( AttachmentState_Paused value)?  paused,TResult? Function( AttachmentState_Local value)?  local,TResult? Function( AttachmentState_Failed value)?  failed,TResult? Function( AttachmentState_Gone value)?  gone,}){
final _that = this;
switch (_that) {
case AttachmentState_Remote() when remote != null:
return remote(_that);case AttachmentState_Transferring() when transferring != null:
return transferring(_that);case AttachmentState_Paused() when paused != null:
return paused(_that);case AttachmentState_Local() when local != null:
return local(_that);case AttachmentState_Failed() when failed != null:
return failed(_that);case AttachmentState_Gone() when gone != null:
return gone(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  remote,TResult Function()?  transferring,TResult Function()?  paused,TResult Function()?  local,TResult Function( UsirError error)?  failed,TResult Function()?  gone,required TResult orElse(),}) {final _that = this;
switch (_that) {
case AttachmentState_Remote() when remote != null:
return remote();case AttachmentState_Transferring() when transferring != null:
return transferring();case AttachmentState_Paused() when paused != null:
return paused();case AttachmentState_Local() when local != null:
return local();case AttachmentState_Failed() when failed != null:
return failed(_that.error);case AttachmentState_Gone() when gone != null:
return gone();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  remote,required TResult Function()  transferring,required TResult Function()  paused,required TResult Function()  local,required TResult Function( UsirError error)  failed,required TResult Function()  gone,}) {final _that = this;
switch (_that) {
case AttachmentState_Remote():
return remote();case AttachmentState_Transferring():
return transferring();case AttachmentState_Paused():
return paused();case AttachmentState_Local():
return local();case AttachmentState_Failed():
return failed(_that.error);case AttachmentState_Gone():
return gone();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  remote,TResult? Function()?  transferring,TResult? Function()?  paused,TResult? Function()?  local,TResult? Function( UsirError error)?  failed,TResult? Function()?  gone,}) {final _that = this;
switch (_that) {
case AttachmentState_Remote() when remote != null:
return remote();case AttachmentState_Transferring() when transferring != null:
return transferring();case AttachmentState_Paused() when paused != null:
return paused();case AttachmentState_Local() when local != null:
return local();case AttachmentState_Failed() when failed != null:
return failed(_that.error);case AttachmentState_Gone() when gone != null:
return gone();case _:
  return null;

}
}

}

/// @nodoc


class AttachmentState_Remote extends AttachmentState {
  const AttachmentState_Remote(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is AttachmentState_Remote);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'AttachmentState.remote()';
}


}




/// @nodoc


class AttachmentState_Transferring extends AttachmentState {
  const AttachmentState_Transferring(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is AttachmentState_Transferring);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'AttachmentState.transferring()';
}


}




/// @nodoc


class AttachmentState_Paused extends AttachmentState {
  const AttachmentState_Paused(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is AttachmentState_Paused);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'AttachmentState.paused()';
}


}




/// @nodoc


class AttachmentState_Local extends AttachmentState {
  const AttachmentState_Local(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is AttachmentState_Local);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'AttachmentState.local()';
}


}




/// @nodoc


class AttachmentState_Failed extends AttachmentState {
  const AttachmentState_Failed({required this.error}): super._();
  

/// Why.
 final  UsirError error;

/// Create a copy of AttachmentState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$AttachmentState_FailedCopyWith<AttachmentState_Failed> get copyWith => _$AttachmentState_FailedCopyWithImpl<AttachmentState_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is AttachmentState_Failed&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode {
    return Object.hash(runtimeType,error);
}

@override
String toString() {
    return 'AttachmentState.failed(error: $error)';
}


}

/// @nodoc
abstract mixin class $AttachmentState_FailedCopyWith<$Res> implements $AttachmentStateCopyWith<$Res> {
  factory $AttachmentState_FailedCopyWith(AttachmentState_Failed value, $Res Function(AttachmentState_Failed) _then) = _$AttachmentState_FailedCopyWithImpl;
@useResult
$Res call({
 UsirError error
});




}
/// @nodoc
class _$AttachmentState_FailedCopyWithImpl<$Res>
    implements $AttachmentState_FailedCopyWith<$Res> {
  _$AttachmentState_FailedCopyWithImpl(this._self, this._then);

  final AttachmentState_Failed _self;
  final $Res Function(AttachmentState_Failed) _then;

/// Create a copy of AttachmentState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(AttachmentState_Failed(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as UsirError,
  ));
}


}

/// @nodoc


class AttachmentState_Gone extends AttachmentState {
  const AttachmentState_Gone(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is AttachmentState_Gone);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'AttachmentState.gone()';
}


}




/// @nodoc
mixin _$ForwardTarget {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ForwardTarget);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ForwardTarget()';
}


}

/// @nodoc
class $ForwardTargetCopyWith<$Res>  {
$ForwardTargetCopyWith(ForwardTarget _, $Res Function(ForwardTarget) __);
}


/// Adds pattern-matching-related methods to [ForwardTarget].
extension ForwardTargetPatterns on ForwardTarget {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ForwardTarget_Chat value)?  chat,TResult Function( ForwardTarget_Channel value)?  channel,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ForwardTarget_Chat() when chat != null:
return chat(_that);case ForwardTarget_Channel() when channel != null:
return channel(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ForwardTarget_Chat value)  chat,required TResult Function( ForwardTarget_Channel value)  channel,}){
final _that = this;
switch (_that) {
case ForwardTarget_Chat():
return chat(_that);case ForwardTarget_Channel():
return channel(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ForwardTarget_Chat value)?  chat,TResult? Function( ForwardTarget_Channel value)?  channel,}){
final _that = this;
switch (_that) {
case ForwardTarget_Chat() when chat != null:
return chat(_that);case ForwardTarget_Channel() when channel != null:
return channel(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String chatId)?  chat,TResult Function( String communityId,  String key)?  channel,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ForwardTarget_Chat() when chat != null:
return chat(_that.chatId);case ForwardTarget_Channel() when channel != null:
return channel(_that.communityId,_that.key);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String chatId)  chat,required TResult Function( String communityId,  String key)  channel,}) {final _that = this;
switch (_that) {
case ForwardTarget_Chat():
return chat(_that.chatId);case ForwardTarget_Channel():
return channel(_that.communityId,_that.key);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String chatId)?  chat,TResult? Function( String communityId,  String key)?  channel,}) {final _that = this;
switch (_that) {
case ForwardTarget_Chat() when chat != null:
return chat(_that.chatId);case ForwardTarget_Channel() when channel != null:
return channel(_that.communityId,_that.key);case _:
  return null;

}
}

}

/// @nodoc


class ForwardTarget_Chat extends ForwardTarget {
  const ForwardTarget_Chat({required this.chatId}): super._();
  

/// The chat (`ChatSummary::chat_id`).
 final  String chatId;

/// Create a copy of ForwardTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ForwardTarget_ChatCopyWith<ForwardTarget_Chat> get copyWith => _$ForwardTarget_ChatCopyWithImpl<ForwardTarget_Chat>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ForwardTarget_Chat&&(identical(other.chatId, chatId) || other.chatId == chatId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,chatId);
}

@override
String toString() {
    return 'ForwardTarget.chat(chatId: $chatId)';
}


}

/// @nodoc
abstract mixin class $ForwardTarget_ChatCopyWith<$Res> implements $ForwardTargetCopyWith<$Res> {
  factory $ForwardTarget_ChatCopyWith(ForwardTarget_Chat value, $Res Function(ForwardTarget_Chat) _then) = _$ForwardTarget_ChatCopyWithImpl;
@useResult
$Res call({
 String chatId
});




}
/// @nodoc
class _$ForwardTarget_ChatCopyWithImpl<$Res>
    implements $ForwardTarget_ChatCopyWith<$Res> {
  _$ForwardTarget_ChatCopyWithImpl(this._self, this._then);

  final ForwardTarget_Chat _self;
  final $Res Function(ForwardTarget_Chat) _then;

/// Create a copy of ForwardTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? chatId = null,}) {
  return _then(ForwardTarget_Chat(
chatId: null == chatId ? _self.chatId : chatId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class ForwardTarget_Channel extends ForwardTarget {
  const ForwardTarget_Channel({required this.communityId, required this.key}): super._();
  

/// The community.
 final  String communityId;
/// The channel's key.
 final  String key;

/// Create a copy of ForwardTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ForwardTarget_ChannelCopyWith<ForwardTarget_Channel> get copyWith => _$ForwardTarget_ChannelCopyWithImpl<ForwardTarget_Channel>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ForwardTarget_Channel&&(identical(other.communityId, communityId) || other.communityId == communityId)&&(identical(other.key, key) || other.key == key));
}


@override
int get hashCode {
    return Object.hash(runtimeType,communityId,key);
}

@override
String toString() {
    return 'ForwardTarget.channel(communityId: $communityId, key: $key)';
}


}

/// @nodoc
abstract mixin class $ForwardTarget_ChannelCopyWith<$Res> implements $ForwardTargetCopyWith<$Res> {
  factory $ForwardTarget_ChannelCopyWith(ForwardTarget_Channel value, $Res Function(ForwardTarget_Channel) _then) = _$ForwardTarget_ChannelCopyWithImpl;
@useResult
$Res call({
 String communityId, String key
});




}
/// @nodoc
class _$ForwardTarget_ChannelCopyWithImpl<$Res>
    implements $ForwardTarget_ChannelCopyWith<$Res> {
  _$ForwardTarget_ChannelCopyWithImpl(this._self, this._then);

  final ForwardTarget_Channel _self;
  final $Res Function(ForwardTarget_Channel) _then;

/// Create a copy of ForwardTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? communityId = null,Object? key = null,}) {
  return _then(ForwardTarget_Channel(
communityId: null == communityId ? _self.communityId : communityId // ignore: cast_nullable_to_non_nullable
as String,key: null == key ? _self.key : key // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$GapState {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is GapState);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'GapState()';
}


}

/// @nodoc
class $GapStateCopyWith<$Res>  {
$GapStateCopyWith(GapState _, $Res Function(GapState) __);
}


/// Adds pattern-matching-related methods to [GapState].
extension GapStatePatterns on GapState {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( GapState_Open value)?  open,TResult Function( GapState_Loading value)?  loading,TResult Function( GapState_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case GapState_Open() when open != null:
return open(_that);case GapState_Loading() when loading != null:
return loading(_that);case GapState_Failed() when failed != null:
return failed(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( GapState_Open value)  open,required TResult Function( GapState_Loading value)  loading,required TResult Function( GapState_Failed value)  failed,}){
final _that = this;
switch (_that) {
case GapState_Open():
return open(_that);case GapState_Loading():
return loading(_that);case GapState_Failed():
return failed(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( GapState_Open value)?  open,TResult? Function( GapState_Loading value)?  loading,TResult? Function( GapState_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case GapState_Open() when open != null:
return open(_that);case GapState_Loading() when loading != null:
return loading(_that);case GapState_Failed() when failed != null:
return failed(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  open,TResult Function()?  loading,TResult Function( UsirError error)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case GapState_Open() when open != null:
return open();case GapState_Loading() when loading != null:
return loading();case GapState_Failed() when failed != null:
return failed(_that.error);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  open,required TResult Function()  loading,required TResult Function( UsirError error)  failed,}) {final _that = this;
switch (_that) {
case GapState_Open():
return open();case GapState_Loading():
return loading();case GapState_Failed():
return failed(_that.error);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  open,TResult? Function()?  loading,TResult? Function( UsirError error)?  failed,}) {final _that = this;
switch (_that) {
case GapState_Open() when open != null:
return open();case GapState_Loading() when loading != null:
return loading();case GapState_Failed() when failed != null:
return failed(_that.error);case _:
  return null;

}
}

}

/// @nodoc


class GapState_Open extends GapState {
  const GapState_Open(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is GapState_Open);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'GapState.open()';
}


}




/// @nodoc


class GapState_Loading extends GapState {
  const GapState_Loading(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is GapState_Loading);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'GapState.loading()';
}


}




/// @nodoc


class GapState_Failed extends GapState {
  const GapState_Failed({required this.error}): super._();
  

/// Why.
 final  UsirError error;

/// Create a copy of GapState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$GapState_FailedCopyWith<GapState_Failed> get copyWith => _$GapState_FailedCopyWithImpl<GapState_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is GapState_Failed&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode {
    return Object.hash(runtimeType,error);
}

@override
String toString() {
    return 'GapState.failed(error: $error)';
}


}

/// @nodoc
abstract mixin class $GapState_FailedCopyWith<$Res> implements $GapStateCopyWith<$Res> {
  factory $GapState_FailedCopyWith(GapState_Failed value, $Res Function(GapState_Failed) _then) = _$GapState_FailedCopyWithImpl;
@useResult
$Res call({
 UsirError error
});




}
/// @nodoc
class _$GapState_FailedCopyWithImpl<$Res>
    implements $GapState_FailedCopyWith<$Res> {
  _$GapState_FailedCopyWithImpl(this._self, this._then);

  final GapState_Failed _self;
  final $Res Function(GapState_Failed) _then;

/// Create a copy of GapState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(GapState_Failed(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as UsirError,
  ));
}


}

/// @nodoc
mixin _$HistoryStart {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HistoryStart);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'HistoryStart()';
}


}

/// @nodoc
class $HistoryStartCopyWith<$Res>  {
$HistoryStartCopyWith(HistoryStart _, $Res Function(HistoryStart) __);
}


/// Adds pattern-matching-related methods to [HistoryStart].
extension HistoryStartPatterns on HistoryStart {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( HistoryStart_Beginning value)?  beginning,TResult Function( HistoryStart_Deleted value)?  deleted,TResult Function( HistoryStart_Joined value)?  joined,TResult Function( HistoryStart_Archive value)?  archive,required TResult orElse(),}){
final _that = this;
switch (_that) {
case HistoryStart_Beginning() when beginning != null:
return beginning(_that);case HistoryStart_Deleted() when deleted != null:
return deleted(_that);case HistoryStart_Joined() when joined != null:
return joined(_that);case HistoryStart_Archive() when archive != null:
return archive(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( HistoryStart_Beginning value)  beginning,required TResult Function( HistoryStart_Deleted value)  deleted,required TResult Function( HistoryStart_Joined value)  joined,required TResult Function( HistoryStart_Archive value)  archive,}){
final _that = this;
switch (_that) {
case HistoryStart_Beginning():
return beginning(_that);case HistoryStart_Deleted():
return deleted(_that);case HistoryStart_Joined():
return joined(_that);case HistoryStart_Archive():
return archive(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( HistoryStart_Beginning value)?  beginning,TResult? Function( HistoryStart_Deleted value)?  deleted,TResult? Function( HistoryStart_Joined value)?  joined,TResult? Function( HistoryStart_Archive value)?  archive,}){
final _that = this;
switch (_that) {
case HistoryStart_Beginning() when beginning != null:
return beginning(_that);case HistoryStart_Deleted() when deleted != null:
return deleted(_that);case HistoryStart_Joined() when joined != null:
return joined(_that);case HistoryStart_Archive() when archive != null:
return archive(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  beginning,TResult Function()?  deleted,TResult Function( SinceJoinedReason reason)?  joined,TResult Function()?  archive,required TResult orElse(),}) {final _that = this;
switch (_that) {
case HistoryStart_Beginning() when beginning != null:
return beginning();case HistoryStart_Deleted() when deleted != null:
return deleted();case HistoryStart_Joined() when joined != null:
return joined(_that.reason);case HistoryStart_Archive() when archive != null:
return archive();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  beginning,required TResult Function()  deleted,required TResult Function( SinceJoinedReason reason)  joined,required TResult Function()  archive,}) {final _that = this;
switch (_that) {
case HistoryStart_Beginning():
return beginning();case HistoryStart_Deleted():
return deleted();case HistoryStart_Joined():
return joined(_that.reason);case HistoryStart_Archive():
return archive();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  beginning,TResult? Function()?  deleted,TResult? Function( SinceJoinedReason reason)?  joined,TResult? Function()?  archive,}) {final _that = this;
switch (_that) {
case HistoryStart_Beginning() when beginning != null:
return beginning();case HistoryStart_Deleted() when deleted != null:
return deleted();case HistoryStart_Joined() when joined != null:
return joined(_that.reason);case HistoryStart_Archive() when archive != null:
return archive();case _:
  return null;

}
}

}

/// @nodoc


class HistoryStart_Beginning extends HistoryStart {
  const HistoryStart_Beginning(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HistoryStart_Beginning);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'HistoryStart.beginning()';
}


}




/// @nodoc


class HistoryStart_Deleted extends HistoryStart {
  const HistoryStart_Deleted(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HistoryStart_Deleted);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'HistoryStart.deleted()';
}


}




/// @nodoc


class HistoryStart_Joined extends HistoryStart {
  const HistoryStart_Joined({required this.reason}): super._();
  

/// Why.
 final  SinceJoinedReason reason;

/// Create a copy of HistoryStart
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$HistoryStart_JoinedCopyWith<HistoryStart_Joined> get copyWith => _$HistoryStart_JoinedCopyWithImpl<HistoryStart_Joined>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HistoryStart_Joined&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,reason);
}

@override
String toString() {
    return 'HistoryStart.joined(reason: $reason)';
}


}

/// @nodoc
abstract mixin class $HistoryStart_JoinedCopyWith<$Res> implements $HistoryStartCopyWith<$Res> {
  factory $HistoryStart_JoinedCopyWith(HistoryStart_Joined value, $Res Function(HistoryStart_Joined) _then) = _$HistoryStart_JoinedCopyWithImpl;
@useResult
$Res call({
 SinceJoinedReason reason
});




}
/// @nodoc
class _$HistoryStart_JoinedCopyWithImpl<$Res>
    implements $HistoryStart_JoinedCopyWith<$Res> {
  _$HistoryStart_JoinedCopyWithImpl(this._self, this._then);

  final HistoryStart_Joined _self;
  final $Res Function(HistoryStart_Joined) _then;

/// Create a copy of HistoryStart
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? reason = null,}) {
  return _then(HistoryStart_Joined(
reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as SinceJoinedReason,
  ));
}


}

/// @nodoc


class HistoryStart_Archive extends HistoryStart {
  const HistoryStart_Archive(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HistoryStart_Archive);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'HistoryStart.archive()';
}


}




/// @nodoc
mixin _$MentionTarget {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MentionTarget);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'MentionTarget()';
}


}

/// @nodoc
class $MentionTargetCopyWith<$Res>  {
$MentionTargetCopyWith(MentionTarget _, $Res Function(MentionTarget) __);
}


/// Adds pattern-matching-related methods to [MentionTarget].
extension MentionTargetPatterns on MentionTarget {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( MentionTarget_Everyone value)?  everyone,TResult Function( MentionTarget_Me value)?  me,TResult Function( MentionTarget_Member value)?  member,required TResult orElse(),}){
final _that = this;
switch (_that) {
case MentionTarget_Everyone() when everyone != null:
return everyone(_that);case MentionTarget_Me() when me != null:
return me(_that);case MentionTarget_Member() when member != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( MentionTarget_Everyone value)  everyone,required TResult Function( MentionTarget_Me value)  me,required TResult Function( MentionTarget_Member value)  member,}){
final _that = this;
switch (_that) {
case MentionTarget_Everyone():
return everyone(_that);case MentionTarget_Me():
return me(_that);case MentionTarget_Member():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( MentionTarget_Everyone value)?  everyone,TResult? Function( MentionTarget_Me value)?  me,TResult? Function( MentionTarget_Member value)?  member,}){
final _that = this;
switch (_that) {
case MentionTarget_Everyone() when everyone != null:
return everyone(_that);case MentionTarget_Me() when me != null:
return me(_that);case MentionTarget_Member() when member != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  everyone,TResult Function()?  me,TResult Function( String memberId)?  member,required TResult orElse(),}) {final _that = this;
switch (_that) {
case MentionTarget_Everyone() when everyone != null:
return everyone();case MentionTarget_Me() when me != null:
return me();case MentionTarget_Member() when member != null:
return member(_that.memberId);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  everyone,required TResult Function()  me,required TResult Function( String memberId)  member,}) {final _that = this;
switch (_that) {
case MentionTarget_Everyone():
return everyone();case MentionTarget_Me():
return me();case MentionTarget_Member():
return member(_that.memberId);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  everyone,TResult? Function()?  me,TResult? Function( String memberId)?  member,}) {final _that = this;
switch (_that) {
case MentionTarget_Everyone() when everyone != null:
return everyone();case MentionTarget_Me() when me != null:
return me();case MentionTarget_Member() when member != null:
return member(_that.memberId);case _:
  return null;

}
}

}

/// @nodoc


class MentionTarget_Everyone extends MentionTarget {
  const MentionTarget_Everyone(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MentionTarget_Everyone);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'MentionTarget.everyone()';
}


}




/// @nodoc


class MentionTarget_Me extends MentionTarget {
  const MentionTarget_Me(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MentionTarget_Me);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'MentionTarget.me()';
}


}




/// @nodoc


class MentionTarget_Member extends MentionTarget {
  const MentionTarget_Member({required this.memberId}): super._();
  

/// The member's handle, as in [`MessageSender::member_id`].
 final  String memberId;

/// Create a copy of MentionTarget
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MentionTarget_MemberCopyWith<MentionTarget_Member> get copyWith => _$MentionTarget_MemberCopyWithImpl<MentionTarget_Member>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MentionTarget_Member&&(identical(other.memberId, memberId) || other.memberId == memberId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,memberId);
}

@override
String toString() {
    return 'MentionTarget.member(memberId: $memberId)';
}


}

/// @nodoc
abstract mixin class $MentionTarget_MemberCopyWith<$Res> implements $MentionTargetCopyWith<$Res> {
  factory $MentionTarget_MemberCopyWith(MentionTarget_Member value, $Res Function(MentionTarget_Member) _then) = _$MentionTarget_MemberCopyWithImpl;
@useResult
$Res call({
 String memberId
});




}
/// @nodoc
class _$MentionTarget_MemberCopyWithImpl<$Res>
    implements $MentionTarget_MemberCopyWith<$Res> {
  _$MentionTarget_MemberCopyWithImpl(this._self, this._then);

  final MentionTarget_Member _self;
  final $Res Function(MentionTarget_Member) _then;

/// Create a copy of MentionTarget
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? memberId = null,}) {
  return _then(MentionTarget_Member(
memberId: null == memberId ? _self.memberId : memberId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$MessageContent {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MessageContent);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'MessageContent()';
}


}

/// @nodoc
class $MessageContentCopyWith<$Res>  {
$MessageContentCopyWith(MessageContent _, $Res Function(MessageContent) __);
}


/// Adds pattern-matching-related methods to [MessageContent].
extension MessageContentPatterns on MessageContent {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( MessageContent_Text value)?  text,TResult Function( MessageContent_Image value)?  image,TResult Function( MessageContent_Voice value)?  voice,TResult Function( MessageContent_File value)?  file,TResult Function( MessageContent_Recalled value)?  recalled,TResult Function( MessageContent_Unreadable value)?  unreadable,TResult Function( MessageContent_Unvouched value)?  unvouched,TResult Function( MessageContent_Unknown value)?  unknown,required TResult orElse(),}){
final _that = this;
switch (_that) {
case MessageContent_Text() when text != null:
return text(_that);case MessageContent_Image() when image != null:
return image(_that);case MessageContent_Voice() when voice != null:
return voice(_that);case MessageContent_File() when file != null:
return file(_that);case MessageContent_Recalled() when recalled != null:
return recalled(_that);case MessageContent_Unreadable() when unreadable != null:
return unreadable(_that);case MessageContent_Unvouched() when unvouched != null:
return unvouched(_that);case MessageContent_Unknown() when unknown != null:
return unknown(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( MessageContent_Text value)  text,required TResult Function( MessageContent_Image value)  image,required TResult Function( MessageContent_Voice value)  voice,required TResult Function( MessageContent_File value)  file,required TResult Function( MessageContent_Recalled value)  recalled,required TResult Function( MessageContent_Unreadable value)  unreadable,required TResult Function( MessageContent_Unvouched value)  unvouched,required TResult Function( MessageContent_Unknown value)  unknown,}){
final _that = this;
switch (_that) {
case MessageContent_Text():
return text(_that);case MessageContent_Image():
return image(_that);case MessageContent_Voice():
return voice(_that);case MessageContent_File():
return file(_that);case MessageContent_Recalled():
return recalled(_that);case MessageContent_Unreadable():
return unreadable(_that);case MessageContent_Unvouched():
return unvouched(_that);case MessageContent_Unknown():
return unknown(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( MessageContent_Text value)?  text,TResult? Function( MessageContent_Image value)?  image,TResult? Function( MessageContent_Voice value)?  voice,TResult? Function( MessageContent_File value)?  file,TResult? Function( MessageContent_Recalled value)?  recalled,TResult? Function( MessageContent_Unreadable value)?  unreadable,TResult? Function( MessageContent_Unvouched value)?  unvouched,TResult? Function( MessageContent_Unknown value)?  unknown,}){
final _that = this;
switch (_that) {
case MessageContent_Text() when text != null:
return text(_that);case MessageContent_Image() when image != null:
return image(_that);case MessageContent_Voice() when voice != null:
return voice(_that);case MessageContent_File() when file != null:
return file(_that);case MessageContent_Recalled() when recalled != null:
return recalled(_that);case MessageContent_Unreadable() when unreadable != null:
return unreadable(_that);case MessageContent_Unvouched() when unvouched != null:
return unvouched(_that);case MessageContent_Unknown() when unknown != null:
return unknown(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String text,  List<Mention> mentions)?  text,TResult Function( AttachmentInfo file,  int? width,  int? height)?  image,TResult Function( AttachmentInfo file,  int? durationMs,  Uint8List waveform)?  voice,TResult Function( AttachmentInfo file)?  file,TResult Function( RecalledBy by)?  recalled,TResult Function( UnreadableReason reason)?  unreadable,TResult Function( UnvouchedReason reason,  String? text)?  unvouched,TResult Function()?  unknown,required TResult orElse(),}) {final _that = this;
switch (_that) {
case MessageContent_Text() when text != null:
return text(_that.text,_that.mentions);case MessageContent_Image() when image != null:
return image(_that.file,_that.width,_that.height);case MessageContent_Voice() when voice != null:
return voice(_that.file,_that.durationMs,_that.waveform);case MessageContent_File() when file != null:
return file(_that.file);case MessageContent_Recalled() when recalled != null:
return recalled(_that.by);case MessageContent_Unreadable() when unreadable != null:
return unreadable(_that.reason);case MessageContent_Unvouched() when unvouched != null:
return unvouched(_that.reason,_that.text);case MessageContent_Unknown() when unknown != null:
return unknown();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String text,  List<Mention> mentions)  text,required TResult Function( AttachmentInfo file,  int? width,  int? height)  image,required TResult Function( AttachmentInfo file,  int? durationMs,  Uint8List waveform)  voice,required TResult Function( AttachmentInfo file)  file,required TResult Function( RecalledBy by)  recalled,required TResult Function( UnreadableReason reason)  unreadable,required TResult Function( UnvouchedReason reason,  String? text)  unvouched,required TResult Function()  unknown,}) {final _that = this;
switch (_that) {
case MessageContent_Text():
return text(_that.text,_that.mentions);case MessageContent_Image():
return image(_that.file,_that.width,_that.height);case MessageContent_Voice():
return voice(_that.file,_that.durationMs,_that.waveform);case MessageContent_File():
return file(_that.file);case MessageContent_Recalled():
return recalled(_that.by);case MessageContent_Unreadable():
return unreadable(_that.reason);case MessageContent_Unvouched():
return unvouched(_that.reason,_that.text);case MessageContent_Unknown():
return unknown();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String text,  List<Mention> mentions)?  text,TResult? Function( AttachmentInfo file,  int? width,  int? height)?  image,TResult? Function( AttachmentInfo file,  int? durationMs,  Uint8List waveform)?  voice,TResult? Function( AttachmentInfo file)?  file,TResult? Function( RecalledBy by)?  recalled,TResult? Function( UnreadableReason reason)?  unreadable,TResult? Function( UnvouchedReason reason,  String? text)?  unvouched,TResult? Function()?  unknown,}) {final _that = this;
switch (_that) {
case MessageContent_Text() when text != null:
return text(_that.text,_that.mentions);case MessageContent_Image() when image != null:
return image(_that.file,_that.width,_that.height);case MessageContent_Voice() when voice != null:
return voice(_that.file,_that.durationMs,_that.waveform);case MessageContent_File() when file != null:
return file(_that.file);case MessageContent_Recalled() when recalled != null:
return recalled(_that.by);case MessageContent_Unreadable() when unreadable != null:
return unreadable(_that.reason);case MessageContent_Unvouched() when unvouched != null:
return unvouched(_that.reason,_that.text);case MessageContent_Unknown() when unknown != null:
return unknown();case _:
  return null;

}
}

}

/// @nodoc


class MessageContent_Text extends MessageContent {
  const MessageContent_Text({required this.text, required  List<Mention> mentions}): _mentions = mentions,super._();
  

/// The text.
 final  String text;
/// Whom it mentions and where, in the order of the text.
 final  List<Mention> _mentions;
/// Whom it mentions and where, in the order of the text.
 List<Mention> get mentions {
  if (_mentions is EqualUnmodifiableListView) return _mentions;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_mentions);
}


/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MessageContent_TextCopyWith<MessageContent_Text> get copyWith => _$MessageContent_TextCopyWithImpl<MessageContent_Text>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MessageContent_Text&&(identical(other.text, text) || other.text == text)&&const DeepCollectionEquality().equals(other.mentions, _mentions));
}


@override
int get hashCode {
    return Object.hash(runtimeType,text,const DeepCollectionEquality().hash(_mentions));
}

@override
String toString() {
    return 'MessageContent.text(text: $text, mentions: $mentions)';
}


}

/// @nodoc
abstract mixin class $MessageContent_TextCopyWith<$Res> implements $MessageContentCopyWith<$Res> {
  factory $MessageContent_TextCopyWith(MessageContent_Text value, $Res Function(MessageContent_Text) _then) = _$MessageContent_TextCopyWithImpl;
@useResult
$Res call({
 String text, List<Mention> mentions
});




}
/// @nodoc
class _$MessageContent_TextCopyWithImpl<$Res>
    implements $MessageContent_TextCopyWith<$Res> {
  _$MessageContent_TextCopyWithImpl(this._self, this._then);

  final MessageContent_Text _self;
  final $Res Function(MessageContent_Text) _then;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? text = null,Object? mentions = null,}) {
  return _then(MessageContent_Text(
text: null == text ? _self.text : text // ignore: cast_nullable_to_non_nullable
as String,mentions: null == mentions ? _self._mentions : mentions // ignore: cast_nullable_to_non_nullable
as List<Mention>,
  ));
}


}

/// @nodoc


class MessageContent_Image extends MessageContent {
  const MessageContent_Image({required this.file, this.width, this.height}): super._();
  

/// The file.
 final  AttachmentInfo file;
/// Its width in pixels once turned upright. With `height` the app
/// leaves the right space before it has the image. `None` when the
/// sender gave none, or one that makes no sense.
 final  int? width;
/// Its height in pixels once turned upright, as `width`.
 final  int? height;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MessageContent_ImageCopyWith<MessageContent_Image> get copyWith => _$MessageContent_ImageCopyWithImpl<MessageContent_Image>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MessageContent_Image&&(identical(other.file, file) || other.file == file)&&(identical(other.width, width) || other.width == width)&&(identical(other.height, height) || other.height == height));
}


@override
int get hashCode {
    return Object.hash(runtimeType,file,width,height);
}

@override
String toString() {
    return 'MessageContent.image(file: $file, width: $width, height: $height)';
}


}

/// @nodoc
abstract mixin class $MessageContent_ImageCopyWith<$Res> implements $MessageContentCopyWith<$Res> {
  factory $MessageContent_ImageCopyWith(MessageContent_Image value, $Res Function(MessageContent_Image) _then) = _$MessageContent_ImageCopyWithImpl;
@useResult
$Res call({
 AttachmentInfo file, int? width, int? height
});




}
/// @nodoc
class _$MessageContent_ImageCopyWithImpl<$Res>
    implements $MessageContent_ImageCopyWith<$Res> {
  _$MessageContent_ImageCopyWithImpl(this._self, this._then);

  final MessageContent_Image _self;
  final $Res Function(MessageContent_Image) _then;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? file = null,Object? width = freezed,Object? height = freezed,}) {
  return _then(MessageContent_Image(
file: null == file ? _self.file : file // ignore: cast_nullable_to_non_nullable
as AttachmentInfo,width: freezed == width ? _self.width : width // ignore: cast_nullable_to_non_nullable
as int?,height: freezed == height ? _self.height : height // ignore: cast_nullable_to_non_nullable
as int?,
  ));
}


}

/// @nodoc


class MessageContent_Voice extends MessageContent {
  const MessageContent_Voice({required this.file, this.durationMs, required this.waveform}): super._();
  

/// The file.
 final  AttachmentInfo file;
/// Its length.
 final  int? durationMs;
/// Its loudness over the length, evenly spaced, each from 0 to 100;
/// at most 100 values, and none when the sender gave none.
 final  Uint8List waveform;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MessageContent_VoiceCopyWith<MessageContent_Voice> get copyWith => _$MessageContent_VoiceCopyWithImpl<MessageContent_Voice>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MessageContent_Voice&&(identical(other.file, file) || other.file == file)&&(identical(other.durationMs, durationMs) || other.durationMs == durationMs)&&const DeepCollectionEquality().equals(other.waveform, waveform));
}


@override
int get hashCode {
    return Object.hash(runtimeType,file,durationMs,const DeepCollectionEquality().hash(waveform));
}

@override
String toString() {
    return 'MessageContent.voice(file: $file, durationMs: $durationMs, waveform: $waveform)';
}


}

/// @nodoc
abstract mixin class $MessageContent_VoiceCopyWith<$Res> implements $MessageContentCopyWith<$Res> {
  factory $MessageContent_VoiceCopyWith(MessageContent_Voice value, $Res Function(MessageContent_Voice) _then) = _$MessageContent_VoiceCopyWithImpl;
@useResult
$Res call({
 AttachmentInfo file, int? durationMs, Uint8List waveform
});




}
/// @nodoc
class _$MessageContent_VoiceCopyWithImpl<$Res>
    implements $MessageContent_VoiceCopyWith<$Res> {
  _$MessageContent_VoiceCopyWithImpl(this._self, this._then);

  final MessageContent_Voice _self;
  final $Res Function(MessageContent_Voice) _then;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? file = null,Object? durationMs = freezed,Object? waveform = null,}) {
  return _then(MessageContent_Voice(
file: null == file ? _self.file : file // ignore: cast_nullable_to_non_nullable
as AttachmentInfo,durationMs: freezed == durationMs ? _self.durationMs : durationMs // ignore: cast_nullable_to_non_nullable
as int?,waveform: null == waveform ? _self.waveform : waveform // ignore: cast_nullable_to_non_nullable
as Uint8List,
  ));
}


}

/// @nodoc


class MessageContent_File extends MessageContent {
  const MessageContent_File({required this.file}): super._();
  

/// The file.
 final  AttachmentInfo file;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MessageContent_FileCopyWith<MessageContent_File> get copyWith => _$MessageContent_FileCopyWithImpl<MessageContent_File>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MessageContent_File&&(identical(other.file, file) || other.file == file));
}


@override
int get hashCode {
    return Object.hash(runtimeType,file);
}

@override
String toString() {
    return 'MessageContent.file(file: $file)';
}


}

/// @nodoc
abstract mixin class $MessageContent_FileCopyWith<$Res> implements $MessageContentCopyWith<$Res> {
  factory $MessageContent_FileCopyWith(MessageContent_File value, $Res Function(MessageContent_File) _then) = _$MessageContent_FileCopyWithImpl;
@useResult
$Res call({
 AttachmentInfo file
});




}
/// @nodoc
class _$MessageContent_FileCopyWithImpl<$Res>
    implements $MessageContent_FileCopyWith<$Res> {
  _$MessageContent_FileCopyWithImpl(this._self, this._then);

  final MessageContent_File _self;
  final $Res Function(MessageContent_File) _then;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? file = null,}) {
  return _then(MessageContent_File(
file: null == file ? _self.file : file // ignore: cast_nullable_to_non_nullable
as AttachmentInfo,
  ));
}


}

/// @nodoc


class MessageContent_Recalled extends MessageContent {
  const MessageContent_Recalled({required this.by}): super._();
  

/// Who did it.
 final  RecalledBy by;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MessageContent_RecalledCopyWith<MessageContent_Recalled> get copyWith => _$MessageContent_RecalledCopyWithImpl<MessageContent_Recalled>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MessageContent_Recalled&&(identical(other.by, by) || other.by == by));
}


@override
int get hashCode {
    return Object.hash(runtimeType,by);
}

@override
String toString() {
    return 'MessageContent.recalled(by: $by)';
}


}

/// @nodoc
abstract mixin class $MessageContent_RecalledCopyWith<$Res> implements $MessageContentCopyWith<$Res> {
  factory $MessageContent_RecalledCopyWith(MessageContent_Recalled value, $Res Function(MessageContent_Recalled) _then) = _$MessageContent_RecalledCopyWithImpl;
@useResult
$Res call({
 RecalledBy by
});




}
/// @nodoc
class _$MessageContent_RecalledCopyWithImpl<$Res>
    implements $MessageContent_RecalledCopyWith<$Res> {
  _$MessageContent_RecalledCopyWithImpl(this._self, this._then);

  final MessageContent_Recalled _self;
  final $Res Function(MessageContent_Recalled) _then;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? by = null,}) {
  return _then(MessageContent_Recalled(
by: null == by ? _self.by : by // ignore: cast_nullable_to_non_nullable
as RecalledBy,
  ));
}


}

/// @nodoc


class MessageContent_Unreadable extends MessageContent {
  const MessageContent_Unreadable({required this.reason}): super._();
  

/// Why.
 final  UnreadableReason reason;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MessageContent_UnreadableCopyWith<MessageContent_Unreadable> get copyWith => _$MessageContent_UnreadableCopyWithImpl<MessageContent_Unreadable>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MessageContent_Unreadable&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,reason);
}

@override
String toString() {
    return 'MessageContent.unreadable(reason: $reason)';
}


}

/// @nodoc
abstract mixin class $MessageContent_UnreadableCopyWith<$Res> implements $MessageContentCopyWith<$Res> {
  factory $MessageContent_UnreadableCopyWith(MessageContent_Unreadable value, $Res Function(MessageContent_Unreadable) _then) = _$MessageContent_UnreadableCopyWithImpl;
@useResult
$Res call({
 UnreadableReason reason
});




}
/// @nodoc
class _$MessageContent_UnreadableCopyWithImpl<$Res>
    implements $MessageContent_UnreadableCopyWith<$Res> {
  _$MessageContent_UnreadableCopyWithImpl(this._self, this._then);

  final MessageContent_Unreadable _self;
  final $Res Function(MessageContent_Unreadable) _then;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? reason = null,}) {
  return _then(MessageContent_Unreadable(
reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as UnreadableReason,
  ));
}


}

/// @nodoc


class MessageContent_Unvouched extends MessageContent {
  const MessageContent_Unvouched({required this.reason, this.text}): super._();
  

/// Why.
 final  UnvouchedReason reason;
/// The text, if it is a text; anything else does not show.
 final  String? text;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MessageContent_UnvouchedCopyWith<MessageContent_Unvouched> get copyWith => _$MessageContent_UnvouchedCopyWithImpl<MessageContent_Unvouched>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MessageContent_Unvouched&&(identical(other.reason, reason) || other.reason == reason)&&(identical(other.text, text) || other.text == text));
}


@override
int get hashCode {
    return Object.hash(runtimeType,reason,text);
}

@override
String toString() {
    return 'MessageContent.unvouched(reason: $reason, text: $text)';
}


}

/// @nodoc
abstract mixin class $MessageContent_UnvouchedCopyWith<$Res> implements $MessageContentCopyWith<$Res> {
  factory $MessageContent_UnvouchedCopyWith(MessageContent_Unvouched value, $Res Function(MessageContent_Unvouched) _then) = _$MessageContent_UnvouchedCopyWithImpl;
@useResult
$Res call({
 UnvouchedReason reason, String? text
});




}
/// @nodoc
class _$MessageContent_UnvouchedCopyWithImpl<$Res>
    implements $MessageContent_UnvouchedCopyWith<$Res> {
  _$MessageContent_UnvouchedCopyWithImpl(this._self, this._then);

  final MessageContent_Unvouched _self;
  final $Res Function(MessageContent_Unvouched) _then;

/// Create a copy of MessageContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? reason = null,Object? text = freezed,}) {
  return _then(MessageContent_Unvouched(
reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as UnvouchedReason,text: freezed == text ? _self.text : text // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class MessageContent_Unknown extends MessageContent {
  const MessageContent_Unknown(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MessageContent_Unknown);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'MessageContent.unknown()';
}


}




/// @nodoc
mixin _$NewContent {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NewContent);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NewContent()';
}


}

/// @nodoc
class $NewContentCopyWith<$Res>  {
$NewContentCopyWith(NewContent _, $Res Function(NewContent) __);
}


/// Adds pattern-matching-related methods to [NewContent].
extension NewContentPatterns on NewContent {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( NewContent_Text value)?  text,TResult Function( NewContent_Image value)?  image,TResult Function( NewContent_Voice value)?  voice,TResult Function( NewContent_File value)?  file,required TResult orElse(),}){
final _that = this;
switch (_that) {
case NewContent_Text() when text != null:
return text(_that);case NewContent_Image() when image != null:
return image(_that);case NewContent_Voice() when voice != null:
return voice(_that);case NewContent_File() when file != null:
return file(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( NewContent_Text value)  text,required TResult Function( NewContent_Image value)  image,required TResult Function( NewContent_Voice value)  voice,required TResult Function( NewContent_File value)  file,}){
final _that = this;
switch (_that) {
case NewContent_Text():
return text(_that);case NewContent_Image():
return image(_that);case NewContent_Voice():
return voice(_that);case NewContent_File():
return file(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( NewContent_Text value)?  text,TResult? Function( NewContent_Image value)?  image,TResult? Function( NewContent_Voice value)?  voice,TResult? Function( NewContent_File value)?  file,}){
final _that = this;
switch (_that) {
case NewContent_Text() when text != null:
return text(_that);case NewContent_Image() when image != null:
return image(_that);case NewContent_Voice() when voice != null:
return voice(_that);case NewContent_File() when file != null:
return file(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String text,  List<Mention> mentions)?  text,TResult Function( String path,  bool original,  String? name)?  image,TResult Function( String path,  int durationMs,  Uint8List waveform)?  voice,TResult Function( String path,  String name)?  file,required TResult orElse(),}) {final _that = this;
switch (_that) {
case NewContent_Text() when text != null:
return text(_that.text,_that.mentions);case NewContent_Image() when image != null:
return image(_that.path,_that.original,_that.name);case NewContent_Voice() when voice != null:
return voice(_that.path,_that.durationMs,_that.waveform);case NewContent_File() when file != null:
return file(_that.path,_that.name);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String text,  List<Mention> mentions)  text,required TResult Function( String path,  bool original,  String? name)  image,required TResult Function( String path,  int durationMs,  Uint8List waveform)  voice,required TResult Function( String path,  String name)  file,}) {final _that = this;
switch (_that) {
case NewContent_Text():
return text(_that.text,_that.mentions);case NewContent_Image():
return image(_that.path,_that.original,_that.name);case NewContent_Voice():
return voice(_that.path,_that.durationMs,_that.waveform);case NewContent_File():
return file(_that.path,_that.name);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String text,  List<Mention> mentions)?  text,TResult? Function( String path,  bool original,  String? name)?  image,TResult? Function( String path,  int durationMs,  Uint8List waveform)?  voice,TResult? Function( String path,  String name)?  file,}) {final _that = this;
switch (_that) {
case NewContent_Text() when text != null:
return text(_that.text,_that.mentions);case NewContent_Image() when image != null:
return image(_that.path,_that.original,_that.name);case NewContent_Voice() when voice != null:
return voice(_that.path,_that.durationMs,_that.waveform);case NewContent_File() when file != null:
return file(_that.path,_that.name);case _:
  return null;

}
}

}

/// @nodoc


class NewContent_Text extends NewContent {
  const NewContent_Text({required this.text, required  List<Mention> mentions}): _mentions = mentions,super._();
  

/// 1 to 10,000 characters (Unicode scalar values), without the white
/// space around them, which the core library takes away.
 final  String text;
/// Whom it mentions, at most 50 members besides everyone, and where
/// in the text as it is given here.
 final  List<Mention> _mentions;
/// Whom it mentions, at most 50 members besides everyone, and where
/// in the text as it is given here.
 List<Mention> get mentions {
  if (_mentions is EqualUnmodifiableListView) return _mentions;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_mentions);
}


/// Create a copy of NewContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NewContent_TextCopyWith<NewContent_Text> get copyWith => _$NewContent_TextCopyWithImpl<NewContent_Text>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NewContent_Text&&(identical(other.text, text) || other.text == text)&&const DeepCollectionEquality().equals(other.mentions, _mentions));
}


@override
int get hashCode {
    return Object.hash(runtimeType,text,const DeepCollectionEquality().hash(_mentions));
}

@override
String toString() {
    return 'NewContent.text(text: $text, mentions: $mentions)';
}


}

/// @nodoc
abstract mixin class $NewContent_TextCopyWith<$Res> implements $NewContentCopyWith<$Res> {
  factory $NewContent_TextCopyWith(NewContent_Text value, $Res Function(NewContent_Text) _then) = _$NewContent_TextCopyWithImpl;
@useResult
$Res call({
 String text, List<Mention> mentions
});




}
/// @nodoc
class _$NewContent_TextCopyWithImpl<$Res>
    implements $NewContent_TextCopyWith<$Res> {
  _$NewContent_TextCopyWithImpl(this._self, this._then);

  final NewContent_Text _self;
  final $Res Function(NewContent_Text) _then;

/// Create a copy of NewContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? text = null,Object? mentions = null,}) {
  return _then(NewContent_Text(
text: null == text ? _self.text : text // ignore: cast_nullable_to_non_nullable
as String,mentions: null == mentions ? _self._mentions : mentions // ignore: cast_nullable_to_non_nullable
as List<Mention>,
  ));
}


}

/// @nodoc


class NewContent_Image extends NewContent {
  const NewContent_Image({required this.path, required this.original, this.name}): super._();
  

/// The copy: a JPEG, PNG, WebP or GIF file. The core library cannot
/// read any other kind, nor take out where the picture was taken, so
/// the app turns such a one, HEIC for example, into a JPEG first.
 final  String path;
/// Send the original instead of a smaller version. One that moves and
/// one that would hardly get smaller stay as they are without this,
/// too. Where the picture was taken and with what is taken out either
/// way.
 final  bool original;
/// The name that the other side sees, as in [`NewContent::File`]:
/// for a picture that people look for by its name, such as one among
/// the group files. With `original` it stays as it is; a smaller
/// version can be in another format, and the name then ends in that
/// one's. `None` in a chat for a picture from the photo library:
/// the name there often says when it was taken.
 final  String? name;

/// Create a copy of NewContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NewContent_ImageCopyWith<NewContent_Image> get copyWith => _$NewContent_ImageCopyWithImpl<NewContent_Image>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NewContent_Image&&(identical(other.path, path) || other.path == path)&&(identical(other.original, original) || other.original == original)&&(identical(other.name, name) || other.name == name));
}


@override
int get hashCode {
    return Object.hash(runtimeType,path,original,name);
}

@override
String toString() {
    return 'NewContent.image(path: $path, original: $original, name: $name)';
}


}

/// @nodoc
abstract mixin class $NewContent_ImageCopyWith<$Res> implements $NewContentCopyWith<$Res> {
  factory $NewContent_ImageCopyWith(NewContent_Image value, $Res Function(NewContent_Image) _then) = _$NewContent_ImageCopyWithImpl;
@useResult
$Res call({
 String path, bool original, String? name
});




}
/// @nodoc
class _$NewContent_ImageCopyWithImpl<$Res>
    implements $NewContent_ImageCopyWith<$Res> {
  _$NewContent_ImageCopyWithImpl(this._self, this._then);

  final NewContent_Image _self;
  final $Res Function(NewContent_Image) _then;

/// Create a copy of NewContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? path = null,Object? original = null,Object? name = freezed,}) {
  return _then(NewContent_Image(
path: null == path ? _self.path : path // ignore: cast_nullable_to_non_nullable
as String,original: null == original ? _self.original : original // ignore: cast_nullable_to_non_nullable
as bool,name: freezed == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class NewContent_Voice extends NewContent {
  const NewContent_Voice({required this.path, required this.durationMs, required this.waveform}): super._();
  

/// The copy: AAC in an MP4 container, which phones of both systems
/// record and play.
 final  String path;
/// Its length.
 final  int durationMs;
/// As in [`MessageContent::Voice`].
 final  Uint8List waveform;

/// Create a copy of NewContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NewContent_VoiceCopyWith<NewContent_Voice> get copyWith => _$NewContent_VoiceCopyWithImpl<NewContent_Voice>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NewContent_Voice&&(identical(other.path, path) || other.path == path)&&(identical(other.durationMs, durationMs) || other.durationMs == durationMs)&&const DeepCollectionEquality().equals(other.waveform, waveform));
}


@override
int get hashCode {
    return Object.hash(runtimeType,path,durationMs,const DeepCollectionEquality().hash(waveform));
}

@override
String toString() {
    return 'NewContent.voice(path: $path, durationMs: $durationMs, waveform: $waveform)';
}


}

/// @nodoc
abstract mixin class $NewContent_VoiceCopyWith<$Res> implements $NewContentCopyWith<$Res> {
  factory $NewContent_VoiceCopyWith(NewContent_Voice value, $Res Function(NewContent_Voice) _then) = _$NewContent_VoiceCopyWithImpl;
@useResult
$Res call({
 String path, int durationMs, Uint8List waveform
});




}
/// @nodoc
class _$NewContent_VoiceCopyWithImpl<$Res>
    implements $NewContent_VoiceCopyWith<$Res> {
  _$NewContent_VoiceCopyWithImpl(this._self, this._then);

  final NewContent_Voice _self;
  final $Res Function(NewContent_Voice) _then;

/// Create a copy of NewContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? path = null,Object? durationMs = null,Object? waveform = null,}) {
  return _then(NewContent_Voice(
path: null == path ? _self.path : path // ignore: cast_nullable_to_non_nullable
as String,durationMs: null == durationMs ? _self.durationMs : durationMs // ignore: cast_nullable_to_non_nullable
as int,waveform: null == waveform ? _self.waveform : waveform // ignore: cast_nullable_to_non_nullable
as Uint8List,
  ));
}


}

/// @nodoc


class NewContent_File extends NewContent {
  const NewContent_File({required this.path, required this.name}): super._();
  

/// The copy.
 final  String path;
/// The name that the other side sees ([`AttachmentInfo::name`]).
 final  String name;

/// Create a copy of NewContent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NewContent_FileCopyWith<NewContent_File> get copyWith => _$NewContent_FileCopyWithImpl<NewContent_File>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NewContent_File&&(identical(other.path, path) || other.path == path)&&(identical(other.name, name) || other.name == name));
}


@override
int get hashCode {
    return Object.hash(runtimeType,path,name);
}

@override
String toString() {
    return 'NewContent.file(path: $path, name: $name)';
}


}

/// @nodoc
abstract mixin class $NewContent_FileCopyWith<$Res> implements $NewContentCopyWith<$Res> {
  factory $NewContent_FileCopyWith(NewContent_File value, $Res Function(NewContent_File) _then) = _$NewContent_FileCopyWithImpl;
@useResult
$Res call({
 String path, String name
});




}
/// @nodoc
class _$NewContent_FileCopyWithImpl<$Res>
    implements $NewContent_FileCopyWith<$Res> {
  _$NewContent_FileCopyWithImpl(this._self, this._then);

  final NewContent_File _self;
  final $Res Function(NewContent_File) _then;

/// Create a copy of NewContent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? path = null,Object? name = null,}) {
  return _then(NewContent_File(
path: null == path ? _self.path : path // ignore: cast_nullable_to_non_nullable
as String,name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$NoSendReason {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoSendReason()';
}


}

/// @nodoc
class $NoSendReasonCopyWith<$Res>  {
$NoSendReasonCopyWith(NoSendReason _, $Res Function(NoSendReason) __);
}


/// Adds pattern-matching-related methods to [NoSendReason].
extension NoSendReasonPatterns on NoSendReason {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( NoSendReason_ChatNotActive value)?  chatNotActive,TResult Function( NoSendReason_PeerBlocked value)?  peerBlocked,TResult Function( NoSendReason_ChatAlert value)?  chatAlert,TResult Function( NoSendReason_AdminsOnly value)?  adminsOnly,TResult Function( NoSendReason_MutedAll value)?  mutedAll,TResult Function( NoSendReason_Muted value)?  muted,TResult Function( NoSendReason_CommunityClosing value)?  communityClosing,TResult Function( NoSendReason_NotInChannel value)?  notInChannel,TResult Function( NoSendReason_AccountReadOnly value)?  accountReadOnly,TResult Function( NoSendReason_Archive value)?  archive,required TResult orElse(),}){
final _that = this;
switch (_that) {
case NoSendReason_ChatNotActive() when chatNotActive != null:
return chatNotActive(_that);case NoSendReason_PeerBlocked() when peerBlocked != null:
return peerBlocked(_that);case NoSendReason_ChatAlert() when chatAlert != null:
return chatAlert(_that);case NoSendReason_AdminsOnly() when adminsOnly != null:
return adminsOnly(_that);case NoSendReason_MutedAll() when mutedAll != null:
return mutedAll(_that);case NoSendReason_Muted() when muted != null:
return muted(_that);case NoSendReason_CommunityClosing() when communityClosing != null:
return communityClosing(_that);case NoSendReason_NotInChannel() when notInChannel != null:
return notInChannel(_that);case NoSendReason_AccountReadOnly() when accountReadOnly != null:
return accountReadOnly(_that);case NoSendReason_Archive() when archive != null:
return archive(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( NoSendReason_ChatNotActive value)  chatNotActive,required TResult Function( NoSendReason_PeerBlocked value)  peerBlocked,required TResult Function( NoSendReason_ChatAlert value)  chatAlert,required TResult Function( NoSendReason_AdminsOnly value)  adminsOnly,required TResult Function( NoSendReason_MutedAll value)  mutedAll,required TResult Function( NoSendReason_Muted value)  muted,required TResult Function( NoSendReason_CommunityClosing value)  communityClosing,required TResult Function( NoSendReason_NotInChannel value)  notInChannel,required TResult Function( NoSendReason_AccountReadOnly value)  accountReadOnly,required TResult Function( NoSendReason_Archive value)  archive,}){
final _that = this;
switch (_that) {
case NoSendReason_ChatNotActive():
return chatNotActive(_that);case NoSendReason_PeerBlocked():
return peerBlocked(_that);case NoSendReason_ChatAlert():
return chatAlert(_that);case NoSendReason_AdminsOnly():
return adminsOnly(_that);case NoSendReason_MutedAll():
return mutedAll(_that);case NoSendReason_Muted():
return muted(_that);case NoSendReason_CommunityClosing():
return communityClosing(_that);case NoSendReason_NotInChannel():
return notInChannel(_that);case NoSendReason_AccountReadOnly():
return accountReadOnly(_that);case NoSendReason_Archive():
return archive(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( NoSendReason_ChatNotActive value)?  chatNotActive,TResult? Function( NoSendReason_PeerBlocked value)?  peerBlocked,TResult? Function( NoSendReason_ChatAlert value)?  chatAlert,TResult? Function( NoSendReason_AdminsOnly value)?  adminsOnly,TResult? Function( NoSendReason_MutedAll value)?  mutedAll,TResult? Function( NoSendReason_Muted value)?  muted,TResult? Function( NoSendReason_CommunityClosing value)?  communityClosing,TResult? Function( NoSendReason_NotInChannel value)?  notInChannel,TResult? Function( NoSendReason_AccountReadOnly value)?  accountReadOnly,TResult? Function( NoSendReason_Archive value)?  archive,}){
final _that = this;
switch (_that) {
case NoSendReason_ChatNotActive() when chatNotActive != null:
return chatNotActive(_that);case NoSendReason_PeerBlocked() when peerBlocked != null:
return peerBlocked(_that);case NoSendReason_ChatAlert() when chatAlert != null:
return chatAlert(_that);case NoSendReason_AdminsOnly() when adminsOnly != null:
return adminsOnly(_that);case NoSendReason_MutedAll() when mutedAll != null:
return mutedAll(_that);case NoSendReason_Muted() when muted != null:
return muted(_that);case NoSendReason_CommunityClosing() when communityClosing != null:
return communityClosing(_that);case NoSendReason_NotInChannel() when notInChannel != null:
return notInChannel(_that);case NoSendReason_AccountReadOnly() when accountReadOnly != null:
return accountReadOnly(_that);case NoSendReason_Archive() when archive != null:
return archive(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  chatNotActive,TResult Function()?  peerBlocked,TResult Function( ChatAlert alert)?  chatAlert,TResult Function()?  adminsOnly,TResult Function()?  mutedAll,TResult Function( PlatformInt64 untilMs)?  muted,TResult Function( PlatformInt64 dissolvesAtMs)?  communityClosing,TResult Function()?  notInChannel,TResult Function()?  accountReadOnly,TResult Function()?  archive,required TResult orElse(),}) {final _that = this;
switch (_that) {
case NoSendReason_ChatNotActive() when chatNotActive != null:
return chatNotActive();case NoSendReason_PeerBlocked() when peerBlocked != null:
return peerBlocked();case NoSendReason_ChatAlert() when chatAlert != null:
return chatAlert(_that.alert);case NoSendReason_AdminsOnly() when adminsOnly != null:
return adminsOnly();case NoSendReason_MutedAll() when mutedAll != null:
return mutedAll();case NoSendReason_Muted() when muted != null:
return muted(_that.untilMs);case NoSendReason_CommunityClosing() when communityClosing != null:
return communityClosing(_that.dissolvesAtMs);case NoSendReason_NotInChannel() when notInChannel != null:
return notInChannel();case NoSendReason_AccountReadOnly() when accountReadOnly != null:
return accountReadOnly();case NoSendReason_Archive() when archive != null:
return archive();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  chatNotActive,required TResult Function()  peerBlocked,required TResult Function( ChatAlert alert)  chatAlert,required TResult Function()  adminsOnly,required TResult Function()  mutedAll,required TResult Function( PlatformInt64 untilMs)  muted,required TResult Function( PlatformInt64 dissolvesAtMs)  communityClosing,required TResult Function()  notInChannel,required TResult Function()  accountReadOnly,required TResult Function()  archive,}) {final _that = this;
switch (_that) {
case NoSendReason_ChatNotActive():
return chatNotActive();case NoSendReason_PeerBlocked():
return peerBlocked();case NoSendReason_ChatAlert():
return chatAlert(_that.alert);case NoSendReason_AdminsOnly():
return adminsOnly();case NoSendReason_MutedAll():
return mutedAll();case NoSendReason_Muted():
return muted(_that.untilMs);case NoSendReason_CommunityClosing():
return communityClosing(_that.dissolvesAtMs);case NoSendReason_NotInChannel():
return notInChannel();case NoSendReason_AccountReadOnly():
return accountReadOnly();case NoSendReason_Archive():
return archive();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  chatNotActive,TResult? Function()?  peerBlocked,TResult? Function( ChatAlert alert)?  chatAlert,TResult? Function()?  adminsOnly,TResult? Function()?  mutedAll,TResult? Function( PlatformInt64 untilMs)?  muted,TResult? Function( PlatformInt64 dissolvesAtMs)?  communityClosing,TResult? Function()?  notInChannel,TResult? Function()?  accountReadOnly,TResult? Function()?  archive,}) {final _that = this;
switch (_that) {
case NoSendReason_ChatNotActive() when chatNotActive != null:
return chatNotActive();case NoSendReason_PeerBlocked() when peerBlocked != null:
return peerBlocked();case NoSendReason_ChatAlert() when chatAlert != null:
return chatAlert(_that.alert);case NoSendReason_AdminsOnly() when adminsOnly != null:
return adminsOnly();case NoSendReason_MutedAll() when mutedAll != null:
return mutedAll();case NoSendReason_Muted() when muted != null:
return muted(_that.untilMs);case NoSendReason_CommunityClosing() when communityClosing != null:
return communityClosing(_that.dissolvesAtMs);case NoSendReason_NotInChannel() when notInChannel != null:
return notInChannel();case NoSendReason_AccountReadOnly() when accountReadOnly != null:
return accountReadOnly();case NoSendReason_Archive() when archive != null:
return archive();case _:
  return null;

}
}

}

/// @nodoc


class NoSendReason_ChatNotActive extends NoSendReason {
  const NoSendReason_ChatNotActive(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_ChatNotActive);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoSendReason.chatNotActive()';
}


}




/// @nodoc


class NoSendReason_PeerBlocked extends NoSendReason {
  const NoSendReason_PeerBlocked(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_PeerBlocked);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoSendReason.peerBlocked()';
}


}




/// @nodoc


class NoSendReason_ChatAlert extends NoSendReason {
  const NoSendReason_ChatAlert({required this.alert}): super._();
  

/// The alert; never [`ChatAlert::ExtraAccount`], which stops
/// nothing, and never [`ChatAlert::IdentityUpdating`], which passes
/// by itself within a minute.
 final  ChatAlert alert;

/// Create a copy of NoSendReason
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NoSendReason_ChatAlertCopyWith<NoSendReason_ChatAlert> get copyWith => _$NoSendReason_ChatAlertCopyWithImpl<NoSendReason_ChatAlert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_ChatAlert&&(identical(other.alert, alert) || other.alert == alert));
}


@override
int get hashCode {
    return Object.hash(runtimeType,alert);
}

@override
String toString() {
    return 'NoSendReason.chatAlert(alert: $alert)';
}


}

/// @nodoc
abstract mixin class $NoSendReason_ChatAlertCopyWith<$Res> implements $NoSendReasonCopyWith<$Res> {
  factory $NoSendReason_ChatAlertCopyWith(NoSendReason_ChatAlert value, $Res Function(NoSendReason_ChatAlert) _then) = _$NoSendReason_ChatAlertCopyWithImpl;
@useResult
$Res call({
 ChatAlert alert
});




}
/// @nodoc
class _$NoSendReason_ChatAlertCopyWithImpl<$Res>
    implements $NoSendReason_ChatAlertCopyWith<$Res> {
  _$NoSendReason_ChatAlertCopyWithImpl(this._self, this._then);

  final NoSendReason_ChatAlert _self;
  final $Res Function(NoSendReason_ChatAlert) _then;

/// Create a copy of NoSendReason
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? alert = null,}) {
  return _then(NoSendReason_ChatAlert(
alert: null == alert ? _self.alert : alert // ignore: cast_nullable_to_non_nullable
as ChatAlert,
  ));
}


}

/// @nodoc


class NoSendReason_AdminsOnly extends NoSendReason {
  const NoSendReason_AdminsOnly(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_AdminsOnly);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoSendReason.adminsOnly()';
}


}




/// @nodoc


class NoSendReason_MutedAll extends NoSendReason {
  const NoSendReason_MutedAll(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_MutedAll);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoSendReason.mutedAll()';
}


}




/// @nodoc


class NoSendReason_Muted extends NoSendReason {
  const NoSendReason_Muted({required this.untilMs}): super._();
  

/// Until when, milliseconds since the Unix epoch.
 final  PlatformInt64 untilMs;

/// Create a copy of NoSendReason
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NoSendReason_MutedCopyWith<NoSendReason_Muted> get copyWith => _$NoSendReason_MutedCopyWithImpl<NoSendReason_Muted>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_Muted&&(identical(other.untilMs, untilMs) || other.untilMs == untilMs));
}


@override
int get hashCode {
    return Object.hash(runtimeType,untilMs);
}

@override
String toString() {
    return 'NoSendReason.muted(untilMs: $untilMs)';
}


}

/// @nodoc
abstract mixin class $NoSendReason_MutedCopyWith<$Res> implements $NoSendReasonCopyWith<$Res> {
  factory $NoSendReason_MutedCopyWith(NoSendReason_Muted value, $Res Function(NoSendReason_Muted) _then) = _$NoSendReason_MutedCopyWithImpl;
@useResult
$Res call({
 PlatformInt64 untilMs
});




}
/// @nodoc
class _$NoSendReason_MutedCopyWithImpl<$Res>
    implements $NoSendReason_MutedCopyWith<$Res> {
  _$NoSendReason_MutedCopyWithImpl(this._self, this._then);

  final NoSendReason_Muted _self;
  final $Res Function(NoSendReason_Muted) _then;

/// Create a copy of NoSendReason
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? untilMs = null,}) {
  return _then(NoSendReason_Muted(
untilMs: null == untilMs ? _self.untilMs : untilMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

/// @nodoc


class NoSendReason_CommunityClosing extends NoSendReason {
  const NoSendReason_CommunityClosing({required this.dissolvesAtMs}): super._();
  

/// When the community will be dissolved, milliseconds since the Unix
/// epoch (`CommunityView::dissolves_at_ms`).
 final  PlatformInt64 dissolvesAtMs;

/// Create a copy of NoSendReason
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NoSendReason_CommunityClosingCopyWith<NoSendReason_CommunityClosing> get copyWith => _$NoSendReason_CommunityClosingCopyWithImpl<NoSendReason_CommunityClosing>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_CommunityClosing&&(identical(other.dissolvesAtMs, dissolvesAtMs) || other.dissolvesAtMs == dissolvesAtMs));
}


@override
int get hashCode {
    return Object.hash(runtimeType,dissolvesAtMs);
}

@override
String toString() {
    return 'NoSendReason.communityClosing(dissolvesAtMs: $dissolvesAtMs)';
}


}

/// @nodoc
abstract mixin class $NoSendReason_CommunityClosingCopyWith<$Res> implements $NoSendReasonCopyWith<$Res> {
  factory $NoSendReason_CommunityClosingCopyWith(NoSendReason_CommunityClosing value, $Res Function(NoSendReason_CommunityClosing) _then) = _$NoSendReason_CommunityClosingCopyWithImpl;
@useResult
$Res call({
 PlatformInt64 dissolvesAtMs
});




}
/// @nodoc
class _$NoSendReason_CommunityClosingCopyWithImpl<$Res>
    implements $NoSendReason_CommunityClosingCopyWith<$Res> {
  _$NoSendReason_CommunityClosingCopyWithImpl(this._self, this._then);

  final NoSendReason_CommunityClosing _self;
  final $Res Function(NoSendReason_CommunityClosing) _then;

/// Create a copy of NoSendReason
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? dissolvesAtMs = null,}) {
  return _then(NoSendReason_CommunityClosing(
dissolvesAtMs: null == dissolvesAtMs ? _self.dissolvesAtMs : dissolvesAtMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

/// @nodoc


class NoSendReason_NotInChannel extends NoSendReason {
  const NoSendReason_NotInChannel(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_NotInChannel);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoSendReason.notInChannel()';
}


}




/// @nodoc


class NoSendReason_AccountReadOnly extends NoSendReason {
  const NoSendReason_AccountReadOnly(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_AccountReadOnly);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoSendReason.accountReadOnly()';
}


}




/// @nodoc


class NoSendReason_Archive extends NoSendReason {
  const NoSendReason_Archive(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoSendReason_Archive);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoSendReason.archive()';
}


}




/// @nodoc
mixin _$SendState {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendState);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendState()';
}


}

/// @nodoc
class $SendStateCopyWith<$Res>  {
$SendStateCopyWith(SendState _, $Res Function(SendState) __);
}


/// Adds pattern-matching-related methods to [SendState].
extension SendStatePatterns on SendState {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( SendState_Sending value)?  sending,TResult Function( SendState_Waiting value)?  waiting,TResult Function( SendState_AsksForServer value)?  asksForServer,TResult Function( SendState_Sent value)?  sent,TResult Function( SendState_Delivered value)?  delivered,TResult Function( SendState_NotReceived value)?  notReceived,TResult Function( SendState_Failed value)?  failed,TResult Function( SendState_NotRecalled value)?  notRecalled,required TResult orElse(),}){
final _that = this;
switch (_that) {
case SendState_Sending() when sending != null:
return sending(_that);case SendState_Waiting() when waiting != null:
return waiting(_that);case SendState_AsksForServer() when asksForServer != null:
return asksForServer(_that);case SendState_Sent() when sent != null:
return sent(_that);case SendState_Delivered() when delivered != null:
return delivered(_that);case SendState_NotReceived() when notReceived != null:
return notReceived(_that);case SendState_Failed() when failed != null:
return failed(_that);case SendState_NotRecalled() when notRecalled != null:
return notRecalled(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( SendState_Sending value)  sending,required TResult Function( SendState_Waiting value)  waiting,required TResult Function( SendState_AsksForServer value)  asksForServer,required TResult Function( SendState_Sent value)  sent,required TResult Function( SendState_Delivered value)  delivered,required TResult Function( SendState_NotReceived value)  notReceived,required TResult Function( SendState_Failed value)  failed,required TResult Function( SendState_NotRecalled value)  notRecalled,}){
final _that = this;
switch (_that) {
case SendState_Sending():
return sending(_that);case SendState_Waiting():
return waiting(_that);case SendState_AsksForServer():
return asksForServer(_that);case SendState_Sent():
return sent(_that);case SendState_Delivered():
return delivered(_that);case SendState_NotReceived():
return notReceived(_that);case SendState_Failed():
return failed(_that);case SendState_NotRecalled():
return notRecalled(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( SendState_Sending value)?  sending,TResult? Function( SendState_Waiting value)?  waiting,TResult? Function( SendState_AsksForServer value)?  asksForServer,TResult? Function( SendState_Sent value)?  sent,TResult? Function( SendState_Delivered value)?  delivered,TResult? Function( SendState_NotReceived value)?  notReceived,TResult? Function( SendState_Failed value)?  failed,TResult? Function( SendState_NotRecalled value)?  notRecalled,}){
final _that = this;
switch (_that) {
case SendState_Sending() when sending != null:
return sending(_that);case SendState_Waiting() when waiting != null:
return waiting(_that);case SendState_AsksForServer() when asksForServer != null:
return asksForServer(_that);case SendState_Sent() when sent != null:
return sent(_that);case SendState_Delivered() when delivered != null:
return delivered(_that);case SendState_NotReceived() when notReceived != null:
return notReceived(_that);case SendState_Failed() when failed != null:
return failed(_that);case SendState_NotRecalled() when notRecalled != null:
return notRecalled(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  sending,TResult Function( WaitReason reason)?  waiting,TResult Function()?  asksForServer,TResult Function()?  sent,TResult Function()?  delivered,TResult Function()?  notReceived,TResult Function( UsirError error)?  failed,TResult Function( UsirError error)?  notRecalled,required TResult orElse(),}) {final _that = this;
switch (_that) {
case SendState_Sending() when sending != null:
return sending();case SendState_Waiting() when waiting != null:
return waiting(_that.reason);case SendState_AsksForServer() when asksForServer != null:
return asksForServer();case SendState_Sent() when sent != null:
return sent();case SendState_Delivered() when delivered != null:
return delivered();case SendState_NotReceived() when notReceived != null:
return notReceived();case SendState_Failed() when failed != null:
return failed(_that.error);case SendState_NotRecalled() when notRecalled != null:
return notRecalled(_that.error);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  sending,required TResult Function( WaitReason reason)  waiting,required TResult Function()  asksForServer,required TResult Function()  sent,required TResult Function()  delivered,required TResult Function()  notReceived,required TResult Function( UsirError error)  failed,required TResult Function( UsirError error)  notRecalled,}) {final _that = this;
switch (_that) {
case SendState_Sending():
return sending();case SendState_Waiting():
return waiting(_that.reason);case SendState_AsksForServer():
return asksForServer();case SendState_Sent():
return sent();case SendState_Delivered():
return delivered();case SendState_NotReceived():
return notReceived();case SendState_Failed():
return failed(_that.error);case SendState_NotRecalled():
return notRecalled(_that.error);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  sending,TResult? Function( WaitReason reason)?  waiting,TResult? Function()?  asksForServer,TResult? Function()?  sent,TResult? Function()?  delivered,TResult? Function()?  notReceived,TResult? Function( UsirError error)?  failed,TResult? Function( UsirError error)?  notRecalled,}) {final _that = this;
switch (_that) {
case SendState_Sending() when sending != null:
return sending();case SendState_Waiting() when waiting != null:
return waiting(_that.reason);case SendState_AsksForServer() when asksForServer != null:
return asksForServer();case SendState_Sent() when sent != null:
return sent();case SendState_Delivered() when delivered != null:
return delivered();case SendState_NotReceived() when notReceived != null:
return notReceived();case SendState_Failed() when failed != null:
return failed(_that.error);case SendState_NotRecalled() when notRecalled != null:
return notRecalled(_that.error);case _:
  return null;

}
}

}

/// @nodoc


class SendState_Sending extends SendState {
  const SendState_Sending(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendState_Sending);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendState.sending()';
}


}




/// @nodoc


class SendState_Waiting extends SendState {
  const SendState_Waiting({required this.reason}): super._();
  

/// What it waits for.
 final  WaitReason reason;

/// Create a copy of SendState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SendState_WaitingCopyWith<SendState_Waiting> get copyWith => _$SendState_WaitingCopyWithImpl<SendState_Waiting>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendState_Waiting&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,reason);
}

@override
String toString() {
    return 'SendState.waiting(reason: $reason)';
}


}

/// @nodoc
abstract mixin class $SendState_WaitingCopyWith<$Res> implements $SendStateCopyWith<$Res> {
  factory $SendState_WaitingCopyWith(SendState_Waiting value, $Res Function(SendState_Waiting) _then) = _$SendState_WaitingCopyWithImpl;
@useResult
$Res call({
 WaitReason reason
});




}
/// @nodoc
class _$SendState_WaitingCopyWithImpl<$Res>
    implements $SendState_WaitingCopyWith<$Res> {
  _$SendState_WaitingCopyWithImpl(this._self, this._then);

  final SendState_Waiting _self;
  final $Res Function(SendState_Waiting) _then;

/// Create a copy of SendState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? reason = null,}) {
  return _then(SendState_Waiting(
reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as WaitReason,
  ));
}


}

/// @nodoc


class SendState_AsksForServer extends SendState {
  const SendState_AsksForServer(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendState_AsksForServer);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendState.asksForServer()';
}


}




/// @nodoc


class SendState_Sent extends SendState {
  const SendState_Sent(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendState_Sent);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendState.sent()';
}


}




/// @nodoc


class SendState_Delivered extends SendState {
  const SendState_Delivered(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendState_Delivered);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendState.delivered()';
}


}




/// @nodoc


class SendState_NotReceived extends SendState {
  const SendState_NotReceived(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendState_NotReceived);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SendState.notReceived()';
}


}




/// @nodoc


class SendState_Failed extends SendState {
  const SendState_Failed({required this.error}): super._();
  

/// Why.
 final  UsirError error;

/// Create a copy of SendState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SendState_FailedCopyWith<SendState_Failed> get copyWith => _$SendState_FailedCopyWithImpl<SendState_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendState_Failed&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode {
    return Object.hash(runtimeType,error);
}

@override
String toString() {
    return 'SendState.failed(error: $error)';
}


}

/// @nodoc
abstract mixin class $SendState_FailedCopyWith<$Res> implements $SendStateCopyWith<$Res> {
  factory $SendState_FailedCopyWith(SendState_Failed value, $Res Function(SendState_Failed) _then) = _$SendState_FailedCopyWithImpl;
@useResult
$Res call({
 UsirError error
});




}
/// @nodoc
class _$SendState_FailedCopyWithImpl<$Res>
    implements $SendState_FailedCopyWith<$Res> {
  _$SendState_FailedCopyWithImpl(this._self, this._then);

  final SendState_Failed _self;
  final $Res Function(SendState_Failed) _then;

/// Create a copy of SendState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(SendState_Failed(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as UsirError,
  ));
}


}

/// @nodoc


class SendState_NotRecalled extends SendState {
  const SendState_NotRecalled({required this.error}): super._();
  

/// Why.
 final  UsirError error;

/// Create a copy of SendState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SendState_NotRecalledCopyWith<SendState_NotRecalled> get copyWith => _$SendState_NotRecalledCopyWithImpl<SendState_NotRecalled>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SendState_NotRecalled&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode {
    return Object.hash(runtimeType,error);
}

@override
String toString() {
    return 'SendState.notRecalled(error: $error)';
}


}

/// @nodoc
abstract mixin class $SendState_NotRecalledCopyWith<$Res> implements $SendStateCopyWith<$Res> {
  factory $SendState_NotRecalledCopyWith(SendState_NotRecalled value, $Res Function(SendState_NotRecalled) _then) = _$SendState_NotRecalledCopyWithImpl;
@useResult
$Res call({
 UsirError error
});




}
/// @nodoc
class _$SendState_NotRecalledCopyWithImpl<$Res>
    implements $SendState_NotRecalledCopyWith<$Res> {
  _$SendState_NotRecalledCopyWithImpl(this._self, this._then);

  final SendState_NotRecalled _self;
  final $Res Function(SendState_NotRecalled) _then;

/// Create a copy of SendState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(SendState_NotRecalled(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as UsirError,
  ));
}


}

/// @nodoc
mixin _$TimelineDiff {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineDiff);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'TimelineDiff()';
}


}

/// @nodoc
class $TimelineDiffCopyWith<$Res>  {
$TimelineDiffCopyWith(TimelineDiff _, $Res Function(TimelineDiff) __);
}


/// Adds pattern-matching-related methods to [TimelineDiff].
extension TimelineDiffPatterns on TimelineDiff {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( TimelineDiff_Reset value)?  reset,TResult Function( TimelineDiff_Insert value)?  insert,TResult Function( TimelineDiff_Update value)?  update,TResult Function( TimelineDiff_Remove value)?  remove,required TResult orElse(),}){
final _that = this;
switch (_that) {
case TimelineDiff_Reset() when reset != null:
return reset(_that);case TimelineDiff_Insert() when insert != null:
return insert(_that);case TimelineDiff_Update() when update != null:
return update(_that);case TimelineDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( TimelineDiff_Reset value)  reset,required TResult Function( TimelineDiff_Insert value)  insert,required TResult Function( TimelineDiff_Update value)  update,required TResult Function( TimelineDiff_Remove value)  remove,}){
final _that = this;
switch (_that) {
case TimelineDiff_Reset():
return reset(_that);case TimelineDiff_Insert():
return insert(_that);case TimelineDiff_Update():
return update(_that);case TimelineDiff_Remove():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( TimelineDiff_Reset value)?  reset,TResult? Function( TimelineDiff_Insert value)?  insert,TResult? Function( TimelineDiff_Update value)?  update,TResult? Function( TimelineDiff_Remove value)?  remove,}){
final _that = this;
switch (_that) {
case TimelineDiff_Reset() when reset != null:
return reset(_that);case TimelineDiff_Insert() when insert != null:
return insert(_that);case TimelineDiff_Update() when update != null:
return update(_that);case TimelineDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<TimelineItem> items)?  reset,TResult Function( int index,  TimelineItem item)?  insert,TResult Function( int index,  TimelineItem item)?  update,TResult Function( int index)?  remove,required TResult orElse(),}) {final _that = this;
switch (_that) {
case TimelineDiff_Reset() when reset != null:
return reset(_that.items);case TimelineDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case TimelineDiff_Update() when update != null:
return update(_that.index,_that.item);case TimelineDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<TimelineItem> items)  reset,required TResult Function( int index,  TimelineItem item)  insert,required TResult Function( int index,  TimelineItem item)  update,required TResult Function( int index)  remove,}) {final _that = this;
switch (_that) {
case TimelineDiff_Reset():
return reset(_that.items);case TimelineDiff_Insert():
return insert(_that.index,_that.item);case TimelineDiff_Update():
return update(_that.index,_that.item);case TimelineDiff_Remove():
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<TimelineItem> items)?  reset,TResult? Function( int index,  TimelineItem item)?  insert,TResult? Function( int index,  TimelineItem item)?  update,TResult? Function( int index)?  remove,}) {final _that = this;
switch (_that) {
case TimelineDiff_Reset() when reset != null:
return reset(_that.items);case TimelineDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case TimelineDiff_Update() when update != null:
return update(_that.index,_that.item);case TimelineDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return null;

}
}

}

/// @nodoc


class TimelineDiff_Reset extends TimelineDiff {
  const TimelineDiff_Reset({required  List<TimelineItem> items}): _items = items,super._();
  

/// Every item, in order.
 final  List<TimelineItem> _items;
/// Every item, in order.
 List<TimelineItem> get items {
  if (_items is EqualUnmodifiableListView) return _items;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_items);
}


/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TimelineDiff_ResetCopyWith<TimelineDiff_Reset> get copyWith => _$TimelineDiff_ResetCopyWithImpl<TimelineDiff_Reset>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineDiff_Reset&&const DeepCollectionEquality().equals(other.items, _items));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_items));
}

@override
String toString() {
    return 'TimelineDiff.reset(items: $items)';
}


}

/// @nodoc
abstract mixin class $TimelineDiff_ResetCopyWith<$Res> implements $TimelineDiffCopyWith<$Res> {
  factory $TimelineDiff_ResetCopyWith(TimelineDiff_Reset value, $Res Function(TimelineDiff_Reset) _then) = _$TimelineDiff_ResetCopyWithImpl;
@useResult
$Res call({
 List<TimelineItem> items
});




}
/// @nodoc
class _$TimelineDiff_ResetCopyWithImpl<$Res>
    implements $TimelineDiff_ResetCopyWith<$Res> {
  _$TimelineDiff_ResetCopyWithImpl(this._self, this._then);

  final TimelineDiff_Reset _self;
  final $Res Function(TimelineDiff_Reset) _then;

/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? items = null,}) {
  return _then(TimelineDiff_Reset(
items: null == items ? _self._items : items // ignore: cast_nullable_to_non_nullable
as List<TimelineItem>,
  ));
}


}

/// @nodoc


class TimelineDiff_Insert extends TimelineDiff {
  const TimelineDiff_Insert({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The new item.
 final  TimelineItem item;

/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TimelineDiff_InsertCopyWith<TimelineDiff_Insert> get copyWith => _$TimelineDiff_InsertCopyWithImpl<TimelineDiff_Insert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineDiff_Insert&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'TimelineDiff.insert(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $TimelineDiff_InsertCopyWith<$Res> implements $TimelineDiffCopyWith<$Res> {
  factory $TimelineDiff_InsertCopyWith(TimelineDiff_Insert value, $Res Function(TimelineDiff_Insert) _then) = _$TimelineDiff_InsertCopyWithImpl;
@useResult
$Res call({
 int index, TimelineItem item
});


$TimelineItemCopyWith<$Res> get item;

}
/// @nodoc
class _$TimelineDiff_InsertCopyWithImpl<$Res>
    implements $TimelineDiff_InsertCopyWith<$Res> {
  _$TimelineDiff_InsertCopyWithImpl(this._self, this._then);

  final TimelineDiff_Insert _self;
  final $Res Function(TimelineDiff_Insert) _then;

/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(TimelineDiff_Insert(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as TimelineItem,
  ));
}

/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$TimelineItemCopyWith<$Res> get item {
  
  return $TimelineItemCopyWith<$Res>(_self.item, (value) {
    return _then(_self.copyWith(item: value));
  });
}
}

/// @nodoc


class TimelineDiff_Update extends TimelineDiff {
  const TimelineDiff_Update({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The item as it is now.
 final  TimelineItem item;

/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TimelineDiff_UpdateCopyWith<TimelineDiff_Update> get copyWith => _$TimelineDiff_UpdateCopyWithImpl<TimelineDiff_Update>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineDiff_Update&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'TimelineDiff.update(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $TimelineDiff_UpdateCopyWith<$Res> implements $TimelineDiffCopyWith<$Res> {
  factory $TimelineDiff_UpdateCopyWith(TimelineDiff_Update value, $Res Function(TimelineDiff_Update) _then) = _$TimelineDiff_UpdateCopyWithImpl;
@useResult
$Res call({
 int index, TimelineItem item
});


$TimelineItemCopyWith<$Res> get item;

}
/// @nodoc
class _$TimelineDiff_UpdateCopyWithImpl<$Res>
    implements $TimelineDiff_UpdateCopyWith<$Res> {
  _$TimelineDiff_UpdateCopyWithImpl(this._self, this._then);

  final TimelineDiff_Update _self;
  final $Res Function(TimelineDiff_Update) _then;

/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(TimelineDiff_Update(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as TimelineItem,
  ));
}

/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$TimelineItemCopyWith<$Res> get item {
  
  return $TimelineItemCopyWith<$Res>(_self.item, (value) {
    return _then(_self.copyWith(item: value));
  });
}
}

/// @nodoc


class TimelineDiff_Remove extends TimelineDiff {
  const TimelineDiff_Remove({required this.index}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;

/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TimelineDiff_RemoveCopyWith<TimelineDiff_Remove> get copyWith => _$TimelineDiff_RemoveCopyWithImpl<TimelineDiff_Remove>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineDiff_Remove&&(identical(other.index, index) || other.index == index));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index);
}

@override
String toString() {
    return 'TimelineDiff.remove(index: $index)';
}


}

/// @nodoc
abstract mixin class $TimelineDiff_RemoveCopyWith<$Res> implements $TimelineDiffCopyWith<$Res> {
  factory $TimelineDiff_RemoveCopyWith(TimelineDiff_Remove value, $Res Function(TimelineDiff_Remove) _then) = _$TimelineDiff_RemoveCopyWithImpl;
@useResult
$Res call({
 int index
});




}
/// @nodoc
class _$TimelineDiff_RemoveCopyWithImpl<$Res>
    implements $TimelineDiff_RemoveCopyWith<$Res> {
  _$TimelineDiff_RemoveCopyWithImpl(this._self, this._then);

  final TimelineDiff_Remove _self;
  final $Res Function(TimelineDiff_Remove) _then;

/// Create a copy of TimelineDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,}) {
  return _then(TimelineDiff_Remove(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc
mixin _$TimelineItem {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineItem);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'TimelineItem()';
}


}

/// @nodoc
class $TimelineItemCopyWith<$Res>  {
$TimelineItemCopyWith(TimelineItem _, $Res Function(TimelineItem) __);
}


/// Adds pattern-matching-related methods to [TimelineItem].
extension TimelineItemPatterns on TimelineItem {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( TimelineItem_Message value)?  message,TResult Function( TimelineItem_Note value)?  note,TResult Function( TimelineItem_Gap value)?  gap,required TResult orElse(),}){
final _that = this;
switch (_that) {
case TimelineItem_Message() when message != null:
return message(_that);case TimelineItem_Note() when note != null:
return note(_that);case TimelineItem_Gap() when gap != null:
return gap(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( TimelineItem_Message value)  message,required TResult Function( TimelineItem_Note value)  note,required TResult Function( TimelineItem_Gap value)  gap,}){
final _that = this;
switch (_that) {
case TimelineItem_Message():
return message(_that);case TimelineItem_Note():
return note(_that);case TimelineItem_Gap():
return gap(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( TimelineItem_Message value)?  message,TResult? Function( TimelineItem_Note value)?  note,TResult? Function( TimelineItem_Gap value)?  gap,}){
final _that = this;
switch (_that) {
case TimelineItem_Message() when message != null:
return message(_that);case TimelineItem_Note() when note != null:
return note(_that);case TimelineItem_Gap() when gap != null:
return gap(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( MessageView message)?  message,TResult Function( String id,  PlatformInt64 atMs,  TimelineNote note)?  note,TResult Function( String id,  GapState state)?  gap,required TResult orElse(),}) {final _that = this;
switch (_that) {
case TimelineItem_Message() when message != null:
return message(_that.message);case TimelineItem_Note() when note != null:
return note(_that.id,_that.atMs,_that.note);case TimelineItem_Gap() when gap != null:
return gap(_that.id,_that.state);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( MessageView message)  message,required TResult Function( String id,  PlatformInt64 atMs,  TimelineNote note)  note,required TResult Function( String id,  GapState state)  gap,}) {final _that = this;
switch (_that) {
case TimelineItem_Message():
return message(_that.message);case TimelineItem_Note():
return note(_that.id,_that.atMs,_that.note);case TimelineItem_Gap():
return gap(_that.id,_that.state);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( MessageView message)?  message,TResult? Function( String id,  PlatformInt64 atMs,  TimelineNote note)?  note,TResult? Function( String id,  GapState state)?  gap,}) {final _that = this;
switch (_that) {
case TimelineItem_Message() when message != null:
return message(_that.message);case TimelineItem_Note() when note != null:
return note(_that.id,_that.atMs,_that.note);case TimelineItem_Gap() when gap != null:
return gap(_that.id,_that.state);case _:
  return null;

}
}

}

/// @nodoc


class TimelineItem_Message extends TimelineItem {
  const TimelineItem_Message({required this.message}): super._();
  

/// The message.
 final  MessageView message;

/// Create a copy of TimelineItem
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TimelineItem_MessageCopyWith<TimelineItem_Message> get copyWith => _$TimelineItem_MessageCopyWithImpl<TimelineItem_Message>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineItem_Message&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode {
    return Object.hash(runtimeType,message);
}

@override
String toString() {
    return 'TimelineItem.message(message: $message)';
}


}

/// @nodoc
abstract mixin class $TimelineItem_MessageCopyWith<$Res> implements $TimelineItemCopyWith<$Res> {
  factory $TimelineItem_MessageCopyWith(TimelineItem_Message value, $Res Function(TimelineItem_Message) _then) = _$TimelineItem_MessageCopyWithImpl;
@useResult
$Res call({
 MessageView message
});




}
/// @nodoc
class _$TimelineItem_MessageCopyWithImpl<$Res>
    implements $TimelineItem_MessageCopyWith<$Res> {
  _$TimelineItem_MessageCopyWithImpl(this._self, this._then);

  final TimelineItem_Message _self;
  final $Res Function(TimelineItem_Message) _then;

/// Create a copy of TimelineItem
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(TimelineItem_Message(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as MessageView,
  ));
}


}

/// @nodoc


class TimelineItem_Note extends TimelineItem {
  const TimelineItem_Note({required this.id, required this.atMs, required this.note}): super._();
  

/// Opaque; constant for the item.
 final  String id;
/// When, milliseconds since the Unix epoch.
 final  PlatformInt64 atMs;
/// What.
 final  TimelineNote note;

/// Create a copy of TimelineItem
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TimelineItem_NoteCopyWith<TimelineItem_Note> get copyWith => _$TimelineItem_NoteCopyWithImpl<TimelineItem_Note>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineItem_Note&&(identical(other.id, id) || other.id == id)&&(identical(other.atMs, atMs) || other.atMs == atMs)&&(identical(other.note, note) || other.note == note));
}


@override
int get hashCode {
    return Object.hash(runtimeType,id,atMs,note);
}

@override
String toString() {
    return 'TimelineItem.note(id: $id, atMs: $atMs, note: $note)';
}


}

/// @nodoc
abstract mixin class $TimelineItem_NoteCopyWith<$Res> implements $TimelineItemCopyWith<$Res> {
  factory $TimelineItem_NoteCopyWith(TimelineItem_Note value, $Res Function(TimelineItem_Note) _then) = _$TimelineItem_NoteCopyWithImpl;
@useResult
$Res call({
 String id, PlatformInt64 atMs, TimelineNote note
});


$TimelineNoteCopyWith<$Res> get note;

}
/// @nodoc
class _$TimelineItem_NoteCopyWithImpl<$Res>
    implements $TimelineItem_NoteCopyWith<$Res> {
  _$TimelineItem_NoteCopyWithImpl(this._self, this._then);

  final TimelineItem_Note _self;
  final $Res Function(TimelineItem_Note) _then;

/// Create a copy of TimelineItem
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,Object? atMs = null,Object? note = null,}) {
  return _then(TimelineItem_Note(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,atMs: null == atMs ? _self.atMs : atMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64,note: null == note ? _self.note : note // ignore: cast_nullable_to_non_nullable
as TimelineNote,
  ));
}

/// Create a copy of TimelineItem
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$TimelineNoteCopyWith<$Res> get note {
  
  return $TimelineNoteCopyWith<$Res>(_self.note, (value) {
    return _then(_self.copyWith(note: value));
  });
}
}

/// @nodoc


class TimelineItem_Gap extends TimelineItem {
  const TimelineItem_Gap({required this.id, required this.state}): super._();
  

/// Opaque; constant for the item.
 final  String id;
/// How far it is.
 final  GapState state;

/// Create a copy of TimelineItem
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TimelineItem_GapCopyWith<TimelineItem_Gap> get copyWith => _$TimelineItem_GapCopyWithImpl<TimelineItem_Gap>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineItem_Gap&&(identical(other.id, id) || other.id == id)&&(identical(other.state, state) || other.state == state));
}


@override
int get hashCode {
    return Object.hash(runtimeType,id,state);
}

@override
String toString() {
    return 'TimelineItem.gap(id: $id, state: $state)';
}


}

/// @nodoc
abstract mixin class $TimelineItem_GapCopyWith<$Res> implements $TimelineItemCopyWith<$Res> {
  factory $TimelineItem_GapCopyWith(TimelineItem_Gap value, $Res Function(TimelineItem_Gap) _then) = _$TimelineItem_GapCopyWithImpl;
@useResult
$Res call({
 String id, GapState state
});


$GapStateCopyWith<$Res> get state;

}
/// @nodoc
class _$TimelineItem_GapCopyWithImpl<$Res>
    implements $TimelineItem_GapCopyWith<$Res> {
  _$TimelineItem_GapCopyWithImpl(this._self, this._then);

  final TimelineItem_Gap _self;
  final $Res Function(TimelineItem_Gap) _then;

/// Create a copy of TimelineItem
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,Object? state = null,}) {
  return _then(TimelineItem_Gap(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,state: null == state ? _self.state : state // ignore: cast_nullable_to_non_nullable
as GapState,
  ));
}

/// Create a copy of TimelineItem
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$GapStateCopyWith<$Res> get state {
  
  return $GapStateCopyWith<$Res>(_self.state, (value) {
    return _then(_self.copyWith(state: value));
  });
}
}

/// @nodoc
mixin _$TimelineNote {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineNote);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'TimelineNote()';
}


}

/// @nodoc
class $TimelineNoteCopyWith<$Res>  {
$TimelineNoteCopyWith(TimelineNote _, $Res Function(TimelineNote) __);
}


/// Adds pattern-matching-related methods to [TimelineNote].
extension TimelineNotePatterns on TimelineNote {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( TimelineNote_ChatStarted value)?  chatStarted,TResult Function( TimelineNote_PeerLeft value)?  peerLeft,TResult Function( TimelineNote_ServerBlocked value)?  serverBlocked,TResult Function( TimelineNote_PeerConfirmed value)?  peerConfirmed,TResult Function( TimelineNote_Member value)?  member,TResult Function( TimelineNote_ChannelRenamed value)?  channelRenamed,TResult Function( TimelineNote_Encrypted value)?  encrypted,required TResult orElse(),}){
final _that = this;
switch (_that) {
case TimelineNote_ChatStarted() when chatStarted != null:
return chatStarted(_that);case TimelineNote_PeerLeft() when peerLeft != null:
return peerLeft(_that);case TimelineNote_ServerBlocked() when serverBlocked != null:
return serverBlocked(_that);case TimelineNote_PeerConfirmed() when peerConfirmed != null:
return peerConfirmed(_that);case TimelineNote_Member() when member != null:
return member(_that);case TimelineNote_ChannelRenamed() when channelRenamed != null:
return channelRenamed(_that);case TimelineNote_Encrypted() when encrypted != null:
return encrypted(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( TimelineNote_ChatStarted value)  chatStarted,required TResult Function( TimelineNote_PeerLeft value)  peerLeft,required TResult Function( TimelineNote_ServerBlocked value)  serverBlocked,required TResult Function( TimelineNote_PeerConfirmed value)  peerConfirmed,required TResult Function( TimelineNote_Member value)  member,required TResult Function( TimelineNote_ChannelRenamed value)  channelRenamed,required TResult Function( TimelineNote_Encrypted value)  encrypted,}){
final _that = this;
switch (_that) {
case TimelineNote_ChatStarted():
return chatStarted(_that);case TimelineNote_PeerLeft():
return peerLeft(_that);case TimelineNote_ServerBlocked():
return serverBlocked(_that);case TimelineNote_PeerConfirmed():
return peerConfirmed(_that);case TimelineNote_Member():
return member(_that);case TimelineNote_ChannelRenamed():
return channelRenamed(_that);case TimelineNote_Encrypted():
return encrypted(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( TimelineNote_ChatStarted value)?  chatStarted,TResult? Function( TimelineNote_PeerLeft value)?  peerLeft,TResult? Function( TimelineNote_ServerBlocked value)?  serverBlocked,TResult? Function( TimelineNote_PeerConfirmed value)?  peerConfirmed,TResult? Function( TimelineNote_Member value)?  member,TResult? Function( TimelineNote_ChannelRenamed value)?  channelRenamed,TResult? Function( TimelineNote_Encrypted value)?  encrypted,}){
final _that = this;
switch (_that) {
case TimelineNote_ChatStarted() when chatStarted != null:
return chatStarted(_that);case TimelineNote_PeerLeft() when peerLeft != null:
return peerLeft(_that);case TimelineNote_ServerBlocked() when serverBlocked != null:
return serverBlocked(_that);case TimelineNote_PeerConfirmed() when peerConfirmed != null:
return peerConfirmed(_that);case TimelineNote_Member() when member != null:
return member(_that);case TimelineNote_ChannelRenamed() when channelRenamed != null:
return channelRenamed(_that);case TimelineNote_Encrypted() when encrypted != null:
return encrypted(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  chatStarted,TResult Function()?  peerLeft,TResult Function()?  serverBlocked,TResult Function()?  peerConfirmed,TResult Function( String? name,  int others,  MemberChange change,  bool byOperator)?  member,TResult Function( String name)?  channelRenamed,TResult Function()?  encrypted,required TResult orElse(),}) {final _that = this;
switch (_that) {
case TimelineNote_ChatStarted() when chatStarted != null:
return chatStarted();case TimelineNote_PeerLeft() when peerLeft != null:
return peerLeft();case TimelineNote_ServerBlocked() when serverBlocked != null:
return serverBlocked();case TimelineNote_PeerConfirmed() when peerConfirmed != null:
return peerConfirmed();case TimelineNote_Member() when member != null:
return member(_that.name,_that.others,_that.change,_that.byOperator);case TimelineNote_ChannelRenamed() when channelRenamed != null:
return channelRenamed(_that.name);case TimelineNote_Encrypted() when encrypted != null:
return encrypted();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  chatStarted,required TResult Function()  peerLeft,required TResult Function()  serverBlocked,required TResult Function()  peerConfirmed,required TResult Function( String? name,  int others,  MemberChange change,  bool byOperator)  member,required TResult Function( String name)  channelRenamed,required TResult Function()  encrypted,}) {final _that = this;
switch (_that) {
case TimelineNote_ChatStarted():
return chatStarted();case TimelineNote_PeerLeft():
return peerLeft();case TimelineNote_ServerBlocked():
return serverBlocked();case TimelineNote_PeerConfirmed():
return peerConfirmed();case TimelineNote_Member():
return member(_that.name,_that.others,_that.change,_that.byOperator);case TimelineNote_ChannelRenamed():
return channelRenamed(_that.name);case TimelineNote_Encrypted():
return encrypted();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  chatStarted,TResult? Function()?  peerLeft,TResult? Function()?  serverBlocked,TResult? Function()?  peerConfirmed,TResult? Function( String? name,  int others,  MemberChange change,  bool byOperator)?  member,TResult? Function( String name)?  channelRenamed,TResult? Function()?  encrypted,}) {final _that = this;
switch (_that) {
case TimelineNote_ChatStarted() when chatStarted != null:
return chatStarted();case TimelineNote_PeerLeft() when peerLeft != null:
return peerLeft();case TimelineNote_ServerBlocked() when serverBlocked != null:
return serverBlocked();case TimelineNote_PeerConfirmed() when peerConfirmed != null:
return peerConfirmed();case TimelineNote_Member() when member != null:
return member(_that.name,_that.others,_that.change,_that.byOperator);case TimelineNote_ChannelRenamed() when channelRenamed != null:
return channelRenamed(_that.name);case TimelineNote_Encrypted() when encrypted != null:
return encrypted();case _:
  return null;

}
}

}

/// @nodoc


class TimelineNote_ChatStarted extends TimelineNote {
  const TimelineNote_ChatStarted(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineNote_ChatStarted);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'TimelineNote.chatStarted()';
}


}




/// @nodoc


class TimelineNote_PeerLeft extends TimelineNote {
  const TimelineNote_PeerLeft(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineNote_PeerLeft);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'TimelineNote.peerLeft()';
}


}




/// @nodoc


class TimelineNote_ServerBlocked extends TimelineNote {
  const TimelineNote_ServerBlocked(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineNote_ServerBlocked);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'TimelineNote.serverBlocked()';
}


}




/// @nodoc


class TimelineNote_PeerConfirmed extends TimelineNote {
  const TimelineNote_PeerConfirmed(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineNote_PeerConfirmed);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'TimelineNote.peerConfirmed()';
}


}




/// @nodoc


class TimelineNote_Member extends TimelineNote {
  const TimelineNote_Member({this.name, required this.others, required this.change, required this.byOperator}): super._();
  

/// The nickname in the community of one of them, if this phone knows
/// one.
 final  String? name;
/// How many there are besides that one. It grows while this goes on.
 final  int others;
/// What happened to all of them.
 final  MemberChange change;
/// Neither the owner nor an admin nor the member is on record for
/// it: the app adds that the operator of the community's server did
/// it.
 final  bool byOperator;

/// Create a copy of TimelineNote
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TimelineNote_MemberCopyWith<TimelineNote_Member> get copyWith => _$TimelineNote_MemberCopyWithImpl<TimelineNote_Member>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineNote_Member&&(identical(other.name, name) || other.name == name)&&(identical(other.others, others) || other.others == others)&&(identical(other.change, change) || other.change == change)&&(identical(other.byOperator, byOperator) || other.byOperator == byOperator));
}


@override
int get hashCode {
    return Object.hash(runtimeType,name,others,change,byOperator);
}

@override
String toString() {
    return 'TimelineNote.member(name: $name, others: $others, change: $change, byOperator: $byOperator)';
}


}

/// @nodoc
abstract mixin class $TimelineNote_MemberCopyWith<$Res> implements $TimelineNoteCopyWith<$Res> {
  factory $TimelineNote_MemberCopyWith(TimelineNote_Member value, $Res Function(TimelineNote_Member) _then) = _$TimelineNote_MemberCopyWithImpl;
@useResult
$Res call({
 String? name, int others, MemberChange change, bool byOperator
});




}
/// @nodoc
class _$TimelineNote_MemberCopyWithImpl<$Res>
    implements $TimelineNote_MemberCopyWith<$Res> {
  _$TimelineNote_MemberCopyWithImpl(this._self, this._then);

  final TimelineNote_Member _self;
  final $Res Function(TimelineNote_Member) _then;

/// Create a copy of TimelineNote
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? name = freezed,Object? others = null,Object? change = null,Object? byOperator = null,}) {
  return _then(TimelineNote_Member(
name: freezed == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String?,others: null == others ? _self.others : others // ignore: cast_nullable_to_non_nullable
as int,change: null == change ? _self.change : change // ignore: cast_nullable_to_non_nullable
as MemberChange,byOperator: null == byOperator ? _self.byOperator : byOperator // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class TimelineNote_ChannelRenamed extends TimelineNote {
  const TimelineNote_ChannelRenamed({required this.name}): super._();
  

/// The new name.
 final  String name;

/// Create a copy of TimelineNote
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$TimelineNote_ChannelRenamedCopyWith<TimelineNote_ChannelRenamed> get copyWith => _$TimelineNote_ChannelRenamedCopyWithImpl<TimelineNote_ChannelRenamed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineNote_ChannelRenamed&&(identical(other.name, name) || other.name == name));
}


@override
int get hashCode {
    return Object.hash(runtimeType,name);
}

@override
String toString() {
    return 'TimelineNote.channelRenamed(name: $name)';
}


}

/// @nodoc
abstract mixin class $TimelineNote_ChannelRenamedCopyWith<$Res> implements $TimelineNoteCopyWith<$Res> {
  factory $TimelineNote_ChannelRenamedCopyWith(TimelineNote_ChannelRenamed value, $Res Function(TimelineNote_ChannelRenamed) _then) = _$TimelineNote_ChannelRenamedCopyWithImpl;
@useResult
$Res call({
 String name
});




}
/// @nodoc
class _$TimelineNote_ChannelRenamedCopyWithImpl<$Res>
    implements $TimelineNote_ChannelRenamedCopyWith<$Res> {
  _$TimelineNote_ChannelRenamedCopyWithImpl(this._self, this._then);

  final TimelineNote_ChannelRenamed _self;
  final $Res Function(TimelineNote_ChannelRenamed) _then;

/// Create a copy of TimelineNote
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? name = null,}) {
  return _then(TimelineNote_ChannelRenamed(
name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class TimelineNote_Encrypted extends TimelineNote {
  const TimelineNote_Encrypted(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is TimelineNote_Encrypted);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'TimelineNote.encrypted()';
}


}




/// @nodoc
mixin _$WindowEdge {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowEdge);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'WindowEdge()';
}


}

/// @nodoc
class $WindowEdgeCopyWith<$Res>  {
$WindowEdgeCopyWith(WindowEdge _, $Res Function(WindowEdge) __);
}


/// Adds pattern-matching-related methods to [WindowEdge].
extension WindowEdgePatterns on WindowEdge {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( WindowEdge_More value)?  more,TResult Function( WindowEdge_Loading value)?  loading,TResult Function( WindowEdge_Failed value)?  failed,TResult Function( WindowEdge_End value)?  end,required TResult orElse(),}){
final _that = this;
switch (_that) {
case WindowEdge_More() when more != null:
return more(_that);case WindowEdge_Loading() when loading != null:
return loading(_that);case WindowEdge_Failed() when failed != null:
return failed(_that);case WindowEdge_End() when end != null:
return end(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( WindowEdge_More value)  more,required TResult Function( WindowEdge_Loading value)  loading,required TResult Function( WindowEdge_Failed value)  failed,required TResult Function( WindowEdge_End value)  end,}){
final _that = this;
switch (_that) {
case WindowEdge_More():
return more(_that);case WindowEdge_Loading():
return loading(_that);case WindowEdge_Failed():
return failed(_that);case WindowEdge_End():
return end(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( WindowEdge_More value)?  more,TResult? Function( WindowEdge_Loading value)?  loading,TResult? Function( WindowEdge_Failed value)?  failed,TResult? Function( WindowEdge_End value)?  end,}){
final _that = this;
switch (_that) {
case WindowEdge_More() when more != null:
return more(_that);case WindowEdge_Loading() when loading != null:
return loading(_that);case WindowEdge_Failed() when failed != null:
return failed(_that);case WindowEdge_End() when end != null:
return end(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  more,TResult Function()?  loading,TResult Function( UsirError error)?  failed,TResult Function( HistoryStart? start)?  end,required TResult orElse(),}) {final _that = this;
switch (_that) {
case WindowEdge_More() when more != null:
return more();case WindowEdge_Loading() when loading != null:
return loading();case WindowEdge_Failed() when failed != null:
return failed(_that.error);case WindowEdge_End() when end != null:
return end(_that.start);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  more,required TResult Function()  loading,required TResult Function( UsirError error)  failed,required TResult Function( HistoryStart? start)  end,}) {final _that = this;
switch (_that) {
case WindowEdge_More():
return more();case WindowEdge_Loading():
return loading();case WindowEdge_Failed():
return failed(_that.error);case WindowEdge_End():
return end(_that.start);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  more,TResult? Function()?  loading,TResult? Function( UsirError error)?  failed,TResult? Function( HistoryStart? start)?  end,}) {final _that = this;
switch (_that) {
case WindowEdge_More() when more != null:
return more();case WindowEdge_Loading() when loading != null:
return loading();case WindowEdge_Failed() when failed != null:
return failed(_that.error);case WindowEdge_End() when end != null:
return end(_that.start);case _:
  return null;

}
}

}

/// @nodoc


class WindowEdge_More extends WindowEdge {
  const WindowEdge_More(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowEdge_More);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'WindowEdge.more()';
}


}




/// @nodoc


class WindowEdge_Loading extends WindowEdge {
  const WindowEdge_Loading(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowEdge_Loading);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'WindowEdge.loading()';
}


}




/// @nodoc


class WindowEdge_Failed extends WindowEdge {
  const WindowEdge_Failed({required this.error}): super._();
  

/// Why.
 final  UsirError error;

/// Create a copy of WindowEdge
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$WindowEdge_FailedCopyWith<WindowEdge_Failed> get copyWith => _$WindowEdge_FailedCopyWithImpl<WindowEdge_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowEdge_Failed&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode {
    return Object.hash(runtimeType,error);
}

@override
String toString() {
    return 'WindowEdge.failed(error: $error)';
}


}

/// @nodoc
abstract mixin class $WindowEdge_FailedCopyWith<$Res> implements $WindowEdgeCopyWith<$Res> {
  factory $WindowEdge_FailedCopyWith(WindowEdge_Failed value, $Res Function(WindowEdge_Failed) _then) = _$WindowEdge_FailedCopyWithImpl;
@useResult
$Res call({
 UsirError error
});




}
/// @nodoc
class _$WindowEdge_FailedCopyWithImpl<$Res>
    implements $WindowEdge_FailedCopyWith<$Res> {
  _$WindowEdge_FailedCopyWithImpl(this._self, this._then);

  final WindowEdge_Failed _self;
  final $Res Function(WindowEdge_Failed) _then;

/// Create a copy of WindowEdge
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(WindowEdge_Failed(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as UsirError,
  ));
}


}

/// @nodoc


class WindowEdge_End extends WindowEdge {
  const WindowEdge_End({this.start}): super._();
  

/// Why the conversation begins here; `None` at the newer end.
 final  HistoryStart? start;

/// Create a copy of WindowEdge
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$WindowEdge_EndCopyWith<WindowEdge_End> get copyWith => _$WindowEdge_EndCopyWithImpl<WindowEdge_End>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowEdge_End&&(identical(other.start, start) || other.start == start));
}


@override
int get hashCode {
    return Object.hash(runtimeType,start);
}

@override
String toString() {
    return 'WindowEdge.end(start: $start)';
}


}

/// @nodoc
abstract mixin class $WindowEdge_EndCopyWith<$Res> implements $WindowEdgeCopyWith<$Res> {
  factory $WindowEdge_EndCopyWith(WindowEdge_End value, $Res Function(WindowEdge_End) _then) = _$WindowEdge_EndCopyWithImpl;
@useResult
$Res call({
 HistoryStart? start
});


$HistoryStartCopyWith<$Res>? get start;

}
/// @nodoc
class _$WindowEdge_EndCopyWithImpl<$Res>
    implements $WindowEdge_EndCopyWith<$Res> {
  _$WindowEdge_EndCopyWithImpl(this._self, this._then);

  final WindowEdge_End _self;
  final $Res Function(WindowEdge_End) _then;

/// Create a copy of WindowEdge
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? start = freezed,}) {
  return _then(WindowEdge_End(
start: freezed == start ? _self.start : start // ignore: cast_nullable_to_non_nullable
as HistoryStart?,
  ));
}

/// Create a copy of WindowEdge
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$HistoryStartCopyWith<$Res>? get start {
    if (_self.start == null) {
    return null;
  }

  return $HistoryStartCopyWith<$Res>(_self.start!, (value) {
    return _then(_self.copyWith(start: value));
  });
}
}

/// @nodoc
mixin _$WindowStart {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowStart);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'WindowStart()';
}


}

/// @nodoc
class $WindowStartCopyWith<$Res>  {
$WindowStartCopyWith(WindowStart _, $Res Function(WindowStart) __);
}


/// Adds pattern-matching-related methods to [WindowStart].
extension WindowStartPatterns on WindowStart {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( WindowStart_Latest value)?  latest,TResult Function( WindowStart_FirstUnread value)?  firstUnread,TResult Function( WindowStart_FirstMention value)?  firstMention,TResult Function( WindowStart_Message value)?  message,required TResult orElse(),}){
final _that = this;
switch (_that) {
case WindowStart_Latest() when latest != null:
return latest(_that);case WindowStart_FirstUnread() when firstUnread != null:
return firstUnread(_that);case WindowStart_FirstMention() when firstMention != null:
return firstMention(_that);case WindowStart_Message() when message != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( WindowStart_Latest value)  latest,required TResult Function( WindowStart_FirstUnread value)  firstUnread,required TResult Function( WindowStart_FirstMention value)  firstMention,required TResult Function( WindowStart_Message value)  message,}){
final _that = this;
switch (_that) {
case WindowStart_Latest():
return latest(_that);case WindowStart_FirstUnread():
return firstUnread(_that);case WindowStart_FirstMention():
return firstMention(_that);case WindowStart_Message():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( WindowStart_Latest value)?  latest,TResult? Function( WindowStart_FirstUnread value)?  firstUnread,TResult? Function( WindowStart_FirstMention value)?  firstMention,TResult? Function( WindowStart_Message value)?  message,}){
final _that = this;
switch (_that) {
case WindowStart_Latest() when latest != null:
return latest(_that);case WindowStart_FirstUnread() when firstUnread != null:
return firstUnread(_that);case WindowStart_FirstMention() when firstMention != null:
return firstMention(_that);case WindowStart_Message() when message != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  latest,TResult Function()?  firstUnread,TResult Function()?  firstMention,TResult Function( String messageId)?  message,required TResult orElse(),}) {final _that = this;
switch (_that) {
case WindowStart_Latest() when latest != null:
return latest();case WindowStart_FirstUnread() when firstUnread != null:
return firstUnread();case WindowStart_FirstMention() when firstMention != null:
return firstMention();case WindowStart_Message() when message != null:
return message(_that.messageId);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  latest,required TResult Function()  firstUnread,required TResult Function()  firstMention,required TResult Function( String messageId)  message,}) {final _that = this;
switch (_that) {
case WindowStart_Latest():
return latest();case WindowStart_FirstUnread():
return firstUnread();case WindowStart_FirstMention():
return firstMention();case WindowStart_Message():
return message(_that.messageId);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  latest,TResult? Function()?  firstUnread,TResult? Function()?  firstMention,TResult? Function( String messageId)?  message,}) {final _that = this;
switch (_that) {
case WindowStart_Latest() when latest != null:
return latest();case WindowStart_FirstUnread() when firstUnread != null:
return firstUnread();case WindowStart_FirstMention() when firstMention != null:
return firstMention();case WindowStart_Message() when message != null:
return message(_that.messageId);case _:
  return null;

}
}

}

/// @nodoc


class WindowStart_Latest extends WindowStart {
  const WindowStart_Latest(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowStart_Latest);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'WindowStart.latest()';
}


}




/// @nodoc


class WindowStart_FirstUnread extends WindowStart {
  const WindowStart_FirstUnread(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowStart_FirstUnread);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'WindowStart.firstUnread()';
}


}




/// @nodoc


class WindowStart_FirstMention extends WindowStart {
  const WindowStart_FirstMention(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowStart_FirstMention);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'WindowStart.firstMention()';
}


}




/// @nodoc


class WindowStart_Message extends WindowStart {
  const WindowStart_Message({required this.messageId}): super._();
  

/// The message.
 final  String messageId;

/// Create a copy of WindowStart
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$WindowStart_MessageCopyWith<WindowStart_Message> get copyWith => _$WindowStart_MessageCopyWithImpl<WindowStart_Message>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WindowStart_Message&&(identical(other.messageId, messageId) || other.messageId == messageId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,messageId);
}

@override
String toString() {
    return 'WindowStart.message(messageId: $messageId)';
}


}

/// @nodoc
abstract mixin class $WindowStart_MessageCopyWith<$Res> implements $WindowStartCopyWith<$Res> {
  factory $WindowStart_MessageCopyWith(WindowStart_Message value, $Res Function(WindowStart_Message) _then) = _$WindowStart_MessageCopyWithImpl;
@useResult
$Res call({
 String messageId
});




}
/// @nodoc
class _$WindowStart_MessageCopyWithImpl<$Res>
    implements $WindowStart_MessageCopyWith<$Res> {
  _$WindowStart_MessageCopyWithImpl(this._self, this._then);

  final WindowStart_Message _self;
  final $Res Function(WindowStart_Message) _then;

/// Create a copy of WindowStart
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? messageId = null,}) {
  return _then(WindowStart_Message(
messageId: null == messageId ? _self.messageId : messageId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
