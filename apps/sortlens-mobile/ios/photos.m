// The PhotoKit bridge (SL-J10, M3): the only place an iOS app may ask for and read the Photos
// library. The shared engine reads files, so this bridge asks for access on the person's tap and
// exports one bounded page at a time as JPEG derivatives with their capture date and place
// written back into the file. Images and videos share one order: a video is delivered as its
// poster frame, the still the grid can show. The caller pages by a cursor — the capture time and
// local identifier of the last asset it read — so a library edited between two pages moves no
// asset across the seam, and the bridge reports whether an asset follows so the next page is an
// offer rather than a guess. A page can be cancelled: it stops issuing requests, skips writes that have
// not started, keeps what it already wrote, and ends in its own state so Rust never advances the
// cursor past photos the person asked it to stop reading. Originals are never copied,
// moved or deleted, and an iCloud-only asset is counted as unreadable rather than downloaded
// behind the person's back. A derivative counts as written only once its JPEG finalised, and an
// answer that is the last one for its asset — an iCloud-only stand-in, a cancellation, a failure
// — resolves the asset without writing the stand-in, so a page the library cannot fully deliver
// still finishes instead of waiting for an image that will never come.

#import <CoreLocation/CoreLocation.h>
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <Photos/Photos.h>
#import <UIKit/UIKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

#include <limits.h>
#include <stdatomic.h>
#include <string.h>

// The access answer, as PHAuthorizationStatus: 0 not determined, 1 restricted, 2 denied,
// 3 authorized, 4 limited. Rust maps these and fails closed on anything else.
int sortlens_photos_authorization_status(void) {
    if (@available(iOS 14, *)) {
        return (int)[PHPhotoLibrary authorizationStatusForAccessLevel:PHAccessLevelReadWrite];
    }
    return (int)[PHPhotoLibrary authorizationStatus];
}

// Ask once, on a tap. The system owns the answer; the next frame reads it from the status call
// above, so a person who takes a while in Settings is never shown a stale result.
void sortlens_photos_request_authorization(void) {
    if (@available(iOS 14, *)) {
        [PHPhotoLibrary requestAuthorizationForAccessLevel:PHAccessLevelReadWrite
                                                   handler:^(__unused PHAuthorizationStatus status){}];
    } else {
        [PHPhotoLibrary requestAuthorization:^(__unused PHAuthorizationStatus status){}];
    }
}

// Export state: 0 idle, 1 running, 2 finished, 3 cancelled. The page's own count and progress are
// for the notice; the library's whole count is for the sentences, and the page's cursor is what
// tells Rust where the next page starts and whether one follows.
static _Atomic int g_export_state = 0;
static _Atomic int g_export_total = 0;
static _Atomic int g_export_done = 0;
static _Atomic int g_export_written = 0;
static _Atomic int g_export_issued = 0;
static _Atomic int g_export_sealed = 0;
static _Atomic int g_export_cancel = 0;
static _Atomic int g_library_total = 0;

// The names of every photo the library held when the newest page was fetched, NUL-separated as
// UTF-8, in the naming a derivative is written under. The phone compares the cache it holds with
// this list to remove the previews of photos the person deleted in Photos; a build that has read
// no newest page this process has no list, and Rust then removes nothing. Written and read on the
// main thread only: the page's fetch runs there, and so does the frame that asks for the list.
static NSMutableData *g_library_names = nil;

// The snapshot the next launch starts from: the same NUL-separated list, written beside the photo
// cache when a newest page finished having read every photo that appeared since the previous one.
// A photo selected in Photos while Sortlens was closed (or an import with an old capture date)
// sorts below the seam the saved page names, so paging from that seam would never read it; the
// next newest page compares the library with this list and reads the difference. A list that does
// not parse is no list at all — reading every old photo as "new" would be worse than waiting for
// paging to reach it.
static NSData *g_page_names = nil;
static NSString *g_page_directory = nil;
static _Atomic int g_finish_claimed = 0;
// The names this process knows appeared below the seam but has not read yet, and the ones left
// over after this page's delta window. A cancelled newest page keeps the first list, so the next
// newest page re-reads what the cancelled one did not.
static NSMutableArray<NSString *> *g_delta_pending = nil;
static NSMutableArray<NSString *> *g_delta_after_run = nil;

