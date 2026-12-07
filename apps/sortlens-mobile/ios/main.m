// The iOS app host: one scene-aware window, and the Rust entry point that owns it (SL-J10, M1).
//
// iOS 26 and later refuse to launch an app linked against the current SDK that has not adopted the
// scene lifecycle: UIKit traps in ___UIApplicationEvaluateRuntimeIssueForNoSceneLifecycleAdoption.
// So the bundle declares a scene manifest (cargo xtask ios writes it) and this file supplies the
// delegate class it names. Faking an older LC_BUILD_VERSION made the app start, but it lied about
// the SDK the binary was built with; the manifest is the honest form of the same allowance.
//
// winit 0.30 creates its window in -[UIWindow initWithFrame:] and never assigns a windowScene. A
// window with no scene is never displayed, so every window gets the active foreground scene as it
// is created. This is also what makes UIWindow.safeAreaInsets (and egui-winit's safe-area reading)
// report the notch and home indicator instead of zero. Remove the swizzle when the workspace moves
// to winit 0.31, whose Window::safe_area and scene support replace it.

#import <UIKit/UIKit.h>
#import <Network/Network.h>
#import <objc/runtime.h>
#include <stdatomic.h>
#include <stdint.h>
#import <Security/Security.h>
#include <string.h>

// The bearer token a pairing leaves is a credential, so it lives in the Keychain, not the settings
// file: the reference app keeps it in `expo-secure-store`, which is this same store. The service is
// the bundle's package id, so a rebuilt binary keeps the rows it wrote.
static NSString *const SortlensSecretService = @"app.sortlens.mobile";

static NSMutableDictionary *SortlensSecretQuery(NSString *account) {
    return [@{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService: SortlensSecretService,
        (__bridge id)kSecAttrAccount: account,
    } mutableCopy];
}

static NSString *SortlensSecretAccount(const char *key) {
    if (key == NULL) {
        return nil;
    }
    NSString *account = [NSString stringWithUTF8String:key];
    return account.length > 0 ? account : nil;
}

// The bytes written to `out`, or -1 when there is no row or it does not fit the caller's buffer.
intptr_t sortlens_mobile_secret_get(const char *key, char *out, size_t cap) {
    NSString *account = SortlensSecretAccount(key);
    if (account == nil || out == NULL || cap == 0) {
        return -1;
    }
    NSMutableDictionary *query = SortlensSecretQuery(account);
    query[(__bridge id)kSecReturnData] = @YES;
    query[(__bridge id)kSecMatchLimit] = (__bridge id)kSecMatchLimitOne;
    CFTypeRef item = NULL;
    OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &item);
    if (status != errSecSuccess || item == NULL) {
        return -1;
    }
    NSData *data = (__bridge_transfer NSData *)item;
    if (data.length == 0 || data.length >= cap) {
        return -1;
    }
    memcpy(out, data.bytes, data.length);
    out[data.length] = '\0';
    return (intptr_t)data.length;
}

bool sortlens_mobile_secret_set(const char *key, const char *value) {
    NSString *account = SortlensSecretAccount(key);
    if (account == nil || value == NULL) {
        return false;
    }
    NSString *text = [NSString stringWithUTF8String:value];
    if (text == nil) {
        return false;
    }
    NSData *data = [text dataUsingEncoding:NSUTF8StringEncoding];
    if (data == nil) {
        return false;
    }
    // One row per account: replace rather than add twice.
    SecItemDelete((__bridge CFDictionaryRef)SortlensSecretQuery(account));
    NSMutableDictionary *item = SortlensSecretQuery(account);
    item[(__bridge id)kSecValueData] = data;
    // Readable after the first unlock, so a background upload that starts while the phone is
    // locked still authenticates, and this device only, so an iCloud backup does not carry the
    // secret to another phone.
    item[(__bridge id)kSecAttrAccessible] = (__bridge id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
    return SecItemAdd((__bridge CFDictionaryRef)item, NULL) == errSecSuccess;
}

void sortlens_mobile_secret_delete(const char *key) {
    NSString *account = SortlensSecretAccount(key);
    if (account == nil) {
        return;
    }
    SecItemDelete((__bridge CFDictionaryRef)SortlensSecretQuery(account));
}

// The window the viewer paints into: the key window of a connected scene, the same window
// UIKit keeps the egui surface in.
static UIWindow *SortlensShareWindow(void) {
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:[UIWindowScene class]]) {
            continue;
        }
        for (UIWindow *window in ((UIWindowScene *)scene).windows) {
            if (window.isKeyWindow) {
                return window;
            }
        }
    }
    return nil;
}

