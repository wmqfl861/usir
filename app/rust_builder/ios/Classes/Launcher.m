#import "Launcher.h"
#import <UserNotifications/UserNotifications.h>
#import <objc/message.h>
#import <objc/runtime.h>

static BOOL Interesting(const char *name) {
  NSString *text = @(name);
  return [text containsString:@"ServiceExtension"] ||
      ([text containsString:@"Extension"] && ([text hasPrefix:@"_UN"] || [text hasPrefix:@"UN"]));
}

static void LogMethods(Class cls, const char *mark) {
  unsigned int count = 0;
  Method *methods = class_copyMethodList(cls, &count);
  for (unsigned int i = 0; i < count; i++)
    NSLog(@"PROBE   %s%s %s", mark, sel_getName(method_getName(methods[i])), method_getTypeEncoding(methods[i]));
  free(methods);
}

static void LogProtocol(Protocol *protocol) {
  NSLog(@"PROBE protocol %s", protocol_getName(protocol));
  for (int required = 0; required < 2; required++) {
    unsigned int count = 0;
    struct objc_method_description *methods =
        protocol_copyMethodDescriptionList(protocol, required == 1, YES, &count);
    for (unsigned int i = 0; i < count; i++)
      NSLog(@"PROBE   %s %s", sel_getName(methods[i].name), methods[i].types);
    free(methods);
  }
}

void ProbeListClasses(void) {
  unsigned int count = 0;
  Class *classes = objc_copyClassList(&count);
  for (unsigned int i = 0; i < count; i++) {
    if (!Interesting(class_getName(classes[i]))) continue;
    Class parent = class_getSuperclass(classes[i]);
    NSLog(@"PROBE class %s : %s", class_getName(classes[i]), parent ? class_getName(parent) : "-");
    LogMethods(classes[i], "-");
    LogMethods(object_getClass(classes[i]), "+");
  }
  free(classes);
  Protocol *__unsafe_unretained *protocols = objc_copyProtocolList(&count);
  for (unsigned int i = 0; i < count; i++)
    if (Interesting(protocol_getName(protocols[i]))) LogProtocol(protocols[i]);
  free(protocols);
}

static id Get(id object, NSString *name) {
  SEL selector = NSSelectorFromString(name);
  if (![object respondsToSelector:selector]) {
    NSLog(@"PROBE %@ has no %@", [object class], name);
    return nil;
  }
  return ((id (*)(id, SEL))objc_msgSend)(object, selector);
}

static void Ask(id context, NSDictionary *userInfo) {
  NSXPCConnection *connection = Get(context, @"_auxiliaryConnection");
  NSLog(@"PROBE connection %@", connection);
  Protocol *protocol = connection.remoteObjectInterface.protocol;
  if (protocol) LogProtocol(protocol);
  id remote = [connection remoteObjectProxyWithErrorHandler:^(NSError *error) {
    NSLog(@"PROBE the extension did not answer: %@", error);
  }];
  NSLog(@"PROBE remote %@", remote);
  UNMutableNotificationContent *content = [UNMutableNotificationContent new];
  content.title = @"original";
  content.body = @"text";
  content.userInfo = userInfo;
  UNNotificationRequest *request = [UNNotificationRequest requestWithIdentifier:NSUUID.UUID.UUIDString
                                                                        content:content
                                                                        trigger:nil];
  void (^answered)(UNNotificationContent *) = ^(UNNotificationContent *content) {
    NSLog(@"PROBE the extension answered: %@", content.title);
  };
  BOOL asked = NO;
  unsigned int count = 0;
  struct objc_method_description *methods = protocol_copyMethodDescriptionList(protocol, YES, YES, &count);
  for (unsigned int i = 0; i < count; i++) {
    NSString *name = NSStringFromSelector(methods[i].name);
    if (![name hasPrefix:@"didReceive"] || [name componentsSeparatedByString:@":"].count != 3) continue;
    NSLog(@"PROBE asking with %@", name);
    ((void (*)(id, SEL, id, id))objc_msgSend)(remote, methods[i].name, request, answered);
    asked = YES;
  }
  free(methods);
  if (!asked) NSLog(@"PROBE found no method to ask with");
}

void ProbeStartExtension(NSString *identifier, NSDictionary *userInfo) {
  Class type = NSClassFromString(@"NSExtension");
  NSError *error = nil;
  id extension = ((id (*)(id, SEL, id, NSError **))objc_msgSend)(
      type, NSSelectorFromString(@"extensionWithIdentifier:error:"), identifier, &error);
  NSLog(@"PROBE extension %@, error %@", extension, error);
  if (!extension) return;
  static NSMutableArray *kept;
  if (!kept) kept = [NSMutableArray new];
  [kept addObject:extension];
  void (^interrupted)(NSUUID *) = ^(NSUUID *request) { NSLog(@"PROBE interrupted %@", request); };
  void (^cancelled)(NSUUID *, NSError *) = ^(NSUUID *request, NSError *error) {
    NSLog(@"PROBE cancelled %@ %@", request, error);
  };
  if ([extension respondsToSelector:NSSelectorFromString(@"setRequestInterruptionBlock:")])
    ((void (*)(id, SEL, id))objc_msgSend)(extension, NSSelectorFromString(@"setRequestInterruptionBlock:"), interrupted);
  if ([extension respondsToSelector:NSSelectorFromString(@"setRequestCancellationBlock:")])
    ((void (*)(id, SEL, id))objc_msgSend)(extension, NSSelectorFromString(@"setRequestCancellationBlock:"), cancelled);
  void (^began)(NSUUID *, NSError *) = ^(NSUUID *request, NSError *error) {
    SEL pid = NSSelectorFromString(@"pidForRequestIdentifier:");
    int process = request && [extension respondsToSelector:pid]
        ? ((int (*)(id, SEL, id))objc_msgSend)(extension, pid, request) : -1;
    NSLog(@"PROBE began %@, error %@, process %d", request, error, process);
    if (!request) return;
    id context = ((id (*)(id, SEL, id))objc_msgSend)(
        extension, NSSelectorFromString(@"_extensionContextForUUID:"), request);
    NSLog(@"PROBE context %@", context);
    if (!context) return;
    @try {
      Ask(context, userInfo);
    } @catch (NSException *exception) {
      NSLog(@"PROBE exception %@", exception);
    }
  };
  @try {
    ((void (*)(id, SEL, id, id))objc_msgSend)(
        extension, NSSelectorFromString(@"beginExtensionRequestWithInputItems:completion:"), @[], began);
  } @catch (NSException *exception) {
    NSLog(@"PROBE exception %@", exception);
  }
}