// How many times PhotoKit has told this process the library changed. The count only grows, so
// Rust compares it with the last number it answered: a change that lands while a page is being
// read, or while the phone is in the background, is still there to be read afterwards instead of
// being consumed by a frame that could not act on it.
static _Atomic int g_library_changes = 0;
static id g_library_observer = nil;

// The page's live PhotoKit requests, so a cancel stops the reads themselves rather than waiting
// for all 120 decodes to answer and only skipping the writes. A page is bounded by the caller's
// limit; the slot guard keeps a larger future limit from writing past the array (such requests
// still resolve, they just cannot be cancelled).
#define SORTLENS_REQUEST_SLOTS 256
static _Atomic int g_request_ids[SORTLENS_REQUEST_SLOTS];

// The finished page's cursor: the library-order key of the last asset the page attempted, and
// whether an asset follows it. Rust reads these once the state is "finished" and saves them, so
// the next page starts after the same photo even when the library was edited in between.
// `g_cursor_ready` gates the read: the fields are written before it is set, and the state only
// becomes "finished" afterwards, so a frame never saves half a key.
static _Atomic int g_cursor_ready = 0;
static _Atomic int g_cursor_more = 0;
static _Atomic double g_cursor_time = 0.0;
static char g_cursor_identifier[256];

// PhotoKit's change notification. The callback does one atomic add and nothing else: fetching a
// count or writing a derivative inside PhotoKit's own notification would re-enter the library
// while it is still delivering the change. What changed is the host's question to ask on its next
// frame, one bounded page at a time.
@interface SortlensLibraryObserver : NSObject <PHPhotoLibraryChangeObserver>
@end

@implementation SortlensLibraryObserver
- (void)photoLibraryDidChange:(__unused PHChange *)change {
    atomic_fetch_add(&g_library_changes, 1);
}
@end

// Start watching the library once, at launch. A change can land during a session that never reads
// a page — the app opens on its snapshot and the person adds a photo in Photos — and that is
// exactly who needs the `More` menu's reload. Registering before access is granted only asks
// PhotoKit to watch a library; the count is read when Rust asks, and the host withdraws the offer
// when access is not readable.
static void SortlensObserveLibrary(void) {
    if (g_library_observer != nil) {
        return;
    }
    g_library_observer = [[SortlensLibraryObserver alloc] init];
    [[PHPhotoLibrary sharedPhotoLibrary] registerChangeObserver:g_library_observer];
}

// A photo's capture time in seconds since 1970. An asset with no date sorts last, where an unknown
// date belongs rather than at the top of the library.
static double SortlensCaptureTime(PHAsset *asset) {
    NSDate *created = asset.creationDate;
    return created != nil ? created.timeIntervalSince1970 : 0.0;
}

// The library's total order: newest first, and two photos captured in the same second by
// descending local identifier, so every photo has exactly one place and a page's last asset names
// a seam no other asset shares. PhotoKit's own fetch order breaks such a tie arbitrarily, which is
// why the order is made explicit here rather than trusted from the fetch.
static NSComparisonResult SortlensOrder(PHAsset *left, PHAsset *right) {
    double a = SortlensCaptureTime(left);
    double b = SortlensCaptureTime(right);
    if (a > b) {
        return NSOrderedAscending;
    }
    if (a < b) {
        return NSOrderedDescending;
    }
    return [right.localIdentifier compare:left.localIdentifier];
}

// Whether `asset` comes after the cursor in that order: the first photo the next page reads.
static BOOL SortlensFollows(PHAsset *asset, double time, NSString *identifier) {
    double at = SortlensCaptureTime(asset);
    if (at < time) {
        return YES;
    }
    if (at > time) {
        return NO;
    }
    return [asset.localIdentifier compare:identifier] == NSOrderedAscending;
}