// The controller a sheet is presented from: the window's root, already through every sheet the
// screen has up, so a second share never lands under the first.
static UIViewController *SortlensSharePresenter(UIWindow *window) {
    UIViewController *controller = window.rootViewController;
    while (controller.presentedViewController != nil) {
        controller = controller.presentedViewController;
    }
    return controller;
}

// Hand one or more library files to the system's share sheet, the phone's half of the viewer
// overflow's Share row. Returns 0 when UIKit was handed a sheet, 1 when there is no window to
// present over or no file to share, and 2 when the call did not arrive on the main thread.
intptr_t sortlens_mobile_share_files(const char *const *paths, size_t count) {
    if (paths == NULL || count == 0) {
        return 1;
    }
    if (![NSThread isMainThread]) {
        return 2;
    }
    NSMutableArray<NSURL *> *items = [NSMutableArray arrayWithCapacity:count];
    for (size_t index = 0; index < count; index += 1) {
        if (paths[index] == NULL) {
            continue;
        }
        NSString *path = [NSString stringWithUTF8String:paths[index]];
        if (path.length == 0) {
            continue;
        }
        [items addObject:[NSURL fileURLWithPath:path]];
    }
    if (items.count == 0) {
        return 1;
    }
    UIWindow *window = SortlensShareWindow();
    UIViewController *presenter = window == nil ? nil : SortlensSharePresenter(window);
    if (presenter == nil) {
        return 1;
    }
    UIActivityViewController *sheet =
        [[UIActivityViewController alloc] initWithActivityItems:items applicationActivities:nil];
    // The photograph already carries its own date and place; a contact card or a reading-list
    // entry would be a copy of the library the person did not ask this row for.
    sheet.excludedActivityTypes = @[ UIActivityTypeAssignToContact, UIActivityTypeAddToReadingList ];
    // An iPad draws the sheet as a popover and traps without an anchor, so the picture's lower edge
    // is the point it opens from: the same edge More was tapped on.
    sheet.popoverPresentationController.sourceView = presenter.view;
    sheet.popoverPresentationController.sourceRect =
        CGRectMake(CGRectGetMidX(presenter.view.bounds), CGRectGetMaxY(presenter.view.bounds) - 80.0, 1.0, 1.0);
    sheet.popoverPresentationController.permittedArrowDirections = 0;
    [presenter presentViewController:sheet animated:YES completion:nil];
    return 0;
}

// Present a single temporary file in the system share sheet and delete it once the sheet finishes
// or is dismissed (SL-J12 S7b). Returns 0 on success, 1 when no window/file, 2 off main thread.
intptr_t sortlens_mobile_share_temp_file(const char *path) {
    if (path == NULL) {
        return 1;
    }
    if (![NSThread isMainThread]) {
        return 2;
    }
    NSString *ownedPath = [NSString stringWithUTF8String:path];
    if (ownedPath.length == 0) {
        return 1;
    }
    UIWindow *window = SortlensShareWindow();
    UIViewController *presenter = window == nil ? nil : SortlensSharePresenter(window);
    if (presenter == nil) {
        [[NSFileManager defaultManager] removeItemAtPath:ownedPath error:nil];
        return 1;
    }
    NSURL *url = [NSURL fileURLWithPath:ownedPath];
    UIActivityViewController *sheet =
        [[UIActivityViewController alloc] initWithActivityItems:@[ url ] applicationActivities:nil];
    sheet.excludedActivityTypes = @[ UIActivityTypeAssignToContact, UIActivityTypeAddToReadingList ];
    sheet.completionWithItemsHandler =
        ^(UIActivityType _Nullable activityType, BOOL completed, NSArray * _Nullable returnedItems, NSError * _Nullable activityError) {
            (void)activityType;
            (void)completed;
            (void)returnedItems;
            (void)activityError;
            [[NSFileManager defaultManager] removeItemAtPath:ownedPath error:nil];
        };
    sheet.popoverPresentationController.sourceView = presenter.view;
    sheet.popoverPresentationController.sourceRect =
        CGRectMake(CGRectGetMidX(presenter.view.bounds), CGRectGetMaxY(presenter.view.bounds) - 80.0, 1.0, 1.0);
    sheet.popoverPresentationController.permittedArrowDirections = 0;
    [presenter presentViewController:sheet animated:YES completion:nil];
    return 0;
}

