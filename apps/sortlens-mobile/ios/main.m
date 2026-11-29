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
#import <objc/runtime.h>
#include <stdatomic.h>
#include <stdint.h>

void sortlens_ios_main(void);
void sortlens_photos_install(void);
void sortlens_mobile_register_activation(uint64_t (*generation)(void));
void sortlens_mobile_scene_foreground(uint64_t generation);
void sortlens_mobile_scene_background(uint64_t generation);

// The scene delegate counts each foreground activation here. Rust cannot learn that the Files app
// changed the app's Documents folder, and a backgrounded app may not run a frame while it is away,
// so the count is the one signal a resume leaves behind. It starts at zero: a launch's first
// activation is generation one, which is therefore a resume the app can read like any other.
static _Atomic uint64_t sortlens_activation_generation;

static uint64_t SortlensActivationGeneration(void) {
    return atomic_load(&sortlens_activation_generation);
}

// Attach the first foreground window scene, if one is connected. Returns whether the window has a
// scene afterwards.
static BOOL SortlensAttachForegroundScene(UIWindow *window) {
    if (window.windowScene != nil) {
        return YES;
    }
    for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
        if (![scene isKindOfClass:[UIWindowScene class]]) {
            continue;
        }
        UISceneActivationState state = scene.activationState;
        if (state == UISceneActivationStateForegroundActive ||
            state == UISceneActivationStateForegroundInactive) {
            window.windowScene = (UIWindowScene *)scene;
            return YES;
        }
    }
    return NO;
}

static IMP sortlens_window_init_with_frame;

static id SortlensWindowInitWithFrame(UIWindow *self, SEL _cmd, CGRect frame) {
    id window = ((id (*)(id, SEL, CGRect))sortlens_window_init_with_frame)(self, _cmd, frame);
    SortlensAttachForegroundScene(window);
    return window;
}

// The delegate the bundle's UIApplicationSceneManifest names. It has no work of its own: the
// window bridge above runs before UIKit asks for it, and making the connected window key again on
// activation keeps launch and resume the same path.
@interface SortlensSceneDelegate : NSObject <UIWindowSceneDelegate>
@end

@implementation SortlensSceneDelegate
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
    [((UIWindowScene *)scene).keyWindow makeKeyAndVisible];
}

// The other half of a resume. The app may not run a frame while it is away, so the departure is
// recorded before it can be suspended; the next foreground line carries the next generation.
- (void)sceneDidEnterBackground:(UIScene *)scene {
    sortlens_mobile_scene_background(SortlensActivationGeneration());
}
@end

int main(int argc, char *argv[]) {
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
    sortlens_ios_main();
    return 0;
}