// Where the library's names are kept between launches. The photo cache is the directory a page
// writes into; its parent is the app's cache root, which no scan and no eviction pass walks.
static NSString *SortlensNamesPath(NSString *directory) {
    return [[directory stringByDeletingLastPathComponent] stringByAppendingPathComponent:@"sortlens-library-names"];
}

// Parse the NUL-separated list the newest page records. An empty list is a library that held no
// photos, which is a real answer; a list without its final terminator or with bytes that are not
// UTF-8 is not, and `nil` makes the caller page without a delta instead of guessing.
static NSSet<NSString *> *SortlensNameSet(NSData *names) {
    if (names == nil) {
        return nil;
    }
    NSUInteger length = names.length;
    if (length == 0) {
        return [NSSet set];
    }
    const unsigned char *bytes = names.bytes;
    if (bytes[length - 1] != 0) {
        return nil;
    }
    NSMutableSet<NSString *> *set = [NSMutableSet set];
    NSUInteger start = 0;
    for (NSUInteger index = 0; index < length; index++) {
        if (bytes[index] != 0) {
            continue;
        }
        if (index > start) {
            NSString *name = [[NSString alloc] initWithBytes:bytes + start
                                                      length:index - start
                                                    encoding:NSUTF8StringEncoding];
            if (name == nil) {
                return nil;
            }
            [set addObject:name];
        }
        start = index + 1;
    }
    return set;
}

int sortlens_photos_export_state(void) {
    return atomic_load(&g_export_state);
}

// How many derivatives this page actually wrote. `done` counts every request that answered,
// including ones cancellation cut short, so a cancelled run reports its saved photos here rather
// than claiming it read the whole page.
int sortlens_photos_export_written(void) {
    return atomic_load(&g_export_written);
}

void sortlens_photos_export_progress(int *done, int *total) {
    if (done != NULL) {
        *done = atomic_load(&g_export_done);
    }
    if (total != NULL) {
        *total = atomic_load(&g_export_total);
    }
}

// Finish the page once no more requests can be issued and every issued one has resolved. A
// cancelled page ends in state 3 instead of 2, and its cursor is withdrawn: a page that stopped
// part-way must never be saved as the place the next page starts, or a retry would skip the
// photos it did not read. The compare-exchange makes one thread the finisher; the others see the
// state already changed and do nothing.
static void SortlensFinishIfDone(void) {
    if (!atomic_load(&g_export_sealed)) {
        return;
    }
    if (atomic_load(&g_export_done) < atomic_load(&g_export_issued)) {
        return;
    }
    int running = 1;
    if (atomic_load(&g_export_state) != running) {
        return;
    }
    // One thread finishes the page: the others would race the snapshot a clean finish writes.
    if (atomic_exchange(&g_finish_claimed, 1) != 0) {
        return;
    }
    int want = atomic_load(&g_export_cancel) ? 3 : 2;
    if (g_page_names != nil) {
        if (want == 2) {
            // The delta this page did not fit waits for the next newest page; one that was fully
            // read leaves nothing owed. Only then is this list the saved snapshot: a page that
            // still owes photos leaves the older list in place, so the next newest page (this
            // process or the next launch) reads the difference rather than losing it.
            g_delta_pending = g_delta_after_run;
            if (g_delta_pending == nil && g_page_directory != nil) {
                [g_page_names writeToFile:SortlensNamesPath(g_page_directory) atomically:YES];
            }
        }
    }
    // Only the thread that moves the state out of "running" touches the cursor: a cancel that
    // arrived after another thread already finished the page must not erase the finished page's
    // key, or a page that completed would be collected as one with nothing to resume from.
    if (want == 3) {
        atomic_store(&g_cursor_ready, 0);
    }
    atomic_compare_exchange_strong(&g_export_state, &running, want);
}