void sortlens_ios_main(void);
void sortlens_photos_install(void);
void sortlens_mobile_register_activation(uint64_t (*generation)(void));
void sortlens_mobile_register_appearance(int (*style)(void));
void sortlens_mobile_appearance_changed(void);
void sortlens_mobile_system_back(void);
void sortlens_mobile_scene_foreground(uint64_t generation);
void sortlens_mobile_scene_background(uint64_t generation);
void sortlens_mobile_keyboard_inset(double points);
// The pairing link (SL-J11.8). It answers 1 for a link this app reads and 0 for one it refused;
// iOS routes by the registered scheme, so a refusal here is only a link of ours that is not a
// pairing, and the next frame says so. Nothing here depends on the answer.
int32_t sortlens_mobile_open_url(const char *url);

// The phone's link (SL-J11.6): a Wi-Fi-only send needs the device's own answer about the network
// it is on, which only Network.framework has — an address cannot tell Wi-Fi from a mobile hotspot.
// Rust reads one integer: 0 no answer, 1 Wi-Fi, 2 cellular, 3 another satisfied link.
static _Atomic int sortlens_network_kind;

static void SortlensStartNetworkMonitor(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        nw_path_monitor_t monitor = nw_path_monitor_create();
        nw_path_monitor_set_queue(monitor, dispatch_queue_create("app.sortlens.network", DISPATCH_QUEUE_SERIAL));
        nw_path_monitor_set_update_handler(monitor, ^(nw_path_t path) {
            int kind = 0;
            if (nw_path_get_status(path) == nw_path_status_satisfied) {
                if (nw_path_uses_interface_type(path, nw_interface_type_wifi)) {
                    kind = 1;
                } else if (nw_path_uses_interface_type(path, nw_interface_type_cellular)) {
                    kind = 2;
                } else {
                    kind = 3;
                }
            }
            atomic_store(&sortlens_network_kind, kind);
        });
        // The monitor is never cancelled: it answers for the whole life of the process, and the
        // first update lands on its own queue after this returns.
        nw_path_monitor_start(monitor);
    });
}

int sortlens_mobile_network_kind(void) {
    return atomic_load(&sortlens_network_kind);
}

// The scene delegate counts each foreground activation here. Rust cannot learn that the Files app
// changed the app's Documents folder, and a backgrounded app may not run a frame while it is away,
// so the count is the one signal a resume leaves behind. It starts at zero: a launch's first
// activation is generation one, which is therefore a resume the app can read like any other.
static _Atomic uint64_t sortlens_activation_generation;

static uint64_t SortlensActivationGeneration(void) {
    return atomic_load(&sortlens_activation_generation);
}

// The connected foreground scene, if there is one. The window is attached to it and the phone's
// appearance is read from it, so one lookup answers both questions.
static UIWindowScene *SortlensForegroundScene(void) {
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:[UIWindowScene class]]) {
            continue;
        }
        UISceneActivationState state = scene.activationState;
        if (state == UISceneActivationStateForegroundActive ||
            state == UISceneActivationStateForegroundInactive) {
            return (UIWindowScene *)scene;
        }
    }
    return nil;
}

// Attach the first foreground window scene, if one is connected. Returns whether the window has a
// scene afterwards.
static BOOL SortlensAttachForegroundScene(UIWindow *window) {
    if (window.windowScene != nil) {
        return YES;
    }
    UIWindowScene *scene = SortlensForegroundScene();
    if (scene == nil) {
        return NO;
    }
    window.windowScene = scene;
    return YES;
}

// The phone's own light/dark setting, as the integers UIUserInterfaceStyle defines: 1 is light, 2
// is dark, and anything else is no answer rather than a guess. The scene's traits are the live
// ones; before a scene is connected the current trait collection is the only answer there is.
static int SortlensSystemStyle(void) {
    UITraitCollection *traits = nil;
    UIWindowScene *scene = SortlensForegroundScene();
    if (scene != nil) {
        traits = scene.traitCollection;
    }
    if (traits == nil) {
        traits = UITraitCollection.currentTraitCollection;
    }
    switch (traits.userInterfaceStyle) {
        case UIUserInterfaceStyleLight:
            return 1;
        case UIUserInterfaceStyleDark:
            return 2;
        default:
            return 0;
    }
}