// How many image and video assets the library held when the last page was fetched, or 0 before
// any page. Reading it is what lets the phone offer the next page without guessing the library's
// size; a video counts because its poster frame is a derivative this page writes.
int sortlens_photos_library_total(void) {
    return atomic_load(&g_library_total);
}

// A local identifier is opaque and may contain slashes; a file name may not. The capture time
// comes first so the grid's captions read like a photograph, and the identifier's tail keeps the
// name stable across imports (the same asset overwrites its own derivative, never duplicates it).
static NSString *SortlensFileName(NSString *identifier, NSDate *created) {
    NSCharacterSet *allowed = [NSCharacterSet alphanumericCharacterSet];
    NSMutableString *tail = [NSMutableString stringWithCapacity:8];
    for (NSUInteger index = 0; index < identifier.length && tail.length < 8; index++) {
        unichar character = [identifier characterAtIndex:index];
        if ([allowed characterIsMember:character]) {
            [tail appendFormat:@"%C", character];
        }
    }
    NSString *stamp = @"Undated";
    if (created != nil) {
        NSDateFormatter *formatter = [[NSDateFormatter alloc] init];
        formatter.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
        formatter.dateFormat = @"yyyy-MM-dd HH-mm-ss";
        stamp = [formatter stringFromDate:created];
    }
    return tail.length > 0 ? [NSString stringWithFormat:@"%@ %@", stamp, tail] : stamp;
}

// The properties the engine's date ordering and Places view read back out of the JPEG: capture
// time and, when the asset has one, its coordinate. Without them an imported photo would sort by
// file time and lose its place on the map.
static NSDictionary *SortlensProperties(PHAsset *asset) {
    NSMutableDictionary *properties = [NSMutableDictionary dictionary];
    NSDate *created = asset.creationDate;
    if (created != nil) {
        NSDateFormatter *formatter = [[NSDateFormatter alloc] init];
        formatter.locale = [NSLocale localeWithLocaleIdentifier:@"en_US_POSIX"];
        formatter.dateFormat = @"yyyy:MM:dd HH:mm:ss";
        properties[(NSString *)kCGImagePropertyExifDictionary] = @{
            (NSString *)kCGImagePropertyExifDateTimeOriginal : [formatter stringFromDate:created],
        };
    }
    CLLocation *location = asset.location;
    if (location != nil) {
        CLLocationCoordinate2D coordinate = location.coordinate;
        properties[(NSString *)kCGImagePropertyGPSDictionary] = @{
            (NSString *)kCGImagePropertyGPSLatitude : @(fabs(coordinate.latitude)),
            (NSString *)kCGImagePropertyGPSLatitudeRef : coordinate.latitude >= 0 ? @"N" : @"S",
            (NSString *)kCGImagePropertyGPSLongitude : @(fabs(coordinate.longitude)),
            (NSString *)kCGImagePropertyGPSLongitudeRef : coordinate.longitude >= 0 ? @"E" : @"W",
        };
    }
    // A bounded derivative, not an archival copy: the cache's whole point is that it can be
    // rebuilt from the library, so the bytes stay small enough for a phone.
    properties[(NSString *)kCGImageDestinationLossyCompressionQuality] = @(0.82);
    return properties;
}

static BOOL SortlensWriteJPEG(UIImage *image, NSDictionary *properties, NSURL *url) {
    CGImageDestinationRef destination = CGImageDestinationCreateWithURL(
        (__bridge CFURLRef)url, (__bridge CFStringRef)UTTypeJPEG.identifier, 1, NULL);
    if (destination == NULL) {
        return NO;
    }
    CGImageDestinationAddImage(destination, image.CGImage, (__bridge CFDictionaryRef)properties);
    BOOL written = CGImageDestinationFinalize(destination);
    CFRelease(destination);
    return written;
}