// The token is kept only to know the handler was registered; its protocol arrived in iOS 17, so
// naming that type here would make this line unavailable on the deployment target.
static id sortlens_style_registration;

// A light/dark change is not an input event, so nothing would ask the app for a frame: the handler
// wakes Rust, whose next frame reads the style and swaps the preset. Registered once per process
// on the window the app draws into. The trait-change API arrived in iOS 17; an older system still
// reads the style at launch and on the first frame after a resume, rather than polling for it.
static void SortlensWatchAppearance(UIWindow *window) {
    if (window == nil || sortlens_style_registration != nil) {
        return;
    }
    if (@available(iOS 17.0, *)) {
        sortlens_style_registration =
            [window registerForTraitChanges:@[ UITraitUserInterfaceStyle.class ]
                                  withHandler:^(id<UITraitEnvironment> environment, UITraitCollection *previousTraitCollection) {
                                      (void)environment;
                                      (void)previousTraitCollection;
                                      sortlens_mobile_appearance_changed();
                                  }];
    }
}

// The system's back gesture is a left-edge pan. This app draws an egui surface, so there is no
// UINavigationController for UIKit to pop; the recognizer only tells Rust, whose viewer closes its
// top layer first and then itself. The target is retained for the process because a recognizer
// does not retain its target.
@interface SortlensBackGesture : NSObject
@end

@implementation SortlensBackGesture
- (void)edgePan:(UIScreenEdgePanGestureRecognizer *)recognizer {
    if (recognizer.state != UIGestureRecognizerStateEnded) {
        return;
    }
    // Only a pan that ended to the right is a back. A cancelled drag can still report a negative
    // translation, and that must not close anything.
    if ([recognizer translationInView:recognizer.view].x <= 0) {
        return;
    }
    sortlens_mobile_system_back();
}
@end

static SortlensBackGesture *sortlens_back_gesture;

static void SortlensInstallBackGesture(UIWindow *window) {
    if (window == nil) {
        return;
    }
    for (UIGestureRecognizer *gesture in window.gestureRecognizers) {
        if ([gesture isKindOfClass:[UIScreenEdgePanGestureRecognizer class]]) {
            return;
        }
    }
    if (sortlens_back_gesture == nil) {
        sortlens_back_gesture = [[SortlensBackGesture alloc] init];
    }
    UIScreenEdgePanGestureRecognizer *edge =
        [[UIScreenEdgePanGestureRecognizer alloc] initWithTarget:sortlens_back_gesture
                                                          action:@selector(edgePan:)];
    edge.edges = UIRectEdgeLeft;
    // The edge belongs to the system, not the picture: a left-edge drag is a back and must not also
    // become a page. Beginning without delay keeps a quick flick from being read as a tap.
    edge.cancelsTouchesInView = YES;
    edge.delaysTouchesBegan = NO;
    [window addGestureRecognizer:edge];
}

// The keyboard is an overlay, not a window resize: UIKit says where its end frame will be and Rust
// lays the shell out above it. Registered once on the window the app draws into; the frame is
// converted into that window's coordinates so a rotated window measures the part it loses. A
// floating keyboard that stops above the window's bottom edge is not a resize, and a hardware
// keyboard posts no frame, so both leave the layout as it was.
static id sortlens_keyboard_observer;

static void SortlensWatchKeyboard(UIWindow *window) {
    if (window == nil || sortlens_keyboard_observer != nil) {
        return;
    }
    __weak UIWindow *weakWindow = window;
    sortlens_keyboard_observer = [NSNotificationCenter.defaultCenter
        addObserverForName:UIKeyboardWillChangeFrameNotification
                    object:nil
                     queue:nil
                usingBlock:^(NSNotification *note) {
                    UIWindow *strongWindow = weakWindow;
                    NSValue *value = note.userInfo[UIKeyboardFrameEndUserInfoKey];
                    if (strongWindow == nil || value == nil) {
                        return;
                    }
                    CGRect frame = [strongWindow convertRect:value.CGRectValue fromWindow:nil];
                    CGRect bounds = strongWindow.bounds;
                    CGRect overlap = CGRectIntersection(bounds, frame);
                    CGFloat height = 0.0;
                    if (!CGRectIsNull(overlap) &&
                        CGRectGetMaxY(frame) >= CGRectGetMaxY(bounds) - 0.5) {
                        height = CGRectGetHeight(overlap);
                    }
                    sortlens_mobile_keyboard_inset((double)height);
                }];
}