// Start exporting the library's photos that follow the cursor — the capture time and local
// identifier of the last asset the previous page read — at most `limit` of them, into
// `directory`. A NULL or empty identifier starts at the newest photo. Returns 1 when a run
// started, 0 when one is already running or the request is unusable. The whole fetch has no limit
// and is sorted here rather than trusted from PhotoKit, so a library edited between two pages
// moves nothing across the seam.
int sortlens_photos_export_page(const char *directory, double after_time, const char *after_identifier, int limit) {
    if (atomic_load(&g_export_state) == 1) {
        return 0;
    }
    if (directory == NULL || limit <= 0) {
        return 0;
    }
    NSString *path = [NSString stringWithUTF8String:directory];
    if (path.length == 0) {
        return 0;
    }
    NSString *cursor = after_identifier != NULL ? [NSString stringWithUTF8String:after_identifier] : nil;
    if (cursor.length == 0) {
        cursor = nil;
    }
    atomic_store(&g_export_state, 1);
    atomic_store(&g_export_total, 0);
    atomic_store(&g_export_done, 0);
    atomic_store(&g_export_written, 0);
    atomic_store(&g_export_issued, 0);
    atomic_store(&g_export_sealed, 0);
    atomic_store(&g_export_cancel, 0);
    for (int slot = 0; slot < SORTLENS_REQUEST_SLOTS; slot++) {
        atomic_store(&g_request_ids[slot], 0);
    }
    atomic_store(&g_cursor_ready, 0);
    atomic_store(&g_cursor_more, 0);
    // A page that is starting owns the list: a read between here and the build below must see "no
    // answer" rather than the previous page's library. The delta a cancelled page left pending is
    // not this page's to clear; a newest page rebuilds it below.
    g_library_names = nil;
    g_page_names = nil;
    g_page_directory = path;
    g_delta_after_run = nil;
    atomic_store(&g_finish_claimed, 0);
    const NSUInteger maximum = (NSUInteger)limit;

    dispatch_async(dispatch_get_main_queue(), ^{
        PHFetchOptions *options = [[PHFetchOptions alloc] init];
        options.sortDescriptors = @[ [NSSortDescriptor sortDescriptorWithKey:@"creationDate" ascending:NO] ];
        // Images and videos are one library here, in one order. A page that read only images would
        // present a person's clips as a shorter photo library, and a video has a still the grid can
        // show: PhotoKit's image request delivers its poster frame. Audio has no such still and is
        // not a photo, so it is not part of a page.
        PHFetchResult<PHAsset *> *fetched = [PHAsset fetchAssetsWithOptions:options];
        NSMutableArray<PHAsset *> *assets = [NSMutableArray arrayWithCapacity:fetched.count];
        [fetched enumerateObjectsUsingBlock:^(PHAsset *asset, __unused NSUInteger index, __unused BOOL *stop) {
            if (asset.mediaType == PHAssetMediaTypeImage || asset.mediaType == PHAssetMediaTypeVideo) {
                [assets addObject:asset];
            }
        }];
        [assets sortUsingComparator:^NSComparisonResult(PHAsset *left, PHAsset *right) {
            return SortlensOrder(left, right);
        }];
        NSUInteger library = assets.count;
        atomic_store(&g_library_total, library > (NSUInteger)INT_MAX ? INT_MAX : (int)library);
        // What the library looked like when the last newest page finished, so a photo that
        // appeared since can be told from one paging already passed. This process keeps it in
        // memory; a relaunch reads the snapshot beside the cache. A list that cannot be parsed is
        // no list: guessing would read a page of old photos as if they had just appeared.
        NSSet<NSString *> *previous = nil;
        if (cursor == nil) {
            NSData *prior = g_library_names;
            if (prior == nil) {
                prior = [NSData dataWithContentsOfFile:SortlensNamesPath(path)];
            }
            previous = SortlensNameSet(prior);
        }
        NSUInteger start = 0;
        if (cursor != nil) {
            while (start < library && !SortlensFollows(assets[start], after_time, cursor)) {
                start++;
            }
        }
        NSUInteger end = start + maximum < start ? library : start + maximum;
        if (end > library) {
            end = library;
        }
        // The page's window first; a newest page then appends the photos that appeared below its
        // own seam (a limited-selection edit, an import with an old capture date). Those sort
        // after the seam, so no later page would ever start at them: the newest page's fetch is
        // the only one that sees the whole library at once, and it is the page that answers a
        // change. The cursor below stays the window's last asset, so the seam is still the next
        // page's resume point rather than the oldest photo this run happened to read.
        NSMutableArray<PHAsset *> *run = [NSMutableArray arrayWithCapacity:end - start];
        for (NSUInteger index = start; index < end; index++) {
            [run addObject:assets[index]];
        }
        if (cursor == nil) {
            // The newest page also records the library's names: the same ones a derivative is
            // written under, so the phone can remove previews of photos deleted in Photos.
            NSMutableData *names = [NSMutableData data];
            NSMutableSet<NSString *> *owed = [NSMutableSet setWithArray:(g_delta_pending != nil ? g_delta_pending : @[])];
            NSMutableArray<NSString *> *delta_names = [NSMutableArray array];
            NSMutableArray<PHAsset *> *delta_assets = [NSMutableArray array];
            for (NSUInteger index = 0; index < library; index++) {
                PHAsset *asset = assets[index];
                NSString *name = [SortlensFileName(asset.localIdentifier, asset.creationDate)
                    stringByAppendingPathExtension:@"jpg"];
                [names appendData:[name dataUsingEncoding:NSUTF8StringEncoding]];
                const uint8_t terminator = 0;
                [names appendBytes:&terminator length:1];
                // The page's own window reads these already; only assets below it need a delta.
                if (previous == nil || index < end) {
                    continue;
                }
                if (![previous containsObject:name] || [owed containsObject:name]) {
                    [delta_names addObject:name];
                    [delta_assets addObject:asset];
                }
            }
            g_library_names = names;
            g_page_names = names;
            // Keep the whole delta pending until this page finishes: a cancel leaves this list for
            // the next newest page, so a photo is not lost because the person stopped a run.
            g_delta_pending = delta_names.count > 0 ? delta_names : nil;
            NSUInteger room = maximum;
            NSMutableArray<NSString *> *leftover = [NSMutableArray array];
            for (NSUInteger index = 0; index < delta_assets.count; index++) {
                if (room > 0) {
                    [run addObject:delta_assets[index]];
                    room--;
                } else {
                    [leftover addObject:delta_names[index]];
                }
            }
            g_delta_after_run = leftover.count > 0 ? leftover : nil;
        }
        atomic_store(&g_export_total, (int)run.count);
        if (run.count == 0) {
            // An empty library (or a cursor past its end) is a page with nothing after it. A
            // newest page still records the empty list, so the next launch knows nothing was
            // missed.
            if (cursor == nil && g_page_names != nil && g_delta_after_run == nil) {
                [g_page_names writeToFile:SortlensNamesPath(path) atomically:YES];
            }
            atomic_store(&g_cursor_more, 0);
            atomic_store(&g_cursor_ready, 1);
            atomic_store(&g_export_sealed, 1);
            atomic_store(&g_export_state, 2);
            return;
        }
        // The seam is the page's last asset whether or not it was readable: an iCloud-only photo is
        // one the page attempted, and retrying it for ever would strand the rest of the library.
        PHAsset *seam = assets[end - 1];
        const char *identifier = seam.localIdentifier.UTF8String;
        strlcpy(g_cursor_identifier, identifier != NULL ? identifier : "", sizeof(g_cursor_identifier));
        atomic_store(&g_cursor_time, SortlensCaptureTime(seam));
        atomic_store(&g_cursor_more, end < library ? 1 : 0);
        atomic_store(&g_cursor_ready, 1);
        [[NSFileManager defaultManager] createDirectoryAtPath:path
                                  withIntermediateDirectories:YES
                                                   attributes:nil
                                                        error:NULL];

        // One request covers both kinds: an image asset delivers the image, and a video asset
        // delivers its poster frame at the same bounded size. Neither reads the original ahead of
        // the person's next page.
        PHImageRequestOptions *request = [[PHImageRequestOptions alloc] init];
        request.deliveryMode = PHImageRequestOptionsDeliveryModeHighQualityFormat;
        request.resizeMode = PHImageRequestOptionsResizeModeFast;
        request.version = PHImageRequestOptionsVersionCurrent;
        // An iCloud-only original is skipped and counted: reading the library must not quietly
        // spend someone's data plan. A later slice can offer an explicit download.
        request.networkAccessAllowed = NO;

        const CGSize target = CGSizeMake(1400.0, 1400.0);
        for (NSUInteger index = 0; index < run.count; index++) {
            // A cancel that arrives before this asset is issued means it is never requested, and
            // the IDs already recorded are cancelled by `sortlens_photos_cancel_export`, so the
            // page ends without waiting for decodes whose results it will not write.
            if (atomic_load(&g_export_cancel)) {
                break;
            }
            int slot = atomic_fetch_add(&g_export_issued, 1);
            PHAsset *asset = run[index];
            PHImageRequestID request_id = [[PHImageManager defaultManager]
                requestImageForAsset:asset
                         targetSize:target
                        contentMode:PHImageContentModeAspectFit
                            options:request
                      resultHandler:^(UIImage *result, NSDictionary *info) {
                          BOOL degraded = [info[PHImageResultIsDegradedKey] boolValue];
                          // A degraded image is not the photo — but it is not always followed by
                          // one. An original that lives only in iCloud answers with a degraded
                          // stand-in while this page refuses the network, and a cancelled or
                          // failed request answers with nothing. Those answers are the last this
                          // page will get, so they resolve the asset without writing the
                          // stand-in; returning early on every degraded answer would leave the
                          // import running for ever with nothing left to wait for.
                          BOOL settled = [info[PHImageResultIsInCloudKey] boolValue] ||
                                         [info[PHImageCancelledKey] boolValue] ||
                                         info[PHImageErrorKey] != nil;
                          if (degraded && !settled) {
                              return;  // The final image follows; count the asset once.
                          }
                          if (!degraded && result != nil && !atomic_load(&g_export_cancel)) {
                              NSString *name = [SortlensFileName(asset.localIdentifier, asset.creationDate)
                                  stringByAppendingPathExtension:@"jpg"];
                              NSURL *url = [NSURL fileURLWithPath:[path stringByAppendingPathComponent:name]];
                              NSDictionary *properties = SortlensProperties(asset);
                              dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
                                  // Re-read the flag inside the write: a page cancelled after this
                                  // block was queued must not spend the phone's storage on a
                                  // derivative the person asked to stop reading.
                                  if (!atomic_load(&g_export_cancel)) {
                                      // The counter is what the import's sentence says was written, so it may
                                      // advance only when the JPEG destination really finalised: a full disk
                                      // must not read as an imported photo.
                                      BOOL written = SortlensWriteJPEG(result, properties, url);
                                      if (written) {
                                          atomic_fetch_add(&g_export_written, 1);
                                      }
                                  }
                                  atomic_fetch_add(&g_export_done, 1);
                                  SortlensFinishIfDone();
                              });
                              return;
                          }
                          atomic_fetch_add(&g_export_done, 1);
                          SortlensFinishIfDone();
                      }];
            if (slot >= 0 && slot < SORTLENS_REQUEST_SLOTS) {
                atomic_store(&g_request_ids[slot], request_id);
            }
        }
        // No further request can be issued now, so the page finishes when the last issued asset
        // answers. A cancel between the first and last request ends here too, in state 3.
        atomic_store(&g_export_sealed, 1);
        SortlensFinishIfDone();
    });
    return 1;
}