static IMP sortlens_window_init_with_frame;

static id SortlensWindowInitWithFrame(UIWindow *self, SEL _cmd, CGRect frame) {
    id window = ((id (*)(id, SEL, CGRect))sortlens_window_init_with_frame)(self, _cmd, frame);
    SortlensAttachForegroundScene(window);
    SortlensWatchAppearance((UIWindow *)window);
    SortlensInstallBackGesture((UIWindow *)window);
    SortlensWatchKeyboard((UIWindow *)window);
    return window;
}

// The delegate the bundle's UIApplicationSceneManifest names. It has no work of its own: the
// window bridge above runs before UIKit asks for it, and making the connected window key again on
// activation keeps launch and resume the same path.
@interface SortlensSceneDelegate : NSObject <UIWindowSceneDelegate>
@end

@implementation SortlensSceneDelegate
// A pairing link (SL-J11.8) is handed to Rust as the string the system opened, cold start or not:
// the link names the desktop, its certificate and the one-time code, and Rust is where the grammar
// and the "is this link for this app" rule live. Nothing is opened here, so a link that names
// another scheme never becomes a pairing.
- (void)scene:(UIScene *)scene willConnectToSession:(UISceneSession *)session
        options:(UISceneConnectionOptions *)connectionOptions {
    (void)scene;
    (void)session;
    for (UIOpenURLContext *context in connectionOptions.URLContexts) {
        (void)sortlens_mobile_open_url(context.URL.absoluteString.UTF8String);
    }
}

- (void)scene:(UIScene *)scene openURLContexts:(NSSet<UIOpenURLContext *> *)URLContexts {
    (void)scene;
    for (UIOpenURLContext *context in URLContexts) {
        (void)sortlens_mobile_open_url(context.URL.absoluteString.UTF8String);
    }
}

- (void)sceneDidBecomeActive:(UIScene *)scene {
    if (![scene isKindOfClass:[UIWindowScene class]]) {
        return;
    }
    // Count before the window is made key, so the frame that follows the activation already reads
    // the new generation, and report the same number so the launch report orders a resume with the
    // frame it caused.
    atomic_fetch_add(&sortlens_activation_generation, 1);
    uint64_t generation = SortlensActivationGeneration();
    sortlens_mobile_scene_foreground(generation);
    UIWindow *window = ((UIWindowScene *)scene).keyWindow;
    [window makeKeyAndVisible];
    // A window created before this scene was connected has no registration yet; this is the
    // moment it has a style to watch, and a back gesture to carry.
    SortlensWatchAppearance(window);
    SortlensInstallBackGesture(window);
    SortlensWatchKeyboard(window);
}

// The other half of a resume. The app may not run a frame while it is away, so the departure is
// recorded before it can be suspended; the next foreground line carries the next generation.
- (void)sceneDidEnterBackground:(UIScene *)scene {
    sortlens_mobile_scene_background(SortlensActivationGeneration());
}
@end

int main(int argc, char *argv[]) {
    // The app's arguments belong to UIApplicationMain, which the Rust entry point calls.
    (void)argc;
    (void)argv;
    // Naming the class here keeps the linker from dropping a class only the plist refers to.
    (void)[SortlensSceneDelegate class];
    Method init = class_getInstanceMethod(UIWindow.class, @selector(initWithFrame:));
    sortlens_window_init_with_frame = method_setImplementation(init, (IMP)SortlensWindowInitWithFrame);
    // The PhotoKit functions are handed to Rust rather than linked into it, so the Rust library
    // has no platform symbols of its own to resolve. This runs before the app reads any status.
    sortlens_photos_install();
    // The activation counter, like the PhotoKit functions, is handed to Rust rather than linked into
    // it. This runs before the first scene becomes active, so no activation is missed.
    sortlens_mobile_register_activation(SortlensActivationGeneration);
    // The appearance reader, for the same reason: the first frame asks for the phone's style, and
    // a registration after it would leave that frame with no answer.
    sortlens_mobile_register_appearance(SortlensSystemStyle);
    // The link observer starts before the event loop, so the first frame that could offer a send
    // already knows whether the phone is on Wi-Fi (SL-J11.6).
    SortlensStartNetworkMonitor();
    sortlens_ios_main();
    return 0;
}