// Ask the running page to stop. The requests already in flight are cancelled through PhotoKit, so
// the page ends in moments instead of after every decode answers; a derivative already written
// stays, and the cursor is never advanced. A cancelled page is not a page, so the next tap
// re-reads the same photos instead of skipping the ones this run did not reach. Calling it when
// nothing runs is harmless — the next page clears the flag before it starts.
void sortlens_photos_cancel_export(void) {
    atomic_store(&g_export_cancel, 1);
    int issued = atomic_load(&g_export_issued);
    if (issued > SORTLENS_REQUEST_SLOTS) {
        issued = SORTLENS_REQUEST_SLOTS;
    }
    for (int slot = 0; slot < issued; slot++) {
        PHImageRequestID request_id = (PHImageRequestID)atomic_load(&g_request_ids[slot]);
        if (request_id != 0) {
            [[PHImageManager defaultManager] cancelImageRequest:request_id];
        }
    }
}

// Copy the finished page's cursor key into Rust's buffer and its capture time through `time`.
// Returns 1 when the page read at least one asset and the key is whole, 0 when there is nothing to
// resume from (a page that started past the end of the library, or a build with no page yet).
int sortlens_photos_export_cursor(char *identifier, int capacity, double *time) {
    if (atomic_load(&g_cursor_ready) == 0 || identifier == NULL || capacity <= 0) {
        return 0;
    }
    if (time != NULL) {
        *time = atomic_load(&g_cursor_time);
    }
    strlcpy(identifier, g_cursor_identifier, (size_t)capacity);
    return identifier[0] != '\0' ? 1 : 0;
}

// Whether any asset follows the finished page's cursor. The library's own answer replaces the
// saved count as the offer of another page, so a library that changed in between cannot leave the
// phone offering a page that is not there — or hiding one that is.
int sortlens_photos_has_more(void) {
    return atomic_load(&g_cursor_more);
}

// The file names of every photo the library holds right now, as NUL-separated UTF-8, or -1 when
// this process has read no newest page (or was not allowed to). `capacity` is the buffer's size:
// when the whole list does not fit, the return value is the size it needs and nothing is written,
// so Rust asks again with room for it instead of the phone guessing a ceiling. The list belongs to
// the page that fetched it, and Rust reads it only after that page has finished.
int sortlens_photos_library_names(char *buffer, int capacity) {
    NSMutableData *names = g_library_names;
    if (names == nil || buffer == NULL || capacity < 0) {
        return -1;
    }
    NSUInteger needed = names.length;
    if (needed > (NSUInteger)INT_MAX) {
        return -1;
    }
    if (needed > (NSUInteger)capacity) {
        return (int)needed;
    }
    memcpy(buffer, names.bytes, needed);
    return (int)needed;
}

// How many library changes this process has been told about. Rust keeps the last number it
// answered and treats any other as news, so one change is one offer of a reload rather than a row
// that appears every frame, and a change heard while a page is being read is not lost.
int sortlens_photos_library_changes(void) {
    return atomic_load(&g_library_changes);
}

// The host calls this before it starts the Rust application. Passing the functions in keeps the
// Rust library free of platform symbols; the final app link is where the two halves meet.
extern void sortlens_mobile_register_photos(int (*status)(void),
                                            void (*request)(void),
                                            int (*export_page)(const char *, double, const char *, int),
                                            int (*export_state)(void),
                                            void (*export_progress)(int *, int *),
                                            int (*library_total)(void),
                                            int (*export_cursor)(char *, int, double *),
                                            int (*has_more)(void),
                                            void (*cancel_export)(void),
                                            int (*export_written)(void),
                                            int (*library_changes)(void),
                                            int (*library_names)(char *, int));

void sortlens_photos_install(void) {
    SortlensObserveLibrary();
    sortlens_mobile_register_photos(sortlens_photos_authorization_status,
                                    sortlens_photos_request_authorization,
                                    sortlens_photos_export_page,
                                    sortlens_photos_export_state,
                                    sortlens_photos_export_progress,
                                    sortlens_photos_library_total,
                                    sortlens_photos_export_cursor,
                                    sortlens_photos_has_more,
                                    sortlens_photos_cancel_export,
                                    sortlens_photos_export_written,
                                    sortlens_photos_library_changes,
                                    sortlens_photos_library_names);
}
